//! `ContainerRequest` と関連型。
//! testcontainers-rs 0.29 のサブセット (差分の正は `docs/TESTCONTAINERS.md`)。

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt::{Debug, Formatter},
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    Error, Image,
    core::{
        ContainerState,
        copy::CopyToContainer,
        error::ClientError,
        healthcheck::Healthcheck,
        image::{ImageReference, ImageSelection, exec::ExecCommand},
        logs::consumer::LogConsumer,
        mounts::Mount,
        network::{NetworkAttachment, NetworkAttachments},
        ports::ContainerPort,
        wait::WaitFor,
    },
};

/// 起動待機 (ready_conditions) の既定タイムアウト。
///
/// start 側 (`run_ready_sequence`) と exec 側 (`ContainerAsync::exec`) で共用する。
/// `ContainerRequest::startup_timeout` 未設定時にこの値が使われる。
pub(crate) const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

/// コンテナ起動のリクエスト。`Image` に設定を重ねて作る。
#[must_use]
pub struct ContainerRequest<I: Image> {
    pub(crate) image: I,
    pub(crate) overridden_cmd: Vec<String>,
    pub(crate) image_name: Option<String>,
    pub(crate) image_selection: Option<ImageSelection>,
    pub(crate) container_name: Option<String>,
    pub(crate) hostname: Option<String>,
    pub(crate) networks: NetworkAttachments,
    pub(crate) labels: BTreeMap<String, String>,
    pub(crate) env_vars: BTreeMap<String, String>,
    pub(crate) hosts: BTreeMap<String, ExtraHost>,
    pub(crate) mounts: Vec<Mount>,
    pub(crate) health_check: Option<Healthcheck>,
    pub(crate) copy_to_sources: Vec<CopyToContainer>,
    pub(crate) ports: Option<Vec<PortMapping>>,
    pub(crate) privileged: bool,
    pub(crate) readonly_rootfs: bool,
    pub(crate) cap_add: Option<Vec<String>>,
    pub(crate) cap_drop: Option<Vec<String>>,
    pub(crate) shm_size: Option<u64>,
    pub(crate) ready_conditions: Option<Vec<WaitFor>>,
    pub(crate) startup_timeout: Option<Duration>,
    pub(crate) working_dir: Option<String>,
    pub(crate) user: Option<String>,
    pub(crate) open_stdin: Option<bool>,
    pub(crate) log_consumers: Vec<Box<dyn LogConsumer + 'static>>,
    pub(crate) init: bool,
    pub(crate) platform: Option<String>,
    pub(crate) ssh: bool,
    pub(crate) masked_paths: Option<Vec<String>>,
    pub(crate) readonly_paths: Option<Vec<String>>,
    pub(crate) kernel: Option<PathBuf>,
}

/// ポートマッピング。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortMapping {
    pub(crate) host_port: u16,
    pub(crate) container_port: ContainerPort,
}

/// extra_hosts 用のホスト指定。
#[derive(Debug, Clone, Copy)]
pub enum ExtraHost {
    /// 固定の IP アドレス。
    Addr(IpAddr),
    /// ホストのゲートウェイアドレス (Docker の `host-gateway` 相当)。
    HostGateway,
}

// 本家 testcontainers-rs と同じ公開 API。macOS 経路では match で直接分解しており本 impl を経由しないが、
// Linux (Docker) 経路の extra_hosts 変換で利用するため意図的に保持する。
impl std::fmt::Display for ExtraHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtraHost::Addr(a) => write!(f, "{a}"),
            ExtraHost::HostGateway => write!(f, "host-gateway"),
        }
    }
}

impl<I: Image> ContainerRequest<I> {
    /// イメージを返す。
    pub fn image(&self) -> &I {
        &self.image
    }

    /// 最初に設定されたネットワーク名またはモードを返す。
    ///
    /// すべての添付を確認するには [`ContainerRequest::networks`] を使う。
    pub fn network(&self) -> Option<&str> {
        self.networks.first_name()
    }

