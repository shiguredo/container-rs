# shiguredo_container

[![crates.io](https://img.shields.io/crates/v/shiguredo_container.svg)](https://crates.io/crates/shiguredo_container)
[![docs.rs](https://docs.rs/shiguredo_container/badge.svg)](https://docs.rs/shiguredo_container)
[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](https://opensource.org/licenses/Apache-2.0)
[![GitHub Actions](https://github.com/shiguredo/container-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/shiguredo/container-rs/actions/workflows/ci.yml)
[![Discord](https://img.shields.io/badge/Discord-%235865F2.svg?logo=discord&logoColor=white)](https://discord.gg/shiguredo)

## About Shiguredo's open source software

We will not respond to PRs or issues that have not been discussed on Discord. Also, Discord is only available in Japanese.

Please read <https://github.com/shiguredo/oss> before use.

## 時雨堂のオープンソースソフトウェアについて

利用前に <https://github.com/shiguredo/oss> をお読みください。

## 概要

Apple の [container](https://github.com/apple/container) を利用した、Rust 向けのテストコンテナライブラリです。

- **macOS**: Apple container を直接操作します。Docker Desktop は不要です。本ライブラリのメイン対象です
- **Linux**: Docker Engine API を利用します。Docker と Podman に対応しています

対応範囲の詳細は [testcontainers-rs / Apple Container / Docker Engine API の比較](docs/TESTCONTAINERS.md) を参照してください。

> [!WARNING]
> Linux では一部の機能が未対応です。SSH 転送、マスクするパスの指定、読み取り専用パスの指定、カーネルの指定、ネットワークの自動作成と削除は使えません。また、ログの取得とファイルの取得には 64 MiB の上限があります。対応範囲は [testcontainers-rs / Apple Container / Docker Engine API の比較](docs/TESTCONTAINERS.md) を参照してください。
>
> コンテナを起動する前にファイルをコピーできるのは Linux だけです。macOS ではコンテナの起動後にコピーします。起動時にファイルを読み込ませたい場合は、ホストのディレクトリをマウントしてください。
>
> macOS で公開ポートを使うと、大きな応答が途中で切れることがあります。詳しくは「注意点」を参照してください。

## モチベーション

[testcontainers-rs](https://github.com/testcontainers/testcontainers-rs) は、コンテナを使ったテストを書きやすくするライブラリです。ただし Docker を前提としており、Apple の container は利用できません。そこで、Apple container を利用したテストを書きやすくするために、このライブラリを開発しています。

testcontainers-rs を使っていた方が気軽に移行できるよう、公開 API は testcontainers-rs を参考にしています。完全な互換は目指しません。また、依存するクレートはできるだけ少なくしています。

## 要件

| OS | 必要なもの | 備考 |
|:--|:--|:--|
| macOS 26 (Apple Silicon) | `container` (`brew install container`) | Apple container 1.6.0 以上が必要。事前に `container system start` を実行する |
| Linux | Docker Engine または Podman | Podman は Docker 互換 API を起動しておくこと |

macOS では Apple container のサービスを起動しておいてください。Linux では Docker と Podman のソケットを自動で探します。Podman の詳しい使い方は [docs/PODMAN.md](docs/PODMAN.md) を参照してください。

## インストール

```toml
[dependencies]
shiguredo_container = { version = "2026.1", features = ["blocking", "http_wait_plain"] }
tokio = { version = "1.53", features = ["full"] }
```

## はじめかた

alpine コンテナを起動し、コンテナの中でコマンドを実行して、最後に削除するテストです。

```rust
use shiguredo_container::{AsyncRunner, ExecCommand, GenericImage, ImageExt};

#[tokio::test]
async fn test_with_alpine() {
    // alpine コンテナを起動する
    let container = GenericImage::new("alpine", "latest")
        .with_cmd(["sleep", "30"])
        .start()
        .await
        .expect("コンテナの起動に失敗しました");

    // コンテナの中でコマンドを実行する
    let mut result = container
        .exec(ExecCommand::new(["echo", "hello"]))
        .await
        .expect("コマンドの実行に失敗しました");
    assert_eq!(
        result
            .exit_code()
            .await
            .expect("終了コードの取得に失敗しました"),
        Some(0)
    );

    // コンテナを停止して削除する
    container
        .stop()
        .await
        .expect("コンテナの停止に失敗しました");
    container.rm().await.expect("コンテナの削除に失敗しました");
}
```

### HTTP の応答を待つ

`http_wait_plain` feature を有効にすると、HTTP サーバーが応答するまで待ってからテストを進められます。

```rust
use std::time::Duration;

use shiguredo_container::{
    AsyncRunner, GenericImage, ImageExt, WaitFor,
    core::{IntoContainerPort, wait::HttpWaitStrategy},
};

#[tokio::test]
async fn test_with_nginx() {
    // nginx コンテナを起動し、HTTP の応答が返るまで待つ
    let container = GenericImage::new("nginx", "latest")
        .with_exposed_port(80.tcp())
        .with_wait_for(WaitFor::http(
            HttpWaitStrategy::new("/")
                .with_port(80.tcp())
                .with_expected_status_code(200_u16),
        ))
        .with_startup_timeout(Duration::from_secs(120))
        .start()
        .await
        .expect("コンテナの起動に失敗しました");

    // 公開されているホスト側のポートを取得する
    let host_port = container
        .get_host_port_ipv4(80.tcp())
        .await
        .expect("ホスト側ポートの取得に失敗しました");
    println!("nginx に http://127.0.0.1:{host_port}/ で接続できます");

    // コンテナを停止して削除する
    container
        .stop()
        .await
        .expect("コンテナの停止に失敗しました");
    container.rm().await.expect("コンテナの削除に失敗しました");
}
```

macOS では、コンテナへの接続を Local Network Privacy で許可しておく必要があります。

### 同期 API

`blocking` feature を有効にすると、非同期処理を使わずに書けます。通常のテスト関数で使ってください。

```rust
use shiguredo_container::{GenericImage, ImageExt, SyncRunner};

#[test]
fn test_with_alpine_blocking() {
    // alpine コンテナを起動する
    let container = GenericImage::new("alpine", "latest")
        .with_cmd(["sleep", "30"])
        .start()
        .expect("コンテナの起動に失敗しました");

    // コンテナを停止して削除する
    container.stop().expect("コンテナの停止に失敗しました");
    container.rm().expect("コンテナの削除に失敗しました");
}
```

## 注意点

- **macOS の接続許可**: コンテナに接続するには、macOS の Local Network Privacy で許可が必要です。許可されない場合、公開ポートやコンテナの IP アドレスへの接続が失敗します
- **公開ポートの大きな応答**: macOS で公開ポートを使うと、大きな応答が途中で切れることがあります。大きなデータを受け取る場合は、コンテナの IP アドレスへ直接接続してください
- **コンテナの自動削除**: テストが終わると、コンテナは自動的に削除されます。すぐに削除したい場合や削除結果を確認したい場合は、コードの中で明示的に削除してください。調査のためにコンテナを残したい場合は、`SHIGUREDO_CONTAINER_COMMAND=keep` を設定してください
- **同期 API**: `blocking` feature の同期 API は、非同期のテストの中やコールバックの中から呼ばないでください。処理が止まったり、エラーになったりします

## ライセンス

Apache License 2.0

```text
Copyright 2026 Shiguredo Inc.

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
```
