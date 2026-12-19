# 機能追加: Linux で Docker の代わりに Podman を利用できるようにする

- Created: 2026-11-30
- Completed: 2026-11-30
- Branch: feature/add-podman-support
- Polished: {YYYY-MM-DD}

## 目的

Linux バックエンドは Docker Engine API 互換の Unix ドメインソケットを使うが、現状は `/var/run/docker.sock` 固定で、`DOCKER_HOST` も Podman のソケットも見ていない。README は「Podman 等 API 互換ランタイムも可」としているが、Podman を Docker の代わりに使うには Podman のソケットを `/var/run/docker.sock` に置くなどの回避策が必要になる。

Podman を標準の選択肢として使えるようにし、CI でも Podman で全テストを実行して互換性を継続的に保証する。

## 現状

- `DockerClient::detect` は `DEFAULT_DOCKER_SOCKET` 固定で、`DOCKER_HOST` を読まない。
- Podman は Docker 互換 API を `/run/podman/podman.sock` (rootful) または `$XDG_RUNTIME_DIR/podman/podman.sock` (rootless) で提供する。
- Podman 4.9.3 (GitHub Actions の ubuntu-24.04 runner と同版) で Linux 統合テストを実行すると、次の API 差分で失敗する。
  - archive 取得の 404 分類: Podman は `cause` / `message` が `no such file or directory` を返す。
  - `copyUIDGID=true` の意味: Podman は tar ヘッダの uid / gid を保持せず、コンテナの実行ユーザーへ chown する。
  - follow ログのレスポンスヘッダ: Podman は最初のログ行が書かれるまでヘッダを送らない。
  - `DELETE ?force=true` の停止待ち: Podman は StopTimeout (既定 10 秒) を待ってから SIGKILL する。
- CI は Docker のみ (`test-linux-docker`) で、Podman の互換性は検証していない。

## 設計方針

### 接続先の解決

`DockerClient::detect` で次の順に接続先を解決する。

1. `DOCKER_HOST` (`unix:///path/to/socket` または絶対パス。それ以外のスキームは `ClientError::Configuration`)
2. `/var/run/docker.sock` (rootful Docker)
3. `$XDG_RUNTIME_DIR/docker.sock` (rootless Docker)
4. `$XDG_RUNTIME_DIR/podman/podman.sock` (rootless Podman)
5. `/run/podman/podman.sock` (rootful Podman)

存在確認のみを行い、接続は最初の API 呼び出しまで行わない。どの候補も存在しない場合は `/var/run/docker.sock` にフォールバックし、ランタイム不在時は最初の API 呼び出しで I/O エラーになる既存の挙動を維持する。

### Podman の API 差分の吸収

- archive 取得の 404 は、Podman の `cause` / `message` を見て `ContainerPathNotFound` と `ContainerNotFound` を分類する。
- `copy_to` は `copyUIDGID` を指定しない。Docker / Podman とも既定で tar ヘッダの uid / gid を保持する。
- follow ログは、接続とリクエスト送信の完了で起動成功とし、レスポンスヘッダの検証はバックグラウンドで行う。無出力コンテナで起動が 30 秒ブロックしないようにする。
- force 削除の前に `stop?t=0` を best-effort で送る。paused コンテナは stop が失敗するが、force 削除は続行する。

### CI

`test-linux-podman` ジョブを追加する。ubuntu-24.04 にプリインストールされた Podman を使い、`podman.socket` を rootful で起動し、`DOCKER_HOST` を Podman のソケットに向けて `cargo test --all-features` を実行する。テストが補助的に使う `docker` CLI も同じソケットへ接続させる。

### テスト

- 単体: `DOCKER_HOST` の解釈、接続先の優先順位、Podman の archive 404 文言。
- Linux 統合: Podman 4.9.3 で全テストが成功すること。
- CI: `test-linux-docker` と `test-linux-podman` の両ジョブが成功すること。

## 完了条件

- `DOCKER_HOST` と Podman ソケットの自動検出が単体テストで検証されていること。
- Podman 4.9.3 で Linux の統合テストが全件成功すること。
- CI の `test-linux-docker` と `test-linux-podman` の両ジョブが成功すること。
- README / docs / CHANGES が更新されていること。

## 解決方法

- `DockerClient::detect` で `DOCKER_HOST` を最優先し、未設定時は rootful Docker → rootless Docker → rootless Podman → rootful Podman の順にソケットを探索するようにした。`DOCKER_HOST` の解釈と探索順は単体テストで検証する。
- Podman の API 差分を吸収した。
  - archive 取得の 404 は、`cause` / `message` が `no such file or directory` の場合を `ContainerPathNotFound` とする。
  - `copy_to` から `copyUIDGID=true` を外し、tar ヘッダの uid / gid を保持する。
  - follow ログは接続と送信の完了で起動成功とし、ヘッダ検証をバックグラウンド化した。
  - force 削除の前に `stop?t=0` を送り、Podman の StopTimeout 待ちを回避した。
- `.github/workflows/ci.yml` に `test-linux-podman` ジョブを追加した。ubuntu-24.04 の Podman 4.9.3 を rootful で起動し、`/run/podman` とソケットの権限を runner ユーザー向けに緩めて `DOCKER_HOST` 経由で全テストを実行する。
- README / docs / CHANGES を更新した。
- CI の `test-linux-docker` と `test-linux-podman` が成功した。