    /// 設定されたすべてのネットワーク添付を、設定順で返す。
    pub fn networks(&self) -> &[NetworkAttachment] {
        self.networks.as_slice()
    }

    /// 最初のネットワーク添付のエイリアスを返す (shiguredo 拡張)。
    ///
    /// ネットワークごとのエイリアスは [`ContainerRequest::networks`] の
    /// [`NetworkAttachment::aliases`] で取得すること。
    pub fn network_aliases(&self) -> &[String] {
        self.networks
            .as_slice()
            .first()
            .map(NetworkAttachment::aliases)
            .unwrap_or(&[])
    }

    /// ラベル一覧を返す。
    pub fn labels(&self) -> &BTreeMap<String, String> {
        &self.labels
    }

    /// コンテナ名を返す。
    pub fn container_name(&self) -> &Option<String> {
        &self.container_name
    }

    /// ホスト名を返す。
    pub fn hostname(&self) -> Option<&str> {
        self.hostname.as_deref()
    }

    /// 環境変数を返す。`Image::env_vars` とリクエスト側の設定をマージした結果。
    pub fn env_vars(&self) -> impl Iterator<Item = (Cow<'_, str>, Cow<'_, str>)> {
        self.image
            .env_vars()
            .into_iter()
            .map(|(name, val)| (name.into(), val.into()))
            .chain(
                self.env_vars
                    .iter()
                    .map(|(name, val)| (name.into(), val.into())),
            )
    }

    /// extra_hosts エントリを返す。
    pub fn hosts(&self) -> impl Iterator<Item = (Cow<'_, str>, &ExtraHost)> {
        self.hosts.iter().map(|(name, host)| (name.into(), host))
    }

    /// マウント一覧を返す。`Image::mounts` とリクエスト側の設定を連結した結果。
    pub fn mounts(&self) -> impl Iterator<Item = &Mount> {
        self.image.mounts().into_iter().chain(self.mounts.iter())
    }

    /// ヘルスチェック設定を返す。
    pub fn health_check(&self) -> Option<&Healthcheck> {
        self.health_check.as_ref()
    }

    /// コンテナへコピーするファイル一覧を返す。
    pub fn copy_to_sources(&self) -> impl Iterator<Item = &CopyToContainer> {
        self.image
            .copy_to_sources()
            .into_iter()
            .chain(self.copy_to_sources.iter())
    }

    /// ポートマッピング一覧を返す。
    pub fn ports(&self) -> Option<&Vec<PortMapping>> {
        self.ports.as_ref()
    }

    /// privileged モードかどうかを返す。
    pub fn privileged(&self) -> bool {
        self.privileged
    }

    /// ルートファイルシステムが読み取り専用かどうかを返す。
    pub fn readonly_rootfs(&self) -> bool {
        self.readonly_rootfs
    }

    /// 追加する Linux capability 一覧を返す。
    pub fn cap_add(&self) -> Option<&Vec<String>> {
        self.cap_add.as_ref()
    }

    /// 削除する Linux capability 一覧を返す。
    pub fn cap_drop(&self) -> Option<&Vec<String>> {
        self.cap_drop.as_ref()
    }

    /// /dev/shm のサイズ (バイト) を返す。
    pub fn shm_size(&self) -> Option<u64> {
        self.shm_size
    }

    /// entrypoint を返す。
    pub fn entrypoint(&self) -> Option<&str> {
        self.image.entrypoint()
    }

