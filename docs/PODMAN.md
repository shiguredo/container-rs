# Podman での利用

Linux で Docker の代わりに Podman を使う場合の設定と注意点をまとめる。

## 対応状況

- Podman の Docker 互換 API を使う。libpod 固有 API は使わない。
- Podman 4.9.3 (GitHub Actions の ubuntu-24.04 runner) で Linux の全テストが成功することを CI で確認している。
- CI の `test-linux-podman` ジョブで、runner にプリインストールされた Podman を使ってテストを実行する。

## Docker 互換 API の起動

Podman は既定では Docker 互換 API を提供しない。次のいずれかで起動する。

### rootful (システム全体)

```bash
sudo systemctl enable --now podman.socket
```

ソケットは `/run/podman/podman.sock` に作成される。rootful のソケットは root 所有で、`/run/podman` も root 専用 (0700) のため、一般ユーザーから接続するにはディレクトリとソケットの権限が必要になる。開発用途では rootless を推奨する。

### rootless (ユーザー単位)

```bash
podman system service --time=0 &
```

ソケットは `$XDG_RUNTIME_DIR/podman/podman.sock` に作成される。`$XDG_RUNTIME_DIR` が未設定の場合は、ログインセッションで設定しておく。

`podman system service` の `--time` はアイドル終了までの秒数で、`0` は無制限を意味する。

## 接続先の解決

ライブラリは次の優先順位で Unix ドメインソケットを探す。

1. `DOCKER_HOST`
2. `/var/run/docker.sock` (rootful Docker)
3. `$XDG_RUNTIME_DIR/docker.sock` (rootless Docker)
4. `$XDG_RUNTIME_DIR/podman/podman.sock` (rootless Podman)
5. `/run/podman/podman.sock` (rootful Podman)

存在確認のみを行い、接続は最初の API 呼び出しまで行わない。どの候補も存在しない場合は `/var/run/docker.sock` にフォールバックする。

Docker のソケットが存在する環境では Docker が優先される。Podman を明示するには `DOCKER_HOST` を設定する。

```bash
export DOCKER_HOST=unix:///run/podman/podman.sock
```

`DOCKER_HOST` は `unix:///path/to/socket` 形式、または絶対パスを受け付ける。`tcp://` など Unix ドメインソケット以外の形式は未対応で、`ClientError::Configuration` になる。

## ヘルスチェック

Podman 4 系のヘルスチェックは systemd のタイマーで実行される。`with_health_check` / `WaitFor::healthcheck` を使う場合は、systemd が動作する環境が必要になる。

## 既知の差分

ライブラリ側で次の Podman の差分を吸収している。

- follow ログ: Podman は最初のログ行までレスポンスヘッダを送らない。ライブラリは接続と送信の完了で起動成功とし、ヘッダ検証をバックグラウンドで行う。
- ファイルコピー: `copyUIDGID` の意味が Docker と異なるため、ライブラリは指定せず tar ヘッダの uid / gid を保持する。
- force 削除: Podman は StopTimeout を待つため、削除前に `stop?t=0` を送る。
- archive 404: Podman のメッセージからパス不存在を判定する。

## 制約

- Docker Engine API 互換の範囲で動作する。ネットワークの自動作成・自動削除など、Docker 側で未対応の機能は Podman でも未対応。
- Podman のバージョンは CI で検証した 4.9.3 を基準とする。それ以外のバージョンは Docker 互換 API の互換性に依存する。
