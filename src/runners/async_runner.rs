//! `AsyncRunner` — コンテナを非同期に起動するトレイト。
//! 元の 0.29 の `runners::async_runner` と同一シグネチャ。
//!
//! macOS (XPC) では `ContainerRequest<I>` から `ContainerCfg` を構築し、
//! XPC の `containerCreate` → `containerBootstrap` → `containerStartProcess` を呼ぶ。

use std::time::Duration;

use crate::{
    ContainerAsync, ContainerRequest, Image,
    core::{
        ImageReference,
        client::Client,
        containers::{async_container::ContainerLogSource, request::DEFAULT_STARTUP_TIMEOUT},
        error::{Result, WaitContainerError},
        wait::WaitFor,
    },
};

use crate::core::error::ClientError;
#[cfg(target_os = "macos")]
use crate::core::util::{is_valid_container_id, unique_suffix};

#[cfg(target_os = "macos")]
use crate::core::{
    containers::request::ExtraHost,
    copy::{CopyDataSource, CopyToContainer},
    image::ExecCommand,
    wait::CmdWaitFor,
};

#[cfg(target_os = "linux")]
use crate::core::copy::{CopyDataSource, CopyToContainer};

/// コンテナを非同期に起動するトレイト。
#[expect(async_fn_in_trait)]
pub trait AsyncRunner<I: Image> {
    /// コンテナを起動し `ContainerAsync` を返す。
    async fn start(self) -> Result<ContainerAsync<I>>;

    /// イメージをプルする。
    async fn pull_image(self) -> Result<ContainerRequest<I>>;
}