    /// CMD を返す。`overridden_cmd` が非空ならそれを、空なら `Image::cmd` を返す。
    pub fn cmd(&self) -> impl Iterator<Item = Cow<'_, str>> {
        // `either` クレートに依存せず、自前で切り替える。
        // `overridden_cmd` が空なら `image.cmd()` を使う。
        if !self.overridden_cmd.is_empty() {
            let front: Vec<Cow<'_, str>> = self.overridden_cmd.iter().map(Cow::from).collect();
            CmdIter {
                front: front.into_iter(),
                back: Vec::new().into_iter(),
            }
        } else {
            let back: Vec<Cow<'_, str>> = self.image.cmd().into_iter().map(Into::into).collect();
            CmdIter {
                front: Vec::new().into_iter(),
                back: back.into_iter(),
            }
        }
    }

    /// モジュールの既定値とリクエストの上書きを解決した完全なイメージ参照を返す。
    ///
    /// 実効的な名前と内容選択を確認するにはこちらを使う。`image()` が返すのは
    /// モジュール自身であり、リクエスト側の上書きは反映されていない。
    pub fn image_reference(&self) -> ImageReference {
        ImageReference::new(
            self.image_name
                .as_deref()
                .unwrap_or_else(|| self.image.name()),
            self.image_selection
                .clone()
                .unwrap_or_else(|| self.image.image_selection()),
        )
    }

    /// Docker に渡す実効的なイメージ参照を文字列で返す。
    pub fn descriptor(&self) -> String {
        self.image_reference().to_string()
    }

    /// リクエストの上書きを保持したまま、イメージ固有の設定を変更する。
    ///
    /// クロージャは同じイメージ型を受け取って返す。リクエスト側の上書き
    /// (`with_tag` など) は、クロージャで変更した既定値より優先される。
    pub fn configure_image(mut self, configure: impl FnOnce(I) -> I) -> Self {
        self.image = configure(self.image);
        self
    }

    /// 準備完了条件を返す。リクエスト側の設定が優先、未設定なら `Image::ready_conditions`。
    pub fn ready_conditions(&self) -> Vec<WaitFor> {
        self.ready_conditions
            .clone()
            .unwrap_or_else(|| self.image.ready_conditions())
    }

    /// 公開ポート一覧を返す。
    pub fn expose_ports(&self) -> &[ContainerPort] {
        self.image.expose_ports()
    }

    /// 起動後に実行するコマンドを返す。
    pub fn exec_after_start(
        &self,
        cs: ContainerState,
    ) -> std::result::Result<Vec<ExecCommand>, Error> {
        self.image.exec_after_start(cs)
    }

    /// 起動タイムアウトを返す。
    pub fn startup_timeout(&self) -> Option<Duration> {
        self.startup_timeout
    }

    /// 作業ディレクトリを返す。
    pub fn working_dir(&self) -> Option<&str> {
        self.working_dir.as_deref()
    }

    /// 実行ユーザーを返す。
    pub fn user(&self) -> Option<&str> {
        self.user.as_deref()
    }

    /// stdin を開くかどうかを返す。
    pub fn open_stdin(&self) -> Option<bool> {
        self.open_stdin
    }

    /// init プロセスが有効かどうかを返す。
    pub fn init(&self) -> bool {
        self.init
    }

    /// プラットフォーム指定を返す。
    pub fn platform(&self) -> &Option<String> {
        &self.platform
    }

    /// SSH 転送が有効かどうかを返す。
    pub fn ssh(&self) -> bool {
        self.ssh
    }

    /// OCI `maskedPaths` (Apple container 1.2.0 以上) を返す。
    ///
    /// `None` はランタイム既定セット、`Some(vec![])` は既定の無効化、
    /// 明示リストは既定を完全に上書きする。
    pub fn masked_paths(&self) -> Option<&Vec<String>> {
        self.masked_paths.as_ref()
    }

    /// OCI `readonlyPaths` (Apple container 1.2.0 以上) を返す。
    ///
    /// `None` はランタイム既定、`Some(vec![])` は既定の無効化、
    /// 明示リストは既定を完全に上書きする。
    pub fn readonly_paths(&self) -> Option<&Vec<String>> {
        self.readonly_paths.as_ref()
    }

    /// コンテナが使うカスタムカーネルのパスを返す。
    ///
    /// `None` はランタイム既定カーネル。macOS (Apple container) のみ対応する。
    pub fn kernel(&self) -> Option<&Path> {
        self.kernel.as_deref()
    }
}

