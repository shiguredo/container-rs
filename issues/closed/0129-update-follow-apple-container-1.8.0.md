# Apple container 1.8.0 のリリースに追従する

- Created: 2026-12-19
- Completed: 2026-12-19
- Branch: feature/update-follow-apple-container-1.8.0
- Polished: {YYYY-MM-DD}

## 目的

Apple container 1.8.0 (2026-12-15 リリース) がリリースされた。前回追従した 1.7.1 からの差分が本クレートの macOS (XPC) 経路に影響しないことを確認・記録し、ドキュメントを実態に合わせる。

1.8.0 は containerization を 0.54.0 から 0.60.1 へ更新している。1.8.0 には `container ls --label` によるラベルフィルタ、コンテナ削除時のランタイムプラグイン cleanup フック、`container export` の改善なども入っているが、いずれも新しい XPC ルートや JSON フィールドを伴わない。

## 現状

- README.md の要件表は「Apple container 1.2.0 以上必須」で、macOS 26 (Apple Silicon) を要件としている。
- CI の test-apple-container ジョブは `brew upgrade container` により最新版を検証する。手元の環境は client / server とも 1.8.0 (build: release) である。
- 本クレートは Apple container の apiserver を XPC で直接呼び出しており、CLI には依存していない (唯一の CLI 依存は watchdog の `container rm --force` とテストの確認用 CLI)。
- 前回の追従は 1.7.1 (issues/closed/0126) までで、1.8.0 は未確認である。

## 設計方針

### 1.7.1..1.8.0 (33 commits / 84 ファイル)

本クレートが利用する XPC ルートと JSON スキーマの破壊的変更は確認できない。`Sources/Services/ContainerAPIService/Client/XPC+.swift` の `XPCRoute` 一覧は 1.7.1 と同一で、`ContainersHarness.swift` / `VolumesHarness.swift` / `ImagesServiceHarness.swift` / `ContentServiceHarness.swift` / `KernelHarness.swift` も同一である。`Sources/ContainerResource/Container/` は `Bundle.swift` 以外変更が無く、`ContainerConfiguration.swift` / `Filesystem.swift` / `ProcessConfiguration.swift` / `PublishPort.swift` / `ContainerStopOptions.swift` / `ContainerSnapshot.swift` / `ContainerCreateOptions.swift` も同一である。影響し得る変更は以下に限られる。

- Core: コンテナ削除時と起動時ロード時に、ランタイムプラグインの `cleanup` フック (`RuntimeCleanupHook`) を呼ぶようになった。`containerDelete` / `containerList` の引数・戻り値は不変で、削除の挙動はクライアントから見て透過である。
- Core: ランタイムが rootfs と rw の block ボリュームを 1 時間ごとに trim する周期タスクを開始するようになった。XPC `containerClean` は実行中でないコンテナや同時実行をエラーにするようになったが、本クレートは `containerClean` を呼ばない。
- Core: `Sources/ContainerResource/Container/Bundle.swift` がカーネルのコピー時に symlink を解決して実体をコピーし、存在確認と通常ファイルであることの検証を追加した。`with_kernel` の `validate_kernel_path` は `is_file()` で symlink を受理するため、1.8.0 では相対 symlink のカーネルパスも起動に使える (1.7.1 は symlink 自体をコピーして壊れ得た)。コード修正は不要。
- Volumes: 新規ボリュームの既定ジャーナリングが ordered になり、`journal=none` とサイズ範囲の検証が追加された。本クレートの `volumeCreate` は `volumeName` と `volumeDriver: "local"` だけを送るため新しい既定が適用されるが、XPC スキーマと読み書きの挙動は不変である。
- Volumes: `MemorySize` が負の値と Int64 範囲外のサイズを trap させずエラーにするようになった。本クレートはメモリサイズを数値で送るため無関係である。
- CLI: published port の範囲検証で host / container port の下限が 1 になった (`> 1` から `>= 1`)。CLI パーサーのみの変更で、本クレートは `PublishPort` を自前で組み立てるため無関係である。
- Networks: ネットワーク作成失敗時の後始末と helper の readiness 待ち (20 秒) が追加され、`EntityStore` は `.` / `..` の ID を拒否するようになった。本クレートは macOS でネットワークを作成せず既存ネットワークへ attach するだけで、ボリューム名 / コンテナ ID は既に同じ制約で検証しているため影響しない。
- Images: `ClientImage.swift` / `Utility.swift` / `ImageLoad.swift` / `OCIImageArchive.swift` が image load で infra image (vminit / builder) を上書きできないようにした。本クレートは `imagePull` のみを使い `imageLoad` を使わない。
- その他: `container ls --label`、`container export` / `container commit`、builder の debug 設定 (`BuildConfig.debug`)、k8s / cluster、build、docs、CI、依存更新。本クレートの XPC 経路と無関係である。