impl<T, I> AsyncRunner<I> for T
where
    T: Into<ContainerRequest<I>> + Send,
    I: Image,
{
    async fn start(self) -> Result<ContainerAsync<I>> {
        // Linux は log_consumers を start 内で take するため mut が必要。macOS は new 内で take する。
        #[cfg_attr(target_os = "macos", expect(unused_mut))]
        let mut container_req = self.into();
        let client = Client::detect()?;

        #[cfg(target_os = "macos")]
        {
            // cfg で片方のアームが消えるため clippy::infallible_destructuring_match を抑制する。
            #[expect(clippy::infallible_destructuring_match)]
            let client = match client {
                Client::MacOs(c) => c,
                #[cfg(target_os = "linux")]
                Client::Linux(_) => unreachable!("macOS block is not compiled on Linux"),
            };

            if container_req.health_check().is_some() {
                return Err(crate::Error::other(
                    "with_health_check() is not supported on macOS",
                ));
            }

            // コンテナ ID。名前が指定されていればそれを使い、無ければタイムスタンプベースで生成。
            let id = container_req
                .container_name()
                .clone()
                .unwrap_or_else(|| format!("c-{}", unique_suffix()));

            // Apple container 1.2.0 は bootstrap / create / delete / diskUsage / logs / export の
            // ID に `nameValid` (63 文字以下・`^[a-zA-Z0-9][a-zA-Z0-9_.-]+$`) を enforce する。
            // 不正 ID はロールバックの containerDelete も同じ検証で拒否されるため、
            // pull / resolve などのネットワーク I/O より前に fail-fast して一括で防ぐ。
            if !is_valid_container_id(&id) {
                // ID は任意のユーザー入力のため、制御文字をエスケープして埋め込む
                // ({:?} は通常の ID では `"..."` 形式で issue の例示と同じ)。
                return Err(crate::Error::other(format!(
                    "invalid container id {id:?}: must match ^[a-zA-Z0-9][a-zA-Z0-9_.-]+$ and be at most 63 characters"
                )));
            }

            // SCTP は Apple container 未対応のため pull 前に落とす (build_config にも
            // 防御があるが、pull を避けるため先に検出する)。重複マッピング検出より
            // 先に実行し、SCTP 未対応エラーを優先する。
            crate::core::client::container_cfg::reject_sctp_ports(&container_req)?;

            // 同一コンテナポートへの重複マッピングは黙って潰れないよう、
            // pull 前に明示エラーにする (macOS は重複 PortCfg をそのまま XPC に送る)。
            if let Some(ports) = container_req.ports() {
                crate::core::containers::request::reject_duplicate_mapped_ports(ports)?;
            }

            // ネットワークエイリアスは Apple container の AliasPolicy (完全修飾名・
            // 32 個以下) と空文字列・重複の共通規則を pull 前に検証する。
            crate::core::client::container_cfg::validate_macos_network_attachments(
                container_req.networks(),
            )?;

            // カスタムカーネル指定は pull / resolve より前に検証する (順序の根拠は
            // `validate_kernel_path` の doc を参照)。
            if let Some(path) = container_req.kernel() {
                validate_kernel_path(path)?;
            }

            let image_reference = container_req.image_reference();

            // platform を正規化する。許可外文字列は resolve / pull / create に渡さない。
            let (arch, _rosetta, resolve_platform) =
                crate::core::client::container_cfg::normalize_platform(
                    container_req.platform().as_deref(),
                );

            // イメージの descriptor を解決 (amd64 強制 pull / ImageNotFound 時のみ再試行)。
            let desc_raw =
                resolve_or_pull_macos(&client, &image_reference, arch, resolve_platform).await?;

            // イメージ既定の CMD/ENTRYPOINT を OCI config から解決する。
            // 許可外の生文字列は渡さず、正規化後の resolve_platform のみを渡す。
            let image_config = crate::core::client::image_config::resolve_image_config(
                &client,
                &desc_raw,
                resolve_platform,
            )
            .await?;

            // カーネルを決める。
            let kernel = match container_req.kernel() {
                // `with_kernel` 指定時は既定カーネルを取りに行かず、`Kernel` JSON を
                // 自前で組み立てる (既定カーネル未インストールの環境でも起動できる。CLI と同挙動)。
                Some(path) => crate::core::client::xpc_client::kernel_json(path),
                // 未指定時は既定カーネル。amd64 (Rosetta) ゲストでも arm64 を使う (CLI と同方針)。
                None => client.get_default_kernel().await?,
            };

            // volume マウントを解決する。
            // Apple container は volume マウントを block デバイスとして扱い、
            // source にボリューム実体のパスを要求する (ボリューム名ではマウント不可)。
            let volume_resolutions =
                crate::core::client::xpc_client::resolve_volumes(&client, &container_req).await?;

            // ContainerCfg を構築して containerCreate。
            // 失敗時のロールバックは spawn の投げっぱなしにせず await する。
            // 呼び出し元がすぐ終了 (テストプロセス等) しても削除が完了することを保証する。
            let cfg = crate::core::client::container_cfg::build_config(
                &container_req,
                &id,
                &desc_raw,
                &image_config,
                &volume_resolutions,
            )?;
            if let Err(e) = client.create_container(&cfg, kernel).await {
                rollback_remove(&id, client.remove(&id, true)).await;
                return Err(e);
            }

            // watchdog: create 直後に登録し、bootstrap / start / copy 途中の
            // クラッシュでも孤立コンテナを掃除できるようにする。
            // TESTCONTAINERS_COMMAND=keep 指定時はコンテナを残す意図なので登録しない。
            #[cfg(feature = "watchdog")]
            if !matches!(crate::core::env::command(), crate::core::env::Command::Keep) {
                crate::watchdog::register(&id);
            }

            // containerBootstrap
            if let Err(e) = client.bootstrap_container(&id).await {
                rollback_remove(&id, client.remove(&id, true)).await;
                return Err(e);
            }

            // containerStartProcess
            if let Err(e) = client.start_process(&id).await {
                rollback_remove(&id, client.remove(&id, true)).await;
                return Err(e);
            }

            // copy_to_sources を実行。
            // Apple container の containerCopyIn はコンテナが running でないと
            // `invalidState: ... is not running` になるため、start_process 後に実行する。
            // 起動前投入は Linux のみの公開契約である（1.0.0 / 1.1.0 で実測済み）。
            if let Err(e) = copy_to_sources(&client, &id, &container_req).await {
                rollback_remove(&id, client.remove(&id, true)).await;
                return Err(e);
            }

            // ready_conditions 待機用のタイムアウトを事前に決定。
            // ContainerAsync::new は container_req の所有権を取るため、その前に取得する。
            let startup_timeout = container_req
                .startup_timeout()
                .unwrap_or(DEFAULT_STARTUP_TIMEOUT);
            let ready_conditions = container_req.ready_conditions();

            // init プロセスの exit code をランタイム非管理の std スレッドで待機する。
            // spawn_blocking を使うと、コンテナ実行中にランタイムを drop した際に
            // tokio が LONG_TIMEOUT (24 時間) の containerWait を join しようとして
            // ランタイムの drop がハングする。std スレッドなら join されず、
            // プロセス終了時にそのまま破棄される。
            let wait_state = crate::core::containers::async_container::new_wait_state();
            {
                let generation = wait_state
                    .lock()
                    .expect("wait state mutex must not be poisoned while spawning exit code waiter")
                    .generation();
                crate::core::containers::async_container::spawn_exit_code_waiter(
                    id.clone(),
                    wait_state.clone(),
                    generation,
                );
            }

            // with_host で指定された extra_hosts を /etc/hosts に反映する。
            // Apple container の XPC には extra_hosts に相当する設定が無いため、
            // コンテナ起動後に exec で追記する。
            let hosts: Vec<(String, ExtraHost)> = container_req
                .hosts()
                .map(|(name, host)| (name.into_owned(), *host))
                .collect();

            // コンテナログ用の FD を取得。
            // Log 戦略があるのに FD が取れない場合は startup_timeout まで待つより
            // 明示エラーで落とす。Log が無い場合は従来どおり warn + None 続行。
            let log_source = match client.logs(&id).await {
                Ok((out, err)) => ContainerLogSource::Fd {
                    stdout: out,
                    stderr: err,
                },
                Err(e) => {
                    if crate::core::containers::async_container::ready_conditions_require_log(
                        &ready_conditions,
                    ) {
                        rollback_remove(&id, client.remove(&id, true)).await;
                        return Err(log_fd_required_error(&e));
                    }
                    tracing::warn!("failed to get log fds: {e}");
                    ContainerLogSource::None
                }
            };

            // ContainerAsync を構築。
            let container = ContainerAsync::new(
                id,
                Client::MacOs(client),
                container_req,
                wait_state,
                log_source,
            );

            // extra_hosts は ready 共通化の外 (呼び出し前) に残す。
            // 失敗時も Keep ゲート付き明示 rm でロールバックする。
            if let Err(e) = apply_extra_hosts(&container, &hosts).await {
                return cleanup_on_ready_failure(container, e).await;
            }

            run_ready_sequence(container, startup_timeout, ready_conditions).await
        }

        #[cfg(target_os = "linux")]
        {
            // cfg で片方のアームが消えるため clippy::infallible_destructuring_match を抑制する。
            #[expect(clippy::infallible_destructuring_match)]
            let client = match client {
                Client::Linux(c) => c,
                #[cfg(target_os = "macos")]
                Client::MacOs(_) => unreachable!("Linux block is not compiled on macOS"),
            };

            // Linux で設定構築に載らない ImageExt は黙って成功させない。
            if let Some(msg) = linux_unsupported_request_reason(&container_req) {
                return Err(crate::Error::other(msg));
            }

            // 同一コンテナポートへの重複マッピングは黙って 1 本に潰れないよう、
            // pull 前に明示エラーにする (後勝ちで片方が消えるのは送信側の仕様)。
            if let Some(ports) = container_req.ports() {
                crate::core::containers::request::reject_duplicate_mapped_ports(ports)?;
            }

            // ネットワーク添付は空文字列と、モードの併用・モードへのエイリアスを
            // pull 前に検証する (Docker のデフォルト bridge では解決されない)。
            crate::core::containers::request::validate_linux_network_attachments(
                container_req.networks(),
            )?;

            let image_reference = container_req.image_reference();

            // イメージの descriptor を解決。未発見時はプルして再試行。
            let platform = container_req.platform();
            resolve_or_pull_linux(&client, &image_reference, platform.as_deref()).await?;

            // コンテナ設定を構築。
            let config = build_container_config(&container_req);
            let id = client.create_container(config).await?;

            // 2 つ目以降のネットワークへ接続する。先頭のネットワークは create 時の
            // NetworkingConfig (または NetworkMode) で指定済みである。
            // connect に失敗した場合はここまでのコンテナをロールバックする。
            for network in container_req.networks().iter().skip(1) {
                if let Err(e) = client
                    .connect_network(network.name(), &id, network.aliases())
                    .await
                {
                    rollback_remove(&id, client.remove(&id, true)).await;
                    return Err(e);
                }
            }

            // with_copy_to のファイルを投入する。
            // 起動前投入契約のため、create 後・start 前に実行する。
            // 失敗時は Keep-gated 明示 rm でロールバックする (未 start)。
            if let Err(e) = copy_to_sources_linux(&client, &id, &container_req).await {
                rollback_remove(&id, client.remove(&id, true)).await;
                return Err(e);
            }

            // 作成・コピーに成功した後に起動。起動失敗時はロールバック。
            // 失敗時のロールバックは spawn の投げっぱなしにせず await する。
            // 呼び出し元がすぐ終了 (テストプロセス等) しても削除が完了することを保証する。
            // copy 済みでも個別巻き戻しはせず、コンテナ単位の明示 rm のみ行う。
            if let Err(e) = client.start_container(&id).await {
                rollback_remove(&id, client.remove(&id, true)).await;
                return Err(e);
            }

            // ready_conditions 待機用のタイムアウトを事前に決定。
            // ContainerAsync::new は container_req の所有権を取るため、その前に取得する。
            let startup_timeout = container_req
                .startup_timeout()
                .unwrap_or(DEFAULT_STARTUP_TIMEOUT);
            let ready_conditions = container_req.ready_conditions();

            // ログストリームを起動する。Log 待機 / with_log_consumer 使用時は起動失敗を
            // fail-fast + remove に振り、それ以外は warn + 空リーダーにフォールバックする。
            // consumer の take は二重 spawn を避けるため start 内 (ここ) で行う。
            let log_required = linux_log_stream_required(&container_req, &ready_conditions);
            let log_consumers = std::mem::take(&mut container_req.log_consumers);
            let (log_source, stored_consumers) =
                start_linux_log_stream(&client, &id, log_consumers, log_required).await?;

            // init プロセスの exit code をランタイム非管理の std スレッドで待機する。
            // macOS と同じ設計判断: spawn_blocking を使うとランタイム drop 時にハングする。
            // wait スレッドの起動は必ず start_container 成功後に行う。
            // condition=not-running は停止中コンテナに対して即座に旧 exit code を返すため、
            // created (non-running) 状態で spawn すると旧コードが新世代として記録され、
            // exit_code_hint() が running 中に Some を返し LogWaitStrategy の EOF 判定が誤動作する。
            let wait_state = crate::core::containers::async_container::new_wait_state();
            {
                let generation = wait_state
                    .lock()
                    .expect("wait state mutex must not be poisoned while spawning exit code waiter")
                    .generation();
                crate::core::containers::async_container::spawn_exit_code_waiter(
                    client.clone(),
                    id.clone(),
                    wait_state.clone(),
                    generation,
                );
            }

            // ContainerAsync を構築。
            let container = ContainerAsync::new(
                id,
                Client::Linux(client),
                container_req,
                wait_state,
                log_source,
                stored_consumers,
            );

            run_ready_sequence(container, startup_timeout, ready_conditions).await
        }
    }

    async fn pull_image(self) -> Result<ContainerRequest<I>> {
        let container_req = self.into();
        let descriptor = container_req.descriptor();

        match Client::detect()? {
            #[cfg(target_os = "macos")]
            Client::MacOs(c) => {
                let (arch, _, resolve_platform) =
                    crate::core::client::container_cfg::normalize_platform(
                        container_req.platform().as_deref(),
                    );
                c.pull_image(&descriptor, resolve_platform.map(|_| arch))
                    .await?;
            }
            #[cfg(target_os = "linux")]
            Client::Linux(c) => {
                c.pull_image(&descriptor, container_req.platform().as_deref())
                    .await?;
            }
        }

        Ok(container_req)
    }
}

