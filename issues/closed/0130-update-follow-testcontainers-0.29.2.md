# testcontainers-rs 0.29.2 のリリースに追従する

- Created: 2026-12-19
- Completed: 2026-12-19
- Branch: feature/update-testcontainers-0.29
- Polished: {YYYY-MM-DD}

## 目的

testcontainers-rs 0.29.0 (2026-12-12)、0.29.1 (同日)、0.29.2 (同日) がリリースされた。本クレートは 0.28.0 の公開 API を基準にしているため、0.29.2 の変更のうち本クレートで追従できるものを取り込み、比較表の基準を 0.29.2 に更新する。

## 現状

- docs/TESTCONTAINERS.md は testcontainers-rs 0.28.0 (bollard 0.21) を基準にしている。
- `Image::tag()` や `with_network(impl Into<String>)` など、0.28.0 の API をそのまま持っている。
- 0.29.0 では Image selection (tag / digest / tag+digest) の型が導入され、`Image::tag()` が `image_selection()` に置き換わった。`NetworkAttachment` によるネットワーク単位のエイリアスと複数ネットワーク添付、`ContainerState::endpoint()` などの address family を考慮した endpoint 解決、`exec_after_start_async` などが追加された。
- 本クレートに既にある `with_network_alias` / `with_network_aliases` は shiguredo 拡張として維持し、0.29 の `NetworkAttachment` と併用できるようにする。

## 設計方針

### 0.29.2 の主な変更

- Image: `Image::tag()` を `Image::image_selection() -> ImageSelection` に置き換え。`ImageSelection` (Tag / Digest / TagAndDigest)、`ImageReference`、`ParseImageReferenceError` を追加。`ImageExt::with_digest` / `with_tag_and_digest` を追加し、`with_tag` は `tag@digest` を解釈して最後の呼び出しが勝つ。`with_name` は selection を維持する。`ContainerRequest::image_reference()` / `configure_image()`、`GenericImage::new_with_selection` / `From<ImageReference>` を追加。
- Network: `NetworkAttachment`、`NetworkConfigurationError`、`NetworkReuseError` を追加。`ImageExt::with_network` が `impl Into<NetworkAttachment>` を受け取り、`with_networks` / `add_network` を追加。`ContainerRequest::network()` は `Option<&str>` に、`networks()` が追加。
- ContainerState: `ports()` と `endpoint()` を追加。`Ports::bindings()`、`ContainerAsync::get_endpoint` / `Container::get_endpoint`、`EndpointError` を追加。0.29.2 で host の address family と binding の family を一致させる修正が入っている。
- Image: `exec_after_start_async` フックが追加され、ランナーはこちらを呼ぶ。
- Copy: `CopyDataSource::Data` が `Cow<'static, [u8]>` になり、静的バイト列・文字列・`&Path` からの変換が追加された。
- 既定ラベルに `org.testcontainers=true` を追加 (managed-by も含め `labels()` に現れる)。
- `TESTCONTAINERS_HOST_OVERRIDE` で `get_host()` の返すホストを上書きできる。
- その他: 0.29 は起動失敗時のコンテナ削除、watchdog の 2 回目のシグナルでの強制削除、Docker host discovery の `${XDG_RUNTIME_DIR}/docker.sock`、Docker API 交渉 (bollard 0.22) を含む。

### 今回追従する範囲

- Image selection 系 API (`ImageSelection` / `ImageReference` / `ParseImageReferenceError` / `Image::image_selection` / `with_digest` / `with_tag_and_digest` / `image_reference` / `configure_image` / `GenericImage` の追加 API)。
- `NetworkAttachment` と `with_networks` / `add_network`、`networks()`。複数ネットワーク添付とネットワーク単位のエイリアスを macOS (XPC の `networks` 配列) と Linux (Docker の primary + `connect` API) の両方で対応する。既存の shiguredo 拡張 `with_network_alias(es)` は最初のネットワーク添付へのエイリアス追加として維持する。
- `ContainerState::ports()` / `endpoint()`、`Ports::bindings()`、`ContainerAsync::get_endpoint` / `Container::get_endpoint`、`EndpointError`、address family 一致の解決、`TESTCONTAINERS_HOST_OVERRIDE`。
- `exec_after_start_async`、`CopyDataSource::Data(Cow<'static, [u8]>)` と静的ソースからの `From` 実装。
- 既定ラベル `org.testcontainers=true` (既存の挙動を合わせて `labels()` に見える形にする)。
- docs/TESTCONTAINERS.md の基準を 0.29.2 に更新し、対応表・サマリを実装に合わせる。

### 今回追従しない範囲 (docs に明記する)

- ネットワークの自動作成・削除 (0.29 の named network を自動作成する挙動)。既存の制約 (利用者が事前に network を作る) を維持する。
- reusable-containers / host-port-exposure / device-requests / ulimit / cgroupns / userns / security-opt / host-config modifier / sync の pause/unpause。
- Docker API version negotiation (bollard 0.22 相当の GET /version 交渉)。本クレートはバージョンなしパスへの独自 HTTP リクエストで、bollard を使わない。
- watchdog の挙動変更 (本クレートは reaper プロセス方式で、0.29 のシグナルハンドラ方式とは設計が異なる)。
- `CopyFromContainerError::UnsupportedEntry(tar::EntryType)` (`tar` クレートを使わないため)。
- `NetworkReuseError` (reuse 機能を持たないため)。