impl<I: Image> From<I> for ContainerRequest<I> {
    fn from(image: I) -> Self {
        Self {
            image,
            overridden_cmd: Vec::new(),
            image_name: None,
            image_selection: None,
            container_name: None,
            hostname: None,
            networks: NetworkAttachments::default(),
            labels: BTreeMap::from([
                ("org.testcontainers".to_string(), "true".to_string()),
                (
                    "org.testcontainers.managed-by".to_string(),
                    "testcontainers".to_string(),
                ),
            ]),
            env_vars: BTreeMap::default(),
            hosts: BTreeMap::default(),
            mounts: Vec::new(),
            health_check: None,
            copy_to_sources: Vec::new(),
            ports: None,
            privileged: false,
            readonly_rootfs: false,
            cap_add: None,
            cap_drop: None,
            shm_size: None,
            ready_conditions: None,
            startup_timeout: None,
            working_dir: None,
            user: None,
            open_stdin: None,
            log_consumers: vec![],
            init: false,
            platform: None,
            ssh: false,
            masked_paths: None,
            readonly_paths: None,
            kernel: None,
        }
    }
}

impl PortMapping {
    pub(crate) fn new(local: u16, internal: ContainerPort) -> Self {
        Self {
            host_port: local,
            container_port: internal,
        }
    }

    /// ホスト側のポート番号を返す。
    pub fn host_port(&self) -> u16 {
        self.host_port
    }

    /// コンテナ側のポートを返す。
    pub fn container_port(&self) -> ContainerPort {
        self.container_port
    }
}

/// ネットワークエイリアスの共通検証。
///
/// 空文字列と重複を拒否する。DNS 名としての妥当性と個数上限はランタイムごとに
/// 異なるため、macOS は `container_cfg::validate_macos_network_aliases` で追加検証する。
/// Docker は 1 ラベルの名前も受け付けるため、ここでは名前の形を制限しない。
#[cfg_attr(all(target_os = "linux", not(test)), expect(dead_code))]
pub(crate) fn validate_network_aliases(aliases: &[String]) -> crate::core::error::Result<()> {
    let mut seen = BTreeSet::new();
    for alias in aliases {
        if alias.is_empty() {
            return Err(
                ClientError::Configuration("network alias must not be empty".into()).into(),
            );
        }
        // DNS 名は大文字小文字を区別せず、末尾のドットは完全修飾名の印でしかない。
        // Apple container も同じ正規化で重複を判定するため、ここでも揃える。
        let key = alias
            .strip_suffix('.')
            .unwrap_or(alias)
            .to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(
                ClientError::Configuration(format!("duplicate network alias: {alias:?}")).into(),
            );
        }
    }
    Ok(())
}

/// Linux (Docker Engine API) のネットワーク添付を検証する。
///
/// Docker はエイリアスを user-defined network でのみ解決する。モード
/// (`default` / `bridge` / `host` / `none` / `container:<id>`) は単独でのみ使え、
/// エイリアスも付けられない。named network は複数指定できる。
#[cfg(any(target_os = "linux", test))]
pub(crate) fn validate_linux_network_attachments(
    networks: &[NetworkAttachment],
) -> crate::core::error::Result<()> {
    let mut attachments = NetworkAttachments::default();
    for network in networks {
        attachments.add(network.clone());
    }
    attachments
        .validate_docker()
        .map_err(|error| ClientError::NetworkConfiguration(error).into())
}