/// macOS: イメージ descriptor を解決し、必要なら pull して再試行する。
///
/// - amd64 platform 指定時は既存参照があっても強制 pull する
/// - それ以外は `ImageNotFound` のときだけ pull 再試行する (他エラーは伝播)
#[cfg(target_os = "macos")]
async fn resolve_or_pull_macos(
    client: &crate::core::client::XpcClient,
    image: &ImageReference,
    arch: &str,
    resolve_platform: Option<&str>,
) -> Result<String> {
    let descriptor = image.to_string();
    // amd64 指定時は既存参照があっても ociPlatform 付き pull を必ず行い、
    // arm64 のみ取得済みの multi-arch 参照で amd64 digest の content_get が
    // 失敗する経路を潰す。未指定時は従来どおり resolve 成功なら pull をスキップする。
    if resolve_platform == Some("linux/amd64") {
        client.pull_image(&descriptor, Some(arch)).await?;
        return client.resolve_image_descriptor(image).await;
    }

    match client.resolve_image_descriptor(image).await {
        Ok(d) => Ok(d),
        Err(crate::Error::Client(ClientError::ImageNotFound(_))) => {
            // arm64 明示時は ociPlatform を送り、未指定時はキーごと省略する。
            client
                .pull_image(&descriptor, resolve_platform.map(|_| arch))
                .await?;
            client.resolve_image_descriptor(image).await
        }
        Err(e) => Err(e),
    }
}

