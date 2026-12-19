# SHIGUREDO_CONTAINER_COMMAND=keep でコンテナの自動削除を抑止できるようにする

- Created: 2026-12-19
- Completed: 2026-12-19
- Branch: feature/add-shiguredo-container-keep
- Polished: {YYYY-MM-DD}

## 目的

テストが失敗したときなどに、調査のためにコンテナを残せるようにする。testcontainers 由来の環境変数を削除したため、shiguredo_container 独自の環境変数で同等の機能を提供する。

## 現状

- 自動削除を抑止する手段がなく、テスト終了時にはコンテナが必ず削除される。
- 以前は testcontainers 由来の環境変数で抑止できたが、削除した。

## 設計方針

- `SHIGUREDO_CONTAINER_COMMAND=keep` のとき、Drop 時の自動削除、起動失敗時のロールバック、watchdog への登録を抑止する。
- 未設定または `keep` 以外の値では通常どおり自動削除する。
- 明示的な `rm()` / `rm_blocking()` は環境変数の値にかかわらず削除する。
- 値は testcontainers の `keep` / `remove` の考え方を参考にし、環境変数名は shiguredo_container 独自にする。

## 完了条件

- `SHIGUREDO_CONTAINER_COMMAND=keep` で Drop 時と起動失敗時の自動削除、watchdog 登録が抑止されること。
- 同じ環境変数でも明示的な削除は実行されること。
- 環境変数未設定時は従来どおり自動削除されること。
- ドキュメントと変更履歴を更新すること。

## 解決方法

- `SHIGUREDO_CONTAINER_COMMAND=keep` を `core::env::keep()` で読み、`ContainerAsync` と `Container` の Drop、起動失敗時のロールバック、watchdog 登録を抑止するようにした。未設定や `keep` 以外の値では従来どおり自動削除する。
- 明示的な `rm()` と `rm_blocking()` は環境変数の値にかかわらず削除する。
- keep 用の統合テスト 4 件を戻し、`keep` でも明示的な削除でコンテナが消えることを確認するテスト 2 件を追加した。
- README、`docs/TESTCONTAINERS.md`、`skills/shiguredo-container/SKILL.md`、crate の doc コメント、`CHANGES.md` を更新した。
- `RUN_CONTAINER_TESTS=1 cargo test --all-features` で 400 テスト成功。clippy (macOS / x86_64-unknown-linux-gnu)、`cargo fmt --check`、`prek run --all-files` も成功した。