/// 同一コンテナポート (proto 込み) への重複マッピングを検出してエラーにする。
///
/// `with_mapped_port(8080, 80.tcp()).with_mapped_port(8081, 80.tcp())` のように
/// 同一コンテナポートへ複数のホストポートをマッピングすると、Linux の
/// `build_port_bindings` は後勝ちで 1 本だけを送信し (先のマッピングが黙って消える)、
/// macOS の `build_config` は重複 `PortCfg` をそのまま XPC に送る。
/// 黙って潰れる挙動をなくすため、pull 前検証 (Linux は `linux_unsupported_request_reason` の
/// 直後、macOS は `reject_sctp_ports` の直後) で明示エラーにする (fail-fast)。
///
/// 判定は `ContainerPort` 完全一致 (proto 込み)。同番号・異プロトコルは別エントリ
/// として共存させる (既存の mapped vs expose の異プロトコル共存テスト
/// `different_protocol_same_number_keeps_both` を維持)。
///
/// ホストポート側の重複 (同一ホストポートへの複数マッピング) はこの関数の対象外。
/// macOS は `build_config` が `duplicate host port mapping` で、Linux は Docker が
/// `port is already allocated` で明示エラーにする。
pub(crate) fn reject_duplicate_mapped_ports(
    ports: &[PortMapping],
) -> crate::core::error::Result<()> {
    let mut seen: BTreeMap<ContainerPort, u16> = BTreeMap::new();
    for p in ports {
        if let Some(previous) = seen.insert(p.container_port, p.host_port) {
            return Err(Error::other(format!(
                "duplicate container port mapping: container port {} is mapped to \
                 both host ports {previous} and {}",
                p.container_port, p.host_port
            )));
        }
    }
    Ok(())
}

impl<I: Image + Debug> Debug for ContainerRequest<I> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let mut repr = f.debug_struct("ContainerRequest");
        repr.field("image", &self.image)
            .field("overridden_cmd", &self.overridden_cmd)
            .field("image_name", &self.image_name)
            .field("image_selection", &self.image_selection)
            .field("container_name", &self.container_name)
            .field("hostname", &self.hostname)
            .field("networks", &self.networks)
            .field("labels", &self.labels)
            .field("env_vars", &self.env_vars)
            .field("hosts", &self.hosts)
            .field("mounts", &self.mounts)
            .field("health_check", &self.health_check)
            .field("ports", &self.ports)
            .field("privileged", &self.privileged)
            .field("readonly_rootfs", &self.readonly_rootfs)
            .field("cap_add", &self.cap_add)
            .field("cap_drop", &self.cap_drop)
            .field("shm_size", &self.shm_size)
            .field("startup_timeout", &self.startup_timeout)
            .field("working_dir", &self.working_dir)
            .field("user", &self.user)
            .field("open_stdin", &self.open_stdin)
            .field("init", &self.init)
            .field("platform", &self.platform)
            .field("ssh", &self.ssh)
            .field("masked_paths", &self.masked_paths)
            .field("readonly_paths", &self.readonly_paths)
            .field("kernel", &self.kernel);
        repr.finish()
    }
}

/// `cmd` のイテレーター。`overridden_cmd` が空なら `image.cmd()` に切り替える。
/// `either` クレートに依存しないための自前実装。
pub(crate) struct CmdIter<'a> {
    pub(crate) front: std::vec::IntoIter<Cow<'a, str>>,
    pub(crate) back: std::vec::IntoIter<Cow<'a, str>>,
}

impl<'a> Iterator for CmdIter<'a> {
    type Item = Cow<'a, str>;

    fn next(&mut self) -> Option<Self::Item> {
        self.front.next().or_else(|| self.back.next())
    }
}

#[cfg(test)]
mod tests {
    use crate::{GenericImage, ImageExt};

    use super::*;

    #[test]
    fn kernel_setter_is_exposed_by_accessor_and_overwrites_on_repeat_calls() {
        // with_kernel は kernel() に反映されること。未指定は None、複数回呼び出しは
        // 後から指定したパスで上書きされること (with_ready_conditions と同じパターン)。
        let req = ContainerRequest::from(GenericImage::new("alpine", "latest"));
        assert_eq!(req.kernel(), None, "未指定は None であること");

        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_kernel("/tmp/first-vmlinux")
            .with_kernel("/tmp/second-vmlinux");
        assert_eq!(
            req.kernel(),
            Some(Path::new("/tmp/second-vmlinux")),
            "後から指定したパスで上書きされること"
        );
    }