/// Linux: イメージ descriptor を解決し、必要なら pull して再試行する。
///
/// macOS と同じく `ImageNotFound` のときだけ pull 再試行する (他エラーは伝播)。
/// pull はここで 1 回だけ行い、`DockerClient::resolve_image_descriptor` は
/// 純粋な解決に徹する (内部 pull の二重構造は持たない)。
#[cfg(target_os = "linux")]
async fn resolve_or_pull_linux(
    client: &crate::core::client::DockerClient,
    image: &ImageReference,
    platform: Option<&str>,
) -> Result<()> {
    let descriptor = image.to_string();
    match client.resolve_image_descriptor(image).await {
        Ok(_) => Ok(()),
        Err(crate::Error::Client(ClientError::ImageNotFound(_))) => {
            client.pull_image(&descriptor, platform).await?;
            // pull 後の再 resolve の戻り値 (digest) は未使用のため破棄する。
            client.resolve_image_descriptor(image).await?;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// 構築後の ready シーケンスを実行する。
///
/// `exec_before_ready` → `timeout` + `block_until_ready` → `exec_after_start`。
/// 失敗時は Keep ゲート付きで明示 `rm` してから Err を返す。
async fn run_ready_sequence<I: Image>(
    container: ContainerAsync<I>,
    startup_timeout: Duration,
    ready_conditions: Vec<WaitFor>,
) -> Result<ContainerAsync<I>> {
    // 構築後の全区間を 1 つの async ブロックにまとめ、失敗時は Drop に
    // 委ねず runner 側で明示的に rm する (ランタイム解放との競合を避ける)。
    let result: Result<()> = async {
        // exec_before_ready を実行。
        let state = container.container_state().await?;
        for cmd in container.image().exec_before_ready(state)? {
            container.exec(cmd).await?;
        }

        // ready_conditions を待機。timeout の外側 (経過時間) と内側 (待機中エラー) の
        // 両方の Result を伝播させる必要があるため二重 ? を使う。
        tokio::time::timeout(
            startup_timeout,
            container.block_until_ready(ready_conditions),
        )
        .await
        .map_err(|_| WaitContainerError::StartupTimeout {
            id: container.id().to_string(),
            timeout: startup_timeout,
        })??;

        // exec_after_start を実行 (startup_timeout の外側。exec_before_ready と同じ配置)。
        // Linux では非空の exec_after_start は exec 配線に依存する。
        // stdout / stderr メッセージ待ちは Linux では明示エラーになる。
        let state = container.container_state().await?;
        for cmd in container.image().exec_after_start_async(state).await? {
            container.exec(cmd).await?;
        }

        Ok(())
    }
    .await;

    if let Err(e) = result {
        return cleanup_on_ready_failure(container, e).await;
    }

    Ok(container)
}

/// ready シーケンス失敗時の Keep ゲート付き明示 `rm`。
async fn cleanup_on_ready_failure<I: Image>(
    container: ContainerAsync<I>,
    error: crate::Error,
) -> Result<ContainerAsync<I>> {
    // Keep 指定時は Drop のガードと同じく削除しない (失敗したコンテナを残して調査する)。
    // rm(self) は所有権を消費するため、ログ用に ID を先に確保する。
    let id = container.id().to_string();
    if matches!(
        crate::core::env::command(),
        crate::core::env::Command::Remove
    ) && let Err(re) = container.rm().await
    {
        tracing::error!("failed to remove container {id} after startup failure: {re}");
    }
    Err(error)
}

/// `ContainerRequest<I>` から Docker Engine API 用の `ContainerConfig` を構築する。
///
/// `with_mapped_port` の明示マッピングに加え、`Image::expose_ports` /
/// `with_exposed_port` で宣言されたポートのうち未登場のものを
/// `host_port = 0`（Docker Engine のランダム割当）で追加する。
#[cfg(target_os = "linux")]
fn build_container_config<I: Image>(
    req: &ContainerRequest<I>,
) -> crate::core::client::ContainerConfig {
    use crate::core::containers::request::PortMapping;

    // 同一コンテナポートへの重複マッピングは黙って 1 本に潰れないよう明示エラーに
    // する。pull 前検証 (AsyncRunner) にも防御があるが、この関数を直接呼ぶ経路
    // (テスト等) でも検出できるようここでも確認する (macOS の build_config と対称)。
    if let Some(ports) = req.ports() {
        crate::core::containers::request::reject_duplicate_mapped_ports(ports)
            .expect("pull 前検証で重複マッピングは検出済みのはず");
    }

    // 明示マッピングをベースに、未登場の expose を host_port 0 で足す。
    let mut ports = req.ports().cloned().unwrap_or_default();
    for &exposed in req.expose_ports() {
        if ports.iter().any(|p| p.container_port() == exposed) {
            continue;
        }
        ports.push(PortMapping::new(0, exposed));
    }

    // env を KEY=VALUE のリストに畳む。Image 側 env とリクエスト側 env の chain を
    // BTreeMap に畳むことで、同名キーは後から来た値 (with_env_var) が勝つ
    // (macOS の build_config / exec 経路と同一規則)。重複 Env のまま送っても Docker
    // Engine 側が解決する実挙動は観測されているが、ランタイム実装依存の挙動を排除し、
    // 経路間の規則を統一するために畳み込む。
    let env: Vec<String> = crate::core::env::fold_env(
        req.env_vars()
            .map(|(k, v)| (k.into_owned(), v.into_owned())),
        [],
    );

    crate::core::client::ContainerConfig {
        // タグ付きダイジェストの参照はそのまま渡さず、内容を選ぶダイジェスト参照を使う。
        image: req
            .image_reference()
            .digest_reference()
            .unwrap_or_else(|| req.descriptor()),
        entrypoint: req.entrypoint().map(|e| vec![e.to_string()]),
        cmd: req.cmd().map(|c| c.into_owned()).collect(),
        env,
        ports,
        mounts: req.mounts().cloned().collect(),
        name: req.container_name().clone(),
        labels: req.labels().clone(),
        privileged: req.privileged(),
        working_dir: req.working_dir().map(|d| d.to_string()),
        user: req.user().map(|u| u.to_string()),
        init: req.init(),
        health_check: req.health_check().cloned(),
        cap_add: req.cap_add().cloned().unwrap_or_default(),
        cap_drop: req.cap_drop().cloned().unwrap_or_default(),
        shm_size: req.shm_size(),
        readonly_rootfs: req.readonly_rootfs(),
        hostname: req.hostname().map(|h| h.to_string()),
        open_stdin: req.open_stdin(),
        networks: req.networks().to_vec(),
        platform: req.platform().as_deref().map(|p| p.to_string()),
        extra_hosts: req
            .hosts()
            .map(|(hostname, host)| format!("{hostname}:{host}"))
            .collect(),
    }
}

/// ログ FD 取得失敗かつ Log 戦略がある場合の明示エラーを組み立てる。
#[cfg(target_os = "macos")]
fn log_fd_required_error(cause: &crate::Error) -> crate::Error {
    crate::Error::other(format!(
        "log wait requires log file descriptors, but containerLogs failed: {cause}"
    ))
}

/// Keep ゲート付きロールバック。Remove コマンド時のみ force 削除を試みる。
/// 削除失敗時は warn ログを出し、呼び出し元の元エラーを隠蔽しない。
async fn rollback_remove(id: &str, remove_future: impl std::future::Future<Output = Result<()>>) {
    if !matches!(
        crate::core::env::command(),
        crate::core::env::Command::Remove
    ) {
        return;
    }
    if let Err(rm_err) = remove_future.await {
        tracing::warn!("failed to remove container {id} during rollback: {rm_err}");
    }
}

/// Linux でログストリームの起動が必須か。
///
/// `WaitFor::Log` を使うか `with_log_consumer` が登録されている場合は、接続・送信の
/// 失敗を fail-fast + remove に振る。それ以外は空リーダーへのフォールバックを許す。
/// レスポンスヘッダの受信は非同期に検証するため、この判定は HTTP ステータスの
/// 失敗を同期的に検出しない (無出力コンテナで起動をブロックしないため)。
#[cfg(target_os = "linux")]
fn linux_log_stream_required<I: Image>(
    req: &ContainerRequest<I>,
    ready_conditions: &[WaitFor],
) -> bool {
    ready_conditions
        .iter()
        .any(|c| matches!(c, WaitFor::Log(_)))
        || !req.log_consumers.is_empty()
}

/// Linux のログストリーム (`?follow=true`) を起動し、LogConsumer 配信タスクを spawn する。
///
/// 起動成功時は `ContainerLogSource::DockerStream` と再 start 用の consumer Arc を返す。
/// 接続・送信の失敗時は `log_required` なら Keep ゲート付き明示 rm でロールバックして
/// `Err` を返し、それ以外は warn して `ContainerLogSource::None` にフォールバックする。
#[cfg(target_os = "linux")]
async fn start_linux_log_stream(
    client: &crate::core::client::DockerClient,
    id: &str,
    log_consumers: Vec<Box<dyn crate::core::logs::consumer::LogConsumer + 'static>>,
    log_required: bool,
) -> Result<(
    crate::core::containers::async_container::ContainerLogSource,
    Option<std::sync::Arc<Vec<Box<dyn crate::core::logs::consumer::LogConsumer + 'static>>>>,
)> {
    use crate::core::client::docker_log_stream::spawn_log_consumer_task;

    let has_consumers = !log_consumers.is_empty();
    match client.spawn_log_session(id).await {
        Ok(handle) => {
            let stored = if has_consumers {
                let consumers = std::sync::Arc::new(log_consumers);
                spawn_log_consumer_task(
                    handle.clone(),
                    handle.stdout_stream(),
                    consumers.clone(),
                    crate::core::logs::LogFrame::StdOut,
                );
                spawn_log_consumer_task(
                    handle.clone(),
                    handle.stderr_stream(),
                    consumers.clone(),
                    crate::core::logs::LogFrame::StdErr,
                );
                Some(consumers)
            } else {
                None
            };
            Ok((ContainerLogSource::DockerStream(handle), stored))
        }
        Err(e) => {
            if log_required {
                rollback_remove(id, client.remove(id, true)).await;
                return Err(e);
            }
            tracing::warn!("failed to start log stream; logs will be empty: {e}");
            Ok((ContainerLogSource::None, None))
        }
    }
}

/// Linux では設定構築に載らない ImageExt 項目を列挙する。
///
/// 1 つでも設定されていればその理由文字列を返す (fail-fast 用)。
#[cfg(target_os = "linux")]
fn linux_unsupported_request_reason<I: Image>(req: &ContainerRequest<I>) -> Option<&'static str> {
    if req.ssh() {
        return Some("with_ssh() is not implemented on Linux");
    }
    if req.masked_paths().is_some() {
        return Some("with_masked_paths() is not implemented on Linux");
    }
    if req.readonly_paths().is_some() {
        return Some("with_readonly_paths() is not implemented on Linux");
    }
    if req.kernel().is_some() {
        return Some("with_kernel() is not implemented on Linux");
    }
    None
}

/// macOS: `with_kernel` に渡されたカーネルパスを検証する。
///
/// apiserver は別プロセス (gui/501 の launchd エージェント) で cwd も異なるため、
/// 相対パスは呼び出し側の意図どおりに解決できない。CLI (`container run -k`) は
/// cwd 基準で絶対化するが、本クレートは解釈せず明示エラーにする (fail-fast)。
/// ディレクトリはカーネル実体として読めないため、CLI の存在確認より厳しく弾く。
/// 検証は start 時の 1 回だけで、カーネルを開くのは apiserver (読取権も apiserver 側で必要)。
#[cfg(target_os = "macos")]
fn validate_kernel_path(path: &std::path::Path) -> Result<()> {
    if !path.is_absolute() {
        return Err(ClientError::Configuration(format!(
            "kernel path must be absolute: {}",
            path.display()
        ))
        .into());
    }
    // カーネルパスは XPC 経由で Swift の `URL` (= String 由来) に渡る。非 UTF-8 パスは
    // `copy_in` と同じ理由 (黙って置換すると別パスとして送信される) で拒否する。
    // 設定値のエラーなので `copy_in` の `ClientError::Other` ではなく `Configuration` を返す。
    if path.to_str().is_none() {
        return Err(ClientError::Configuration(format!(
            "kernel path is not valid UTF-8: {}",
            path.display()
        ))
        .into());
    }
    if !path.is_file() {
        return Err(ClientError::Configuration(format!(
            "kernel path is not a file: {}",
            path.display()
        ))
        .into());
    }
    Ok(())
}

/// macOS (XPC) 用の `with_host` フォールバック。
///
/// Apple container の XPC API には Docker の `extra_hosts` に相当する設定が無いため、
/// コンテナ起動後に `exec` で `/etc/hosts` へエントリを追記する。
/// `HostGateway` は `containerList` の `networks[0].ipv4Gateway` から解決する。
#[cfg(target_os = "macos")]
async fn apply_extra_hosts<I: Image>(
    container: &ContainerAsync<I>,
    hosts: &[(String, ExtraHost)],
) -> Result<()> {
    for (hostname, host) in hosts {
        let ip = match host {
            ExtraHost::Addr(ip) => ip.to_string(),
            ExtraHost::HostGateway => {
                let gw = container.gateway_ip_address().await.map_err(|e| {
                    crate::Error::other(format!(
                        "failed to resolve host gateway IP for with_host(..., HostGateway): {e}"
                    ))
                })?;
                gw.to_string()
            }
        };

        let cmd = ExecCommand::new([
            "sh",
            "-c",
            r#"printf '%s\t%s\n' "$1" "$2" >> /etc/hosts"#,
            "_",
            &ip,
            hostname,
        ])
        .with_cmd_ready_condition(CmdWaitFor::exit_code(0));

        container.exec(cmd).await?;
    }

    Ok(())
}

/// `CopyDataSource::Data` 用一時ファイルを所有し、破棄時に同期削除する。
///
/// `copy_in` 失敗や `write_all` 失敗、パニックでもスコープ脱出時に削除される。
#[cfg(target_os = "macos")]
struct CopyDataTempFile {
    path: std::path::PathBuf,
}

#[cfg(target_os = "macos")]
impl CopyDataTempFile {
    fn as_path(&self) -> &std::path::Path {
        &self.path
    }
}

#[cfg(target_os = "macos")]
impl Drop for CopyDataTempFile {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            tracing::warn!(
                "failed to remove copy_to temp file {}: {e}",
                self.path.display()
            );
        }
    }
}