### containerization 0.54.0..0.60.1 (34 commits / 140 ファイル)

本クレートが使う XPC ルートの引数・戻り値スキーマへの影響はない。主な変更は次のとおりである。

- EXT4 のセキュリティ修正 (extent / directory 長の境界検証、hard link 数、xattr 名の byte 扱い、深いディレクトリでの再帰の解消)。
- `ContainerManager.swift` / `LinuxPod.swift` / `SnapshotManager.swift`: Linux サポート、root-of-VM process、volume attach、snapshot の追加 API。macOS の本クレートの XPC 経路では使わない。
- `LinuxContainer.swift`: writable layer 利用時に rootfs を読み取り専用で attach する変更と `filesystemOperation` のロック変更。本クレートは writable layer を送らない。
- `ImageStore+Import.swift` / `ImageStore+OCILayout.swift`: import の実装変更 (ingest directory 優先、名前指定での load)。`imagePull` の結果と XPC スキーマは不変である。
- `RegistryClient`: catalog の修正と pagination / tags API の追加。サーバー内部の処理で透過である。
- `UnixSocketRelay`: host socket permission の修正。本クレートは Unix socket relay を使わない。
- `vminitd` / guest agent: 接続待ち時間の増加 (retry 200 → 500)、root-of-VM process の追加、strict memory safety など。XPC には露出しない。
- その他: Netlink の unique port identifier 修正、hostname 長の byte 扱い、ファイル書き込みの既定 mode / truncation 修正、zstd の end-of-stream 修正、Swift 6.4.3 への更新、`Vminitd.close()` の race 修正。

### 破壊的変更の有無

- XPC のルート定義 (`Sources/Services/ContainerAPIService/Client/XPC+.swift`) は 1.7.1 と 1.8.0 で同一である。
- `ContainerConfiguration.swift`、`Filesystem.swift`、`ProcessConfiguration.swift`、`PublishPort.swift`、`ContainerStopOptions.swift`、`ContainerSnapshot.swift`、`ContainerCreateOptions.swift`、および各ハーネスも 1.7.1 と 1.8.0 で同一である。
- 本クレートが利用する XPC のルートや JSON フィールドの追加は確認できない。containerization 側の追加 API も XPC には露出しない。
- したがって、1.8.0 に起因するコード修正は不要と判断する。最小要件の 1.2.0 は `maskedPaths` / `readonlyPaths` と `ManagedContainer.nameValid` による ID 検証がいずれも 1.8.0 に存在するため維持する。ネットワークエイリアスが 1.6.0 以上である旨の注記も 1.8.0 で正しい。

### 1.8.0 の新機能と追従要否

1.8.0 の新機能を本クレートの公開 API の観点で確認した。追従すべき新機能は無い。