## 完了条件

- Image selection 系 API が実装され、既存の `Image` 実装が `image_selection()` に移行していること。
- `NetworkAttachment` と複数ネットワーク添付・ネットワーク単位エイリアスが両バックエンドで実装されていること。
- `ContainerState::endpoint` / `get_endpoint` / `Ports::bindings` / `EndpointError` / `TESTCONTAINERS_HOST_OVERRIDE` が実装されていること。
- `exec_after_start_async`、`CopyDataSource` の `Cow` 化、既定ラベルが実装されていること。
- docs/TESTCONTAINERS.md、CHANGES.md、README、skills が 0.29.2 の実装と整合していること。
- `cargo fmt` / `cargo clippy` / `cargo test --all-features` が成功すること。

## 解決方法

testcontainers-rs 0.29.2 への追従として、次の API と挙動を実装した。

- Image selection: `ImageSelection` / `ImageReference` / `ParseImageReferenceError` を追加し、`Image::tag()` を `Image::image_selection()` に置き換えた。`ImageExt::with_digest` / `with_tag_and_digest` を追加し、`with_tag` は `tag@digest` を解釈する。`ContainerRequest::image_reference()` / `configure_image()`、`GenericImage::new_with_selection` / `From<ImageReference>` を追加した。`ImageReference` の FromStr は `container_image_dist_ref` で Docker の参照構文とダイジェストを検証する。
- Network: `NetworkAttachment` / `NetworkConfigurationError` を追加し、`ImageExt::with_network` を `impl Into<NetworkAttachment>` に変更した。`with_networks` / `add_network` / `ContainerRequest::networks()` を追加し、複数ネットワーク添付とネットワーク単位のエイリアスを macOS (XPC `networks` 配列) と Linux (作成時 `NetworkMode` + `NetworkingConfig`、追加分は `POST /networks/{id}/connect`) で対応した。既存の `with_network_alias` / `with_network_aliases` は最初の添付へのエイリアス追加として維持した。ネットワークの自動作成・削除は行わない (既存の制約のまま。issues/0131 で対応する)。
- endpoint: `Ports::bindings()`、`ContainerState::ports()` / `endpoint()`、`ContainerAsync::get_endpoint` / `Container::get_endpoint`、`EndpointError` を追加し、ホストを名前解決して address family の合う公開バインディングを選ぶようにした。XPC の `publishedPorts` と Docker の `NetworkSettings.Ports` の HostAddress / HostIp からバインディングを記録する。
- その他: `Image::exec_after_start_async` を追加してランナーと再起動経路で呼ぶようにした。`CopyDataSource::Data` を `Cow<'static, [u8]>` にして String / &'static str / &'static [u8] / &'static [u8; N] / &Path の From を追加した。既定ラベル `org.testcontainers=true` / `org.testcontainers.managed-by=testcontainers` を追加した。`TESTCONTAINERS_HOST_OVERRIDE` を実装し、不正値は `ClientError::Configuration` にした。`ClientError::NetworkConfiguration` / `ConnectNetwork` を追加した。
- 単体テスト (ImageSelection / ImageReference / ContainerRequest / NetworkAttachment / endpoint 解決 / host override / exec フック / ポートバインディング) と、macOS 統合テスト (複数ネットワーク添付、digest 指定起動、既定ラベル、get_endpoint、静的 copy ソース) を追加した。Linux 統合テスト (複数ネットワーク添付・digest 指定起動) も追加した。

ドキュメントは docs/TESTCONTAINERS.md を 0.29.2 基準に更新し、追従範囲・新 API の表・サマリ件数 (対応 330 / 部分対応 18 / なし 65 / shiguredo 拡張 28 / 未実装 (XPC 制約) 4 / 合計 445) を更新した。CHANGES.md と skills/shiguredo-container/SKILL.md も更新した。

検証:

- `RUN_CONTAINER_TESTS=1 cargo test --all-features` (macOS 27.3 / Apple container 1.8.0): 404 テスト成功、0 失敗 (lib 283、macOS 統合テスト 99、その他 22)。
- `RUN_CONTAINER_TESTS=1 RUN_HOST_NETWORK_TESTS=1 cargo test --all-features --test nginx_http11 -- --nocapture --test-threads=1`: 3 テスト成功 (追加した get_endpoint の実接続テストを含む)。
- `RUN_CONTAINER_TESTS=1 RUN_HOST_NETWORK_TESTS=1 cargo test --all-features --test container_macos xpc_nginx_ -- --nocapture --test-threads=1`: 5 テスト成功。
- `cargo clippy --all-targets --all-features -- -D warnings` と `cargo clippy --target x86_64-unknown-linux-gnu --all-targets --all-features -- -D warnings`、`cargo fmt --all -- --check`、`prek run --all-files` が成功した。
- Linux 実機の統合テスト (Docker / Podman) はこの環境では実行していない。x86_64-unknown-linux-gnu ターゲットのコンパイルと clippy は成功しており、追加した Linux 統合テストは CI で実行される。