/// `CopyDataSource::Data` の内容を mode `0o600` の一時ファイルへ書き出す。
///
/// ファイル作成 (`create_new`) 直後から Drop ガードで所有するため、書き込み失敗や
/// 後続の `copy_in` 失敗でも一時ファイルが `$TMPDIR` に残留しない。
#[cfg(target_os = "macos")]
async fn write_copy_data_temp(data: &[u8]) -> Result<CopyDataTempFile> {
    use tokio::io::AsyncWriteExt;

    // ファイル名には unique_suffix を使う。呼び出しローカルのカウンタだと
    // 並行 start() 間で同名になり、別コンテナの内容が混入する。
    let path =
        std::env::temp_dir().join(format!("shiguredo_container_copy_{}.bin", unique_suffix()));

    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .await
        .map_err(|e| crate::Error::other(format!("failed to create temp file for copy_to: {e}")))?;

    // 作成成功直後からガードで所有する (write_all の ? より前に装着する)。
    let guard = CopyDataTempFile { path };

    file.write_all(data)
        .await
        .map_err(|e| crate::Error::other(format!("failed to write temp file for copy_to: {e}")))?;

    Ok(guard)
}

/// `ContainerRequest::copy_to_sources` をコンテナへコピーする。
///
/// XPC `containerCopyIn` を使う。`CopyDataSource::Data` は一時ファイルに書き出してからコピーする。
#[cfg(target_os = "macos")]
async fn copy_to_sources<I: Image>(
    client: &crate::core::client::xpc_client::XpcClient,
    id: &str,
    req: &ContainerRequest<I>,
) -> Result<()> {
    // iterator の型を future に含めないため、あらかじめ collect する。
    // これにより `AsyncRunner::start` の future が `Send` になる。
    let sources: Vec<&CopyToContainer> = req.copy_to_sources().collect();
    for src in sources {
        match &src.source {
            // File ソースはユーザー指定パスをそのまま渡し、Drop ガードは付けない。
            CopyDataSource::File(p) => {
                client
                    .copy_in(id, p, &src.target.path, src.target.mode)
                    .await?;
                // uid/gid が非ゼロの場合、chown で所有者を変更する。
                chown_after_copy(
                    client,
                    id,
                    &src.target.path,
                    src.target.uid,
                    src.target.gid,
                    p.is_dir(),
                )
                .await;
            }
            CopyDataSource::Data(b) => {
                let guard = write_copy_data_temp(b).await?;
                client
                    .copy_in(id, guard.as_path(), &src.target.path, src.target.mode)
                    .await?;
                // Data コピー用の一時ファイルはガードの Drop で削除する。
                // uid/gid が非ゼロの場合、chown で所有者を変更する。
                chown_after_copy(
                    client,
                    id,
                    &src.target.path,
                    src.target.uid,
                    src.target.gid,
                    false,
                )
                .await;
            }
        }
    }

    Ok(())
}

/// コピー後のファイル/ディレクトリの所有者を chown で変更する。
///
/// `uid == 0 && gid == 0` の場合はスキップする。
/// 失敗時は warn ログのみでエラーにしない (権限不足で失敗し得るため)。
#[cfg(target_os = "macos")]
async fn chown_after_copy(
    client: &crate::core::client::xpc_client::XpcClient,
    id: &str,
    path: &str,
    uid: u32,
    gid: u32,
    recursive: bool,
) {
    if uid == 0 && gid == 0 {
        return;
    }
    let mut cmd = vec!["chown".to_string()];
    if recursive {
        cmd.push("-R".to_string());
    }
    cmd.push(format!("{uid}:{gid}"));
    cmd.push(path.to_string());
    if let Err(e) = client.exec(id, &cmd, vec![]).await {
        tracing::warn!("failed to chown {path} to {uid}:{gid}: {e}");
    }
}

