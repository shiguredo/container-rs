# Apple container の最小要件を 1.6.0 に引き上げ CI で検証する

- Created: 2026-12-19
- Completed: 2026-12-19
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

## 解決方法

- README.md / docs/TESTCONTAINERS.md / skills/shiguredo-container/SKILL.md / src/lib.rs と関連コメントの最小要件を Apple container 1.6.0 以上に変更した。ネットワークエイリアスが 1.6.0 以上である旨と 1.2.0〜1.5.0 で無視される旨の注記は不要になったため削除した。
- CI の test-apple-container を `apple_container_version: ["1.6.0", "latest"]` の matrix にした。`fail-fast: false` とし、同一ランナーの Homebrew 状態を切り替えるため `max-parallel: 1` を設定した。表示名は `test-apple-container (1.6.0)` / `test-apple-container (latest)` になる。
- 1.6.0 のインストールは、Homebrew core の bottle 定義を含む formula の revision `1142467dc4534d79bd328586ab518ff2292d94b6` をローカル tap `shiguredo/container-versions` に取得し、`brew trust --formula` のうえ `brew install` する。既存の `container` は `HOMEBREW_NO_AUTOREMOVE=1 brew uninstall --force --ignore-dependencies container` で削除してから入れ、`container --version` が 1.6.0 であることを確認する。
- latest は `brew info --json=v2 container` の stable バージョンと、インストール済みの `container --version` が一致する場合は再インストールを省略する。一致しない場合は既存の `container` を削除して `brew install container` する。
- 1.6.0 のジョブはテスト成否にかかわらず `always()` で latest に戻し、ローカル tap を削除してから `container system start` する。
- docs/TESTCONTAINERS.md に CI が 1.6.0 と latest の 2 バージョンで検証することを追記し、CHANGES.md の misc に CI の変更を追記した。
- 実測 (macOS 27.3): Apple container 1.6.0 (Homebrew bottle) で `RUN_CONTAINER_TESTS=1 cargo test --all-features` を実行し、404 テスト成功 (lib 283、macOS 統合テスト 99、その他 22)。1.6.0 と 1.8.0 のインストール切り替えスクリプトと latest への復元スクリプトはローカルで実行して動作を確認した。
- GitHub Actions 上での 2 バージョン検証は、コミットとプッシュ後に実行される。
