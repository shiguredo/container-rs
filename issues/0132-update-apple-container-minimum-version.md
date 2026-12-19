# Apple container の最小要件を 1.6.0 に引き上げ CI で検証する

- Created: 2026-12-19
- Completed: {YYYY-MM-DD}
- Branch: feature/update-testcontainers-0.29
- Polished: {YYYY-MM-DD}

## 目的

testcontainers-rs 0.29.2 追従で `NetworkAttachment` のエイリアスが公開 API になった。Apple container のネットワークエイリアスは 1.6.0 で追加され、1.2.0〜1.5.0 では未知キーとして無視される。最小要件を 1.6.0 以上に引き上げ、CI で最小要件の 1.6.0 と latest の両方を検証する。

## 現状

- README.md / docs/TESTCONTAINERS.md / skills/shiguredo-container/SKILL.md は Apple container 1.2.0 以上を前提としていた。
- CI の test-apple-container は `brew upgrade container` で最新版だけを検証していた。
- 1.2.0〜1.5.0 では `with_network_alias` / `NetworkAttachment` のエイリアスが無視される。

## 設計方針

- 最小要件を Apple container 1.6.0 以上とする。1.6.0 は `maskedPaths` / `readonlyPaths` と ID 検証を含み、ネットワークエイリアスに対応する最初のリリースである。
- CI の test-apple-container を matrix にし、1.6.0 と latest の両方でテストする。
- 1.6.0 は Homebrew core に現在存在しないため、bottle 定義を含む当時の formula をローカル tap に取得してインストールする。Homebrew は同じ名前の formula を別 tap から同時にインストールできないため、既存の container をアンインストールしてから入れる。
- 1.6.0 のジョブ後は latest に戻す。
- ドキュメントの 1.2.0 前提の記載と「1.2.0〜1.5.0 ではエイリアスが無視される」の注記を整理する。

## 完了条件

- README.md / docs/TESTCONTAINERS.md / skills/shiguredo-container/SKILL.md の最小要件が 1.6.0 以上になっていること。
- CI の test-apple-container が 1.6.0 と latest の 2 バージョンで実行されること。
- Apple container 1.6.0 で macOS の全テストが成功すること。