/// `ContainerRequest::copy_to_sources` をコンテナへコピーする (Linux)。
///
/// Docker Engine API の `PUT /containers/{id}/archive?path=/` を自前 ustar (`UstarBuilder`) で叩く。
/// 相対パス + 中間 directory エントリで親ディレクトリを自動作成し、ホストディレクトリも再帰投入する。
#[cfg(target_os = "linux")]
async fn copy_to_sources_linux<I: Image>(
    client: &crate::core::client::docker_client::DockerClient,
    id: &str,
    req: &ContainerRequest<I>,
) -> Result<()> {
    use std::path::{Path, PathBuf};

    use crate::core::client::docker_client::DOCKER_RESPONSE_BODY_LIMIT;
    use crate::core::client::docker_tar::UstarBuilder;
    use crate::core::copy::{CopyToContainerError, io_error_with_host_path};

    /// 上限超過エラーをホストパス付きで返す短縮形。
    fn size_limit_err(path: &Path) -> crate::Error {
        crate::Error::other(CopyToContainerError::SizeLimitExceeded {
            limit: DOCKER_RESPONSE_BODY_LIMIT,
            name: path.display().to_string(),
        })
    }

    /// 読み込み前のメタデータサイズが 64 MiB 上限を超える場合はエラーを返す。
    /// エラーにはホストパスを含めて、どのファイルが失敗したか特定できるようにする。
    /// メタデータ確認と読み込みの間にファイルが成長する TOCTOU に備え、
    /// 読み込み側 (`read_file_limited` / `read_file_limited_async`) も上限付きにする。
    fn check_file_size_limit(path: &Path, size: u64) -> Result<()> {
        if size > DOCKER_RESPONSE_BODY_LIMIT as u64 {
            return Err(size_limit_err(path));
        }
        Ok(())
    }

    /// ファイルを 64 MiB 上限付きでメモリへ読み込む (同期)。
    ///
    /// `Read::take` で上限 + 1 バイトまでしか読まないため、メタデータ確認後に
    /// ファイルが成長した場合 (TOCTOU) も、上限超のメモリを確保せずに検出できる。
    fn read_file_limited(path: &Path) -> Result<Vec<u8>> {
        use std::io::Read;

        let file = std::fs::File::open(path)
            .map_err(|e| crate::Error::other(io_error_with_host_path(path, e)))?;
        let mut data = Vec::new();
        let read = file
            .take(DOCKER_RESPONSE_BODY_LIMIT as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|e| crate::Error::other(io_error_with_host_path(path, e)))?;
        if read > DOCKER_RESPONSE_BODY_LIMIT {
            return Err(size_limit_err(path));
        }
        Ok(data)
    }

    /// ファイルを 64 MiB 上限付きでメモリへ読み込む (非同期)。
    ///
    /// `AsyncReadExt::take` で上限 + 1 バイトまでしか読まないため、同期版
    /// (`read_file_limited`) と同じく TOCTOU のファイル成長をメモリ確保前に検出できる。
    async fn read_file_limited_async(path: &Path) -> Result<Vec<u8>> {
        use tokio::io::AsyncReadExt;

        let file = tokio::fs::File::open(path)
            .await
            .map_err(|e| crate::Error::other(io_error_with_host_path(path, e)))?;
        let mut data = Vec::new();
        let read = file
            .take(DOCKER_RESPONSE_BODY_LIMIT as u64 + 1)
            .read_to_end(&mut data)
            .await
            .map_err(|e| crate::Error::other(io_error_with_host_path(path, e)))?;
        if read > DOCKER_RESPONSE_BODY_LIMIT {
            return Err(size_limit_err(path));
        }
        Ok(data)
    }

    fn name_err(msg: impl Into<String>) -> crate::Error {
        crate::Error::other(CopyToContainerError::PathNameError(msg.into()))
    }

    /// 先頭の `/` をすべて除いた相対パスを返す。空ならエラー。
    fn make_path_relative(path: &str) -> Result<String> {
        let relative = path.trim_start_matches('/');
        if relative.is_empty() {
            return Err(name_err("copy_to target path must not be root only"));
        }
        Ok(relative.to_string())
    }

    /// `relative` の祖先 directory（末尾 `/`）を順に追記する。`relative` 自身は書かない。
    fn append_ancestor_directories(
        builder: &mut UstarBuilder,
        relative: &str,
        uid: u32,
        gid: u32,
    ) -> Result<()> {
        let mut acc = String::new();
        let parts: Vec<&str> = relative.split('/').collect();
        // 最後の要素はファイル名またはディレクトリ名自身なので祖先から除外する。
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if part.is_empty() {
                continue;
            }
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            let dir_path = format!("{acc}/");
            builder
                .append_directory(&dir_path, 0o755, uid, gid)
                .map_err(crate::Error::other)?;
        }
        Ok(())
    }

    /// ホストディレクトリを深さ優先で walk し、tar に畳む。
    fn append_host_directory(
        builder: &mut UstarBuilder,
        host_root: &Path,
        tar_root: &str,
        mode: u32,
        uid: u32,
        gid: u32,
    ) -> Result<()> {
        // ディレクトリエントリの列挙は同期でよい (コピーは start 前の短時間処理)。
        let mut stack: Vec<PathBuf> = vec![host_root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = std::fs::read_dir(&dir)
                .map_err(|e| crate::Error::other(io_error_with_host_path(&dir, e)))?;
            // 決定的な順序にする。
            let mut children: Vec<_> = entries
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(|e| crate::Error::other(io_error_with_host_path(&dir, e)))?;
            children.sort_by_key(|e| e.file_name());
            // 深さ優先のため逆順 push。
            for entry in children.into_iter().rev() {
                let path = entry.path();
                let meta = std::fs::symlink_metadata(&path)
                    .map_err(|e| crate::Error::other(io_error_with_host_path(&path, e)))?;
                let ft = meta.file_type();
                let rel = path
                    .strip_prefix(host_root)
                    .map_err(|_| name_err("copy_to walk path escaped source root"))?;
                let rel_str = rel.to_str().ok_or_else(|| {
                    name_err("copy_to source path under directory is not valid UTF-8")
                })?;
                let tar_path = if rel_str.is_empty() {
                    tar_root.to_string()
                } else {
                    format!("{tar_root}/{rel_str}")
                };
                if ft.is_symlink() {
                    return Err(name_err(format!(
                        "copy_to source contains a symlink: {}",
                        path.display()
                    )));
                }
                if ft.is_dir() {
                    builder
                        .append_directory(&format!("{tar_path}/"), 0o755, uid, gid)
                        .map_err(crate::Error::other)?;
                    stack.push(path);
                    continue;
                }
                if !ft.is_file() {
                    return Err(name_err(
                        "copy_to source contains a non-regular file".to_string(),
                    ));
                }
                // ディレクトリ配下のファイルにも 1 ファイルあたりの 64 MiB 上限を適用する。
                // 巨大ディレクトリ配下をまとめて投入して OOM するのを防ぐ。
                check_file_size_limit(&path, meta.len())?;
                let data = read_file_limited(&path)?;
                builder
                    .append_file(&tar_path, &data, mode, uid, gid)
                    .map_err(crate::Error::other)?;
            }
        }
        Ok(())
    }

    // iterator の型を future に含めないため、あらかじめ collect する (Send 維持)。
    let sources: Vec<&CopyToContainer> = req.copy_to_sources().collect();
    for src in sources {
        let target_path = Path::new(&src.target.path);
        if !target_path.is_absolute() {
            return Err(name_err("copy_to target path must be absolute"));
        }
        // 末尾スラッシュは Rust の Path が黙って除去するため、明示的に検出して拒否する。
        if src.target.path.ends_with('/') {
            return Err(name_err("copy_to target path must not end with a slash"));
        }
        // 終端 CurDir (`/tmp/.`) も同様に Path の正規化で消えるため、明示的に検出して拒否する。
        // file_name() は `/tmp/.` に対して `Some("tmp")` を返すため、既存チェックでは捕捉できない。
        // tar エントリ名に `tmp/.` が載ると daemon の挙動依存になる。
        if src.target.path.ends_with("/.") {
            return Err(name_err("copy_to target path must not end with a '.'"));
        }
        // 空コンポーネント (`/tmp//x`) は Path::components() の正規化で消えるため、
        // ParentDir 検査では捕捉できない。tar エントリ名に `tmp//x` がそのまま載ると
        // daemon が正しく展開しない (実測で確認済み) ため、文字列で明示的に拒否する。
        if src.target.path.contains("//") {
            return Err(name_err("copy_to target path must not contain '//'"));
        }
        // file_name() が None になる場合 (例: "/tmp/..") は拒否。
        if target_path.file_name().is_none() {
            return Err(name_err("copy_to target path must have a file name"));
        }
        // 中間・先頭の `..` (ParentDir) を含むパスは拒否する。
        // `..` がそのまま tar エントリ名に載ると daemon の挙動依存になり、
        // 解決された場合はコンテナ内の任意ファイルをサイレント上書きし得る。
        // 末尾 `..` は file_name() チェックが先に捕捉する (エラー文言は既存のまま)。
        // 中間 CurDir (`/tmp/./x`) は実測で daemon が受理するため許容する。
        if target_path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(name_err("copy_to target path must not contain '..'"));
        }
        let relative = make_path_relative(&src.target.path)?;
        let mode = src.target.mode;
        let uid = src.target.uid;
        let gid = src.target.gid;

        let mut builder = UstarBuilder::new();
        match &src.source {
            CopyDataSource::File(path) => {
                let meta = tokio::fs::symlink_metadata(path)
                    .await
                    .map_err(|e| crate::Error::other(io_error_with_host_path(path, e)))?;
                let ft = meta.file_type();
                if ft.is_symlink() {
                    return Err(name_err(format!(
                        "copy_to source is a symlink: {}",
                        path.display()
                    )));
                }
                if ft.is_dir() {
                    append_ancestor_directories(&mut builder, &relative, uid, gid)?;
                    builder
                        .append_directory(&format!("{relative}/"), 0o755, uid, gid)
                        .map_err(crate::Error::other)?;
                    // 空ディレクトリでも root エントリだけで成功する。
                    append_host_directory(&mut builder, path, &relative, mode, uid, gid)?;
                } else if ft.is_file() {
                    append_ancestor_directories(&mut builder, &relative, uid, gid)?;
                    // 1 ファイルあたりの 64 MiB 上限を読み込み前にメタデータで確認する。
                    check_file_size_limit(path, meta.len())?;
                    let data = read_file_limited_async(path).await?;
                    builder
                        .append_file(&relative, &data, mode, uid, gid)
                        .map_err(crate::Error::other)?;
                } else {
                    return Err(name_err(
                        "copy_to source is not a regular file or directory",
                    ));
                }
            }
            CopyDataSource::Data(data) => {
                append_ancestor_directories(&mut builder, &relative, uid, gid)?;
                builder
                    .append_file(&relative, data, mode, uid, gid)
                    .map_err(crate::Error::other)?;
            }
        }
        let tar = builder.finish().map_err(crate::Error::other)?;
        // 本家 testcontainers-rs と同様、常にコンテナルートへ展開する。
        client.copy_to(id, "/", tar).await?;
    }

    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn unique_suffix_has_no_collision_under_parallel_generation() {
        // 並列に大量生成しても ID サフィックスが衝突しないこと。
        let handles: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(|| (0..1000).map(|_| unique_suffix()).collect::<Vec<_>>()))
            .collect();
        let mut all: Vec<String> = handles
            .into_iter()
            .flat_map(|h| h.join().expect("スレッドが panic しないこと"))
            .collect();
        let total = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), total, "unique_suffix should never collide");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn log_fd_required_error_includes_cause() {
        // 原因エラーがメッセージに含まれること。
        let cause = crate::Error::other("simulated containerLogs failure");
        let err = log_fd_required_error(&cause);
        let msg = err.to_string();
        assert!(
            msg.contains("log wait requires log file descriptors, but containerLogs failed:"),
            "明示メッセージが含まれること: {msg}"
        );
        assert!(
            msg.contains("simulated containerLogs failure"),
            "原因が含まれること: {msg}"
        );
    }

    #[tokio::test]
    async fn write_copy_data_temp_creates_file_with_mode_600() {
        // 一時ファイルが mode 0o600 で作成されること。
        use std::os::unix::fs::PermissionsExt;

        let guard = write_copy_data_temp(b"mode-check")
            .await
            .expect("一時ファイルの作成に失敗した");
        let mode = std::fs::metadata(guard.as_path())
            .expect("メタデータの取得に失敗した")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "一時ファイルの mode が 0o600 であること"
        );
        // ガード破棄で後始末する。
    }

    #[test]
    fn validate_kernel_path_accepts_existing_file_and_symlink() {
        // 正常系 (実ファイルとその symlink) が通り、拒否経路の検証だけが CI に残らないこと。
        // カーネルディレクトリは symlink で運用される (既定カーネルも symlink)。
        let dir = std::env::temp_dir().join(format!(
            "shiguredo-container-kernel-{}-{}",
            std::process::id(),
            unique_suffix()
        ));
        std::fs::create_dir_all(&dir).expect("一時ディレクトリの作成に失敗した");
        let file = dir.join("vmlinux");
        std::fs::write(&file, b"kernel").expect("一時ファイルの作成に失敗した");
        let link = dir.join("vmlinux-link");
        std::os::unix::fs::symlink(&file, &link).expect("symlink の作成に失敗した");

        validate_kernel_path(&file).expect("実ファイルは受理されること");
        validate_kernel_path(&link).expect("symlink は実ファイルとして受理されること");

        std::fs::remove_file(&link).expect("symlink の削除に失敗した");
        std::fs::remove_file(&file).expect("一時ファイルの削除に失敗した");
        std::fs::remove_dir(&dir).expect("一時ディレクトリの削除に失敗した");
    }
}

