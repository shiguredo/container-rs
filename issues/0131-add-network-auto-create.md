# 機能追加: ネットワークの自動作成・削除に対応する

- Created: 2026-12-19
- Completed: {YYYY-MM-DD}
- Branch: feature/add-network-auto-create
- Polished: {YYYY-MM-DD}

## 目的

testcontainers-rs 0.29 では `with_network("name")` が未作成の named network を自動作成し、使われなくなったら削除する。本クレートは 0.29.2 の API 追従 (issues/closed/0130) で `NetworkAttachment` と複数ネットワーク添付に対応したが、ネットワークの自動作成・削除は未対応のままである。0.29 の挙動に合わせ、利用者が事前にネットワークを作らずに `with_network` / `with_networks` / `add_network` を使えるようにする。

## 現状

- macOS は XPC `containerCreate` の `networks` 配列に指定するだけで、無いネットワークは `containerCreate` がエラーになる。XPC `networkCreate` / `networkDelete` は存在するが本クレートからは呼んでいない。
- Linux は `NetworkMode` / `NetworkingConfig` と `POST /networks/{id}/connect` を使うが、`DockerClient` にネットワークの list / create / delete は無い。
- 0.29 は named network が無ければ作成し、作成したネットワークを最後の参照コンテナの drop 時に削除する。`default` / `bridge` / `host` / `none` / `container:<id>` のモードは自動作成しない。

## 設計方針

- `ContainerRequest` の `networks` を解決するときに、Docker のネットワークモードではない named network について存在確認し、無ければ作成する。
- 作成したネットワークはコンテナと関連付けて保持し、最後のコンテナの削除 / drop 時に削除する。既存の外部ネットワークは削除しない。
- macOS: XPC `networkCreate` / `networkDelete` を使う。`NetworkConfiguration` の `name`, `mode: "nat"`, `plugin: "container-network-vmnet"` で作成できるか実機確認する。
- Linux: Docker Engine API の `GET /networks`, `POST /networks/create`, `DELETE /networks/{id}` を追加する。
- ネットワーク作成に失敗した場合のロールバックと、`TESTCONTAINERS_COMMAND=keep` の扱いを決める。

## 完了条件

- 未作成の named network を指定した `with_network` / `with_networks` / `add_network` が macOS / Linux の両方で起動できること。
- 作成したネットワークがコンテナ削除後に削除されること。既存ネットワークは削除されないこと。
- macOS / Linux の統合テストとドキュメント更新。