- `container ls --label`: `ContainerListFilters.labels` は 1.7.1 から XPC の `containerList` にあり、`ContainersService.list(filters:)` も 1.7.1 でラベルフィルタを適用済みである。1.8.0 は CLI の `--label` フラグを追加しただけ。本クレートにコンテナ一覧 API は無いため追従不要。
- コンテナ削除時のランタイム cleanup フック: ランタイムプラグイン向けの仕組みで、XPC の引数・戻り値は不変。本クレートにプラグイン API は無い。
- ボリュームの journal 既定変更と `journal=none`: `volumeCreate` の `volumeDriverOpts` は 1.7.1 から存在し、本クレートは送っていない。1.8.0 の変更は既存の `volumeCreate` に新しい既定が適用されるだけで、新しい設定口ではない。ボリュームオプションを公開する API は本クレートに無く、testcontainers-rs にも対応する API は無い。
- `BuildConfig.debug` / builder の `--debug`: 本クレートにビルド API は無い。
- `container export` の改善、`container image load` の infra image 保護: 本クレートに export / load API は無い。
- カーネル symlink の解決、ポート 1 の範囲検証、メモリサイズの検証、周期的 clean、ネットワーク作成の後始末: いずれも修正またはサーバー内部の透過的な変更で、新しい API は無い。
- containerization 0.60.1 の追加 API (root-of-VM process、`SnapshotManager`、`LinuxPod.attachVolume`、image tags 一覧、Linux 向け `ContainerManager` など): XPC には露出しない。

## 完了条件

- 1.7.1..1.8.0 と containerization 0.54.0..0.60.1 の差分を調査し、1.8.0 起因のコード修正が不要かどうかが確認できること。
- 調査結果がドキュメントの実態と整合し、追記が必要な修正が特定されていること (未検出の場合はその旨)。
- 公開ポートの大容量転送の既知の制約が 1.8.0 でも成立することが確認されていること。
- Apple container 1.8.0 で全テストが成功すること。

## 解決方法

1.7.1..1.8.0 (33 commits / 84 ファイル) と containerization 0.54.0..0.60.1 (34 commits / 140 ファイル) の差分を精査した。

- 本クレートが利用する XPC ルート (containerWait / containerStop / containerCopyIn / containerCopyOut / containerDelete / containerLogs / containerCreateProcess / containerStartProcess / containerCreate / containerBootstrap / containerList / volumeCreate / volumeInspect / imagePull / imageList / getDefaultKernel / contentGet) の引数・戻り値スキーマに変更は無い。
- CLI の破壊的変更は確認できず、1.8.0 の新機能にも本クレートから追従すべきものは無い (上記「1.8.0 の新機能と追従要否」参照)。新規 issue は起票しない。
- 互換性のためのコード修正は不要。README.md / docs/TESTCONTAINERS.md / skills/shiguredo-container/SKILL.md の最小要件 (Apple container 1.2.0 以上) と注記 (ネットワークエイリアスは 1.6.0 以上) は 1.8.0 でも正しいため変更しない。

実測は macOS 27.3 / Apple container 1.8.0 (build: release) で行った。

- `RUN_CONTAINER_TESTS=1 cargo test --all-features`: 373 テスト成功、0 失敗 (lib 256、macOS 統合テスト 96、その他 21。doctest 2 を含む。ホストネットワーク系は別途実測)。
- `RUN_CONTAINER_TESTS=1 RUN_HOST_NETWORK_TESTS=1 cargo test --all-features --test nginx_http11 -- --nocapture --test-threads=1`: 2 テスト成功。published port の大容量レスポンス切断は 10 MiB 中 7,984,364 バイトで EOF となり、1.8.0 でも再現した。README.md / docs/TESTCONTAINERS.md の警告は維持する。
- `RUN_CONTAINER_TESTS=1 RUN_HOST_NETWORK_TESTS=1 cargo test --all-features --test container_macos xpc_nginx_ -- --nocapture --test-threads=1`: 5 テスト成功。
- 相対 symlink のカーネルパスを `with_kernel` に渡して alpine が起動することを確認した (1.8.0 の `Bundle.swift` の変更が効いている)。
- `cargo clippy --all-targets --all-features -- -D warnings` と `cargo fmt --all -- --check` は成功した。