/// Linux: `build_container_config` のポート合成 / env 畳み込みと
/// `linux_unsupported_request_reason` を検証する。
///
/// 既存の macOS 向け `mod tests` は触らず、別モジュールとして追加する。
#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use std::borrow::Cow;

    use crate::core::ports::IntoContainerPort;
    use crate::{ContainerRequest, GenericImage, Image, ImageExt};

    use super::{build_container_config, linux_unsupported_request_reason};

    /// 既定 env を返すテスト専用イメージ。env 畳み込みの検証に使う。
    ///
    /// `GenericImage` は既定 env を持たないため、Image 側 env と `with_env_var` の
    /// 同名キーを作るには既定 env を返す Image impl が別途必要。
    /// 統合テスト (`tests/container_linux.rs`) の同名フィクスチャと内容を揃えること。
    struct DefaultEnvImage;

    impl Image for DefaultEnvImage {
        fn name(&self) -> &str {
            "alpine"
        }

        fn image_selection(&self) -> crate::core::ImageSelection {
            crate::core::ImageSelection::from_tag("latest")
        }

        fn ready_conditions(&self) -> Vec<crate::core::WaitFor> {
            Vec::new()
        }

        fn env_vars(
            &self,
        ) -> impl IntoIterator<Item = (impl Into<Cow<'_, str>>, impl Into<Cow<'_, str>>)> {
            [("FOO", "from_image"), ("IMAGE_ONLY", "from_image_only")]
        }
    }

    #[test]
    fn env_vars_are_folded_with_request_winning_in_config_env() {
        // Image 既定 env と with_env_var が同名キーを持つとき、Config.Env に 1 件だけ
        // 畳まれ、リクエスト側の値が残ること (macOS の build_config と同一規則)。
        // 非重複キー (IMAGE_ONLY / REQ_ONLY) は両側から素通しされること。
        let req: ContainerRequest<DefaultEnvImage> = ContainerRequest::from(DefaultEnvImage)
            .with_cmd(["sleep", "1"])
            .with_env_var("FOO", "from_request")
            .with_env_var("REQ_ONLY", "from_request_only");
        let cfg = build_container_config(&req);

        assert_eq!(
            cfg.env,
            vec![
                "FOO=from_request".to_string(),
                "IMAGE_ONLY=from_image_only".to_string(),
                "REQ_ONLY=from_request_only".to_string(),
            ]
        );
    }

    #[test]
    fn masked_readonly_paths_are_unsupported_on_linux() {
        // with_masked_paths / with_readonly_paths は空リストでも Linux では start 時に明示エラーになること。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_cmd(["sleep", "1"])
            .with_masked_paths(std::iter::empty::<String>());
        assert_eq!(
            linux_unsupported_request_reason(&req),
            Some("with_masked_paths() is not implemented on Linux")
        );

        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_cmd(["sleep", "1"])
            .with_readonly_paths(["/etc"]);
        assert_eq!(
            linux_unsupported_request_reason(&req),
            Some("with_readonly_paths() is not implemented on Linux")
        );
    }

    #[test]
    fn kernel_is_unsupported_on_linux() {
        // with_kernel は macOS のみ対応のため、Linux では start 時に明示エラーになること。
        // Docker Engine API はホストとカーネルを共有するためコンテナ単位で指定できない。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_cmd(["sleep", "1"])
            .with_kernel("/tmp/vmlinux");
        assert_eq!(
            linux_unsupported_request_reason(&req),
            Some("with_kernel() is not implemented on Linux")
        );
    }

    #[test]
    fn expose_only_gets_host_port_zero() {
        // with_exposed_port のみのとき host_port 0 の PortMapping が 1 本載ること。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_exposed_port(80.tcp())
            .with_cmd(["sleep", "1"]);
        let cfg = build_container_config(&req);
        assert_eq!(cfg.ports.len(), 1, "expose のみなら 1 本であること");
        assert_eq!(cfg.ports[0].container_port(), 80.tcp());
        assert_eq!(
            cfg.ports[0].host_port(),
            0,
            "create 前は Docker ランダム割当用に host_port が 0 であること"
        );
    }

    #[test]
    fn mapped_port_takes_precedence_over_same_expose() {
        // 同番号・同プロトコルでは明示マッピングが優先され、自動追加されないこと。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_exposed_port(80.tcp())
            .with_mapped_port(18080, 80.tcp())
            .with_cmd(["sleep", "1"]);
        let cfg = build_container_config(&req);
        assert_eq!(cfg.ports.len(), 1, "重複は 1 本に収まること");
        assert_eq!(cfg.ports[0].host_port(), 18080);
        assert_eq!(cfg.ports[0].container_port(), 80.tcp());
    }

    #[test]
    fn mapped_zero_takes_precedence_over_same_expose() {
        // host_port 0 の明示マッピングも同判定で優先され、expose で二重にならないこと。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_exposed_port(80.tcp())
            .with_mapped_port(0, 80.tcp())
            .with_cmd(["sleep", "1"]);
        let cfg = build_container_config(&req);
        assert_eq!(cfg.ports.len(), 1, "重複は 1 本に収まること");
        assert_eq!(cfg.ports[0].host_port(), 0);
        assert_eq!(cfg.ports[0].container_port(), 80.tcp());
    }

    #[test]
    fn different_protocol_same_number_keeps_both() {
        // 同番号・異プロトコルは別エントリとして両方載ること。
        // with_exposed_port は GenericImage のメソッドなので mapped より先に呼ぶ。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_exposed_port(80.udp())
            .with_mapped_port(18080, 80.tcp())
            .with_cmd(["sleep", "1"]);
        let cfg = build_container_config(&req);
        assert_eq!(cfg.ports.len(), 2, "異 proto は 2 本であること");
        assert!(
            cfg.ports
                .iter()
                .any(|p| p.container_port() == 80.tcp() && p.host_port() == 18080),
            "tcp の明示マッピングが残ること"
        );
        assert!(
            cfg.ports
                .iter()
                .any(|p| p.container_port() == 80.udp() && p.host_port() == 0),
            "udp の expose が host_port 0 で追加されること"
        );
    }

    #[test]
    fn empty_expose_leaves_ports_empty() {
        // expose も mapped も無いとき ports は空のままであること。
        let req: ContainerRequest<GenericImage> =
            GenericImage::new("alpine", "latest").with_cmd(["sleep", "1"]);
        let cfg = build_container_config(&req);
        assert!(cfg.ports.is_empty(), "ports が空であること");
    }

    #[test]
    fn duplicate_expose_collapses_to_one_mapping() {
        // 同じ ContainerPort を二重に expose しても PortMapping は 1 本であること。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_exposed_port(80.tcp())
            .with_exposed_port(80.tcp())
            .with_cmd(["sleep", "1"]);
        let cfg = build_container_config(&req);
        assert_eq!(cfg.ports.len(), 1, "二重 expose は 1 本に収まること");
        assert_eq!(cfg.ports[0].host_port(), 0);
        assert_eq!(cfg.ports[0].container_port(), 80.tcp());
    }
}
