# testcontainers 互換のための追加依存と既定設定を見直す

- Created: 2026-12-19
- Completed: {YYYY-MM-DD}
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
