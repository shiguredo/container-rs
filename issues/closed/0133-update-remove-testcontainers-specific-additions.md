# testcontainers 互換のための追加依存と既定設定を見直す

- Created: 2026-12-19
- Completed: 2026-12-19
- Branch: feature/update-testcontainers-0.29
- Polished: {YYYY-MM-DD}

## 目的

shiguredo_container の主目的は Apple container への対応であり、testcontainers-rs との互換性そのものではない。testcontainers-rs 0.29.2 の機能を参考に追加したもののうち、互換のためだけに入れた依存ライブラリと既定設定を見直し、shiguredo_container の目的に必要な機能だけを残す。

## 現状

- `ImageReference::from_str` の Docker 参照検証のために `container_image_dist_ref` を追加していた。
- 0.29 で本家が追加した既定ラベル `org.testcontainers=true` / `org.testcontainers.managed-by=testcontainers` をすべてのコンテナに付与していた。
- 0.29 で本家が追加した `TESTCONTAINERS_HOST_OVERRIDE` を `get_host()` に実装していた。

## 設計方針

- 依存ライブラリは勝手に追加しない。`container_image_dist_ref` を削除し、`ImageReference::from_str` と `ParseImageReferenceError` は提供しない。`ImageReference` は名前と内容選択を構造として保持・整形するだけとし、参照の構文検証は pull / create 時のランタイムに任せる。
- 既定ラベルは追加しない。ユーザーが `with_label` で指定したものだけを送る。
- `TESTCONTAINERS_HOST_OVERRIDE` は実装しない。`get_host()` は従来どおり `localhost` を返す。
- 次の機能は Apple container 対応に有用なため残す: Image selection (`ImageSelection` / `ImageReference` / `with_digest` / `with_tag_and_digest`)、`NetworkAttachment` による複数ネットワーク添付とネットワーク単位のエイリアス、endpoint 解決 (`Ports::bindings` / `ContainerState::ports` / `endpoint` / `get_endpoint` / `EndpointError`)、`exec_after_start_async`、`CopyDataSource` の `Cow` 化。

## 完了条件

- `container_image_dist_ref` が Cargo.toml と Cargo.lock から削除されていること。
- 既定ラベルと `TESTCONTAINERS_HOST_OVERRIDE` の実装・テスト・ドキュメントが残っていないこと。
- 全テスト、clippy、fmt が成功すること。

## 解決方法

- `container_image_dist_ref` を Cargo.toml / Cargo.lock から削除し、`ImageReference::from_str` と `ParseImageReferenceError` を削除した。`ImageReference` は `new` / `name` / `selection` / `Display` のみを持つ構造体にした。XPC と Docker のイメージ解決は文字列を再パースせず `ImageReference` の `name` と `selection` から照合候補を作るように変更した。
- `ContainerRequest` の既定ラベルを空に戻し、`org.testcontainers` ラベルを付与するテストを削除した。
- `src/core/env.rs` の `TESTCONTAINERS_HOST_OVERRIDE` パースとテスト、`get_host()` での上書き、`Client::detect()` での検証を削除し、`get_host()` は `localhost` 固定に戻した。
- docs/TESTCONTAINERS.md の該当行・注記を削除し、`ImageReference::from_str` と `ParseImageReferenceError` は「なし」として記載した。サマリ件数を再集計して 対応 328 / 部分対応 18 / なし 67 / shiguredo 拡張 28 / 未実装 (XPC 制約) 4 / 合計 445 に更新した。CHANGES.md と skills/shiguredo-container/SKILL.md からも該当エントリを削除した。
- 残した機能は Apple container のイメージ選択、複数ネットワーク添付とネットワーク単位エイリアス、endpoint 解決、非同期 exec フック、コピー元の静的ソース対応に有用なため維持した。
- 検証: `RUN_CONTAINER_TESTS=1 cargo test --all-features` (macOS 27.3 / Apple container 1.8.0) で 398 テスト成功 (lib 278、macOS 統合テスト 98、その他 22)。`cargo clippy --all-targets --all-features -- -D warnings`、`cargo clippy --target x86_64-unknown-linux-gnu --all-targets --all-features -- -D warnings`、`cargo fmt --all -- --check` が成功した。