    #[test]
    fn reject_duplicate_mapped_ports_detects_same_container_port() {
        // 同一コンテナポート (proto 込み) への重複マッピングはエラーになること。
        let ports = vec![
            PortMapping::new(8080, ContainerPort::Tcp(80)),
            PortMapping::new(8081, ContainerPort::Tcp(80)),
        ];
        let err = reject_duplicate_mapped_ports(&ports).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("duplicate container port mapping"),
            "エラーに duplicate container port mapping を含むこと: {msg}"
        );
        assert!(
            msg.contains("80/tcp"),
            "エラーにコンテナポートを含むこと: {msg}"
        );
        assert!(
            msg.find("8080")
                .expect("先に登録したホストポート 8080 が現れること")
                < msg
                    .find("8081")
                    .expect("後に登録したホストポート 8081 が現れること"),
            "先に登録したホストポートが先に現れること: {msg}"
        );
    }

    #[test]
    fn reject_duplicate_mapped_ports_detects_identical_mapping() {
        // 完全同一のマッピング (同一ホストポート + 同一コンテナポート) もエラーになること。
        let ports = vec![
            PortMapping::new(8080, ContainerPort::Tcp(80)),
            PortMapping::new(8080, ContainerPort::Tcp(80)),
        ];
        reject_duplicate_mapped_ports(&ports).expect_err("完全同一マッピングも重複であること");
    }

    #[test]
    fn reject_duplicate_mapped_ports_detects_triple_mapping() {
        // 3 重以上の重複もエラーになること (最初の競合ペアを報告する)。
        let ports = vec![
            PortMapping::new(8080, ContainerPort::Tcp(80)),
            PortMapping::new(8081, ContainerPort::Tcp(80)),
            PortMapping::new(8082, ContainerPort::Tcp(80)),
        ];
        let err = reject_duplicate_mapped_ports(&ports).unwrap_err();
        assert!(
            err.to_string().contains("8080") && err.to_string().contains("8081"),
            "最初の競合ペア (8080 / 8081) を報告すること: {err}"
        );
    }

    #[test]
    fn reject_duplicate_mapped_ports_detects_sctp_duplicate() {
        // SCTP 同士の重複も検出されること (Linux ではこの経路が実経路になる)。
        let ports = vec![
            PortMapping::new(8080, ContainerPort::Sctp(80)),
            PortMapping::new(8081, ContainerPort::Sctp(80)),
        ];
        reject_duplicate_mapped_ports(&ports).expect_err("SCTP の重複もエラーになること");
    }

    #[test]
    fn reject_duplicate_mapped_ports_keeps_different_protocol() {
        // 同番号・異プロトコルは別エントリとして共存できること。
        let ports = vec![
            PortMapping::new(8080, ContainerPort::Tcp(80)),
            PortMapping::new(8081, ContainerPort::Udp(80)),
            PortMapping::new(8082, ContainerPort::Sctp(80)),
        ];
        reject_duplicate_mapped_ports(&ports).expect("異プロトコルは重複とみなさないこと");
    }

    #[test]
    fn reject_duplicate_mapped_ports_accepts_single_mapping() {
        // 単一マッピングはエラーにならないこと。
        let ports = vec![PortMapping::new(8080, ContainerPort::Tcp(80))];
        reject_duplicate_mapped_ports(&ports).expect("単一マッピングはエラーにならないこと");
    }

    #[test]
    fn reject_duplicate_mapped_ports_accepts_empty() {
        // 空リストはエラーにならないこと。
        reject_duplicate_mapped_ports(&[]).expect("空リストはエラーにならないこと");
    }

    #[test]
    fn network_aliases_are_appended_and_exposed_by_accessor() {
        // with_network_alias と with_network_aliases が追加され、accessor で
        // 指定順に取得できること。未指定時は空であること。
        let req = ContainerRequest::from(GenericImage::new("alpine", "latest"));
        assert!(req.network_aliases().is_empty(), "未指定時は空であること");

        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_network("test-net")
            .with_network_alias("api.example.test")
            .with_network_aliases(["db.example.test", "cache.example.test"]);
        assert_eq!(
            req.network_aliases().to_vec(),
            vec![
                "api.example.test".to_string(),
                "db.example.test".to_string(),
                "cache.example.test".to_string(),
            ],
            "指定順に追加されること"
        );
        assert_eq!(req.network(), Some("test-net"));
    }

    #[test]
    fn validate_network_aliases_rejects_empty_and_duplicate() {
        // 空文字列と重複は両バックエンド共通で拒否すること。
        let err = validate_network_aliases(&["".to_string()]).unwrap_err();
        assert!(
            err.to_string().contains("must not be empty"),
            "空文字列はエラーになること: {err}"
        );

        let err = validate_network_aliases(&[
            "api.example.test".to_string(),
            "api.example.test".to_string(),
        ])
        .unwrap_err();
        assert!(
            err.to_string().contains("duplicate network alias"),
            "重複はエラーになること: {err}"
        );

        // DNS 名は大文字小文字と末尾ドットを区別しないため、正規化後に同じ名前は
        // 重複として拒否すること。
        let err = validate_network_aliases(&[
            "API.example.test".to_string(),
            "api.example.test.".to_string(),
        ])
        .unwrap_err();
        assert!(
            err.to_string().contains("duplicate network alias"),
            "大文字小文字・末尾ドット違いの重複もエラーになること: {err}"
        );

        validate_network_aliases(&[
            "api.example.test".to_string(),
            "db.example.test".to_string(),
        ])
        .expect("重複しない名前はエラーにならないこと");
    }

    #[test]
    fn validate_linux_network_attachments_rejects_aliases_on_modes() {
        // Docker は user-defined network でのみエイリアスを解決するため、
        // モードに付けたエイリアスはエラーにすること。
        let aliases = vec!["api.example.test".to_string()];
        let err = validate_linux_network_attachments(&[NetworkAttachment::from((
            "default",
            aliases.clone(),
        ))])
        .unwrap_err();
        assert!(
            err.to_string().contains("does not support aliases"),
            "default モードのエイリアスはエラーになること: {err}"
        );

        let err = validate_linux_network_attachments(&[NetworkAttachment::from((
            "bridge",
            aliases.clone(),
        ))])
        .unwrap_err();
        assert!(
            err.to_string().contains("does not support aliases"),
            "組み込みの bridge モードのエイリアスはエラーになること: {err}"
        );

        validate_linux_network_attachments(&[NetworkAttachment::from(("test-net", aliases))])
            .expect("user-defined network ではエラーにならないこと");
        validate_linux_network_attachments(&[]).expect("添付が無くてもエラーにならないこと");
    }

    #[test]
    fn image_selection_overrides_replace_and_last_call_wins() {
        // with_tag / with_digest / with_tag_and_digest は選択を丸ごと置き換え、
        // 最後の呼び出しが勝つこと。
        let image = GenericImage::new("alpine", "3.20");
        assert_eq!(
            image.image_selection(),
            ImageSelection::Tag("3.20".to_string()),
            "GenericImage の既定はタグであること"
        );

        let req: ContainerRequest<GenericImage> =
            image.clone().with_name("ghcr.io/org/app").with_tag("3.21");
        assert_eq!(req.image_reference().name(), "ghcr.io/org/app");
        assert_eq!(
            req.descriptor(),
            "ghcr.io/org/app:3.21",
            "with_name は選択を維持すること"
        );

        let req: ContainerRequest<GenericImage> = image.clone().with_digest("sha256:abc");
        assert_eq!(req.descriptor(), "alpine@sha256:abc");
        assert_eq!(
            req.image_reference().selection(),
            &ImageSelection::Digest("sha256:abc".to_string()),
            "with_digest でダイジェストのみになること"
        );

        let req: ContainerRequest<GenericImage> =
            image.clone().with_digest("sha256:abc").with_tag("3.20");
        assert_eq!(
            req.descriptor(),
            "alpine:3.20",
            "後からのタグ指定がダイジェストを消すこと"
        );

        let req: ContainerRequest<GenericImage> = image
            .clone()
            .with_tag_and_digest("3.20", "sha256:abc")
            .with_tag("3.21");
        assert_eq!(
            req.descriptor(),
            "alpine:3.21",
            "with_tag_and_digest の後も with_tag が勝つこと"
        );

        let req: ContainerRequest<GenericImage> = image.with_tag("3.20@sha256:abc");
        assert_eq!(
            req.descriptor(),
            "alpine:3.20@sha256:abc",
            "with_tag の tag@digest がタグとダイジェストの組として解釈されること"
        );
    }

    #[test]
    fn configure_image_keeps_request_overrides() {
        use crate::core::ports::IntoContainerPort;

        let req: ContainerRequest<GenericImage> = GenericImage::new("redis", "7.4")
            .with_tag("7.4-alpine")
            .configure_image(|image| image.with_exposed_port(6379.tcp()));
        assert_eq!(
            req.descriptor(),
            "redis:7.4-alpine",
            "configure_image の後もリクエストの上書きが優先されること"
        );
        assert_eq!(
            req.expose_ports(),
            &[6379.tcp()],
            "configure_image で変更した既定値が反映されること"
        );
    }

    #[test]
    fn networks_support_multiple_attachments_and_merge_aliases() {
        let req: ContainerRequest<GenericImage> = GenericImage::new("postgres", "17")
            .with_network(("backend", ["database"]))
            .add_network(("monitoring", ["metrics"]))
            .add_network(("backend", ["postgres"]));
        assert_eq!(
            req.network(),
            Some("backend"),
            "先頭のネットワーク名を返すこと"
        );
        assert_eq!(req.networks().len(), 2, "同じ名前は 1 件にまとまること");
        assert_eq!(
            req.networks()[0].aliases(),
            &["database".to_string(), "postgres".to_string()],
            "同名ネットワークのエイリアスがマージされること"
        );
        assert_eq!(
            req.network_aliases(),
            &["database".to_string(), "postgres".to_string()],
            "network_aliases は先頭の添付のエイリアスを返すこと"
        );

        let req = req.with_networks(["only"]);
        assert_eq!(
            req.networks().len(),
            1,
            "with_networks は一覧を置き換えること"
        );
        assert_eq!(req.network(), Some("only"));

        let req = req.with_networks(std::iter::empty::<NetworkAttachment>());
        assert!(req.networks().is_empty(), "空の一覧で添付を消せること");
        assert_eq!(req.network(), None);
    }

    #[test]
    fn with_network_alias_without_network_uses_default_attachment() {
        // ネットワーク未指定でエイリアスだけを指定した場合は Apple container の
        // 既定ネットワーク名 default の添付になること。
        let req: ContainerRequest<GenericImage> = GenericImage::new("alpine", "latest")
            .with_network_alias("api.example.test")
            .with_network_aliases(["db.example.test"]);
        assert_eq!(req.network(), Some("default"));
        assert_eq!(req.networks().len(), 1);
        assert_eq!(
            req.network_aliases(),
            &[
                "api.example.test".to_string(),
                "db.example.test".to_string()
            ]
        );
    }

    #[test]
    fn default_labels_match_testcontainers() {
        // 0.29 で追加された既定ラベルが labels() に見えること。
        let req = ContainerRequest::from(GenericImage::new("alpine", "latest"));
        assert_eq!(
            req.labels().get("org.testcontainers").map(String::as_str),
            Some("true"),
            "org.testcontainers=true が既定で付くこと"
        );
        assert_eq!(
            req.labels()
                .get("org.testcontainers.managed-by")
                .map(String::as_str),
            Some("testcontainers"),
            "managed-by ラベルが既定で付くこと"
        );
        let req = req.with_label("org.testcontainers", "false");
        assert_eq!(
            req.labels().get("org.testcontainers").map(String::as_str),
            Some("false"),
            "明示指定で既定値を上書きできること"
        );
    }
}
