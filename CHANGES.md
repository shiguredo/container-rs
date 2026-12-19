# 変更履歴

- UPDATE
  - 後方互換がある変更
- ADD
  - 後方互換がある追加
- CHANGE
  - 後方互換のない変更
- FIX
  - バグ修正

## develop

- [CHANGE] 最小 Rust バージョン (MSRV) を 1.95 に引き上げる
  - @voluntas
- [CHANGE] `Image` トレイトの `tag()` を `image_selection()` に置き換え、`ImageSelection` / `ImageReference` によるタグ・ダイジェスト・タグとダイジェストの組の選択に対応する
  - @voluntas
- [CHANGE] `ImageExt::with_network` の引数を `impl Into<NetworkAttachment>` に変更し、複数ネットワーク添付とネットワーク単位のエイリアスに対応する
  - @voluntas
- [CHANGE] `ContainerRequest::network()` の戻り値を `Option<&str>` に変更する
  - @voluntas
- [CHANGE] `CopyDataSource::Data` の型を `Cow<'static, [u8]>` に変更する
  - @voluntas
- [CHANGE] macOS ランタイム要件を Apple container 1.6.0 以上に引き上げる
  - @voluntas
- [ADD] `ImageExt::with_digest` / `with_tag_and_digest`、`ContainerRequest::image_reference` / `configure_image`、`GenericImage::new_with_selection` / `From<ImageReference>` を追加する
  - @voluntas
- [ADD] `ImageExt::with_networks` / `add_network` と `ContainerRequest::networks` を追加する
  - @voluntas
- [ADD] `ContainerState::ports` / `endpoint`、`ContainerAsync::get_endpoint` / `Container::get_endpoint`、`Ports::bindings`、`EndpointError` を追加し、ホストの address family に一致する公開アドレスを解決できるようにする
  - @voluntas
- [ADD] `Image::exec_after_start_async` フックを追加する
  - @voluntas
- [ADD] `TESTCONTAINERS_HOST_OVERRIDE` 環境変数で `get_host()` の戻り値を上書きできるようにする
  - @voluntas
- [ADD] すべてのコンテナに `org.testcontainers=true` ラベルを付与する
  - @voluntas
- [ADD] macOS で `with_kernel` によりコンテナ単位でカスタムカーネルを指定できるようにする
  - @voluntas
- [ADD] `with_network_alias` / `with_network_aliases` でコンテナのネットワークエイリアスを指定できるようにする
  - @voluntas
- [ADD] Linux で Docker に加えて Podman の Docker 互換 API に接続できるようにする
  - @voluntas

### misc

- [UPDATE] CI で Apple container 1.6.0 と latest の 2 バージョンを検証する
  - @voluntas
- [UPDATE] CI で Linux ランタイムとして Podman を使うテストを実行する
  - @voluntas
- [UPDATE] モジュール定義を `mod.rs` から `<module>.rs` 形式に統一する
  - @voluntas

## 2026.1.1

**リリース日**: 2026-10-07

- [FIX] macOS でイメージ config の `Entrypoint` が `[""]` のとき executable が空文字になりコンテナが起動できない問題と、`with_entrypoint("")` がイメージ entrypoint にフォールバックする問題を修正する (単一要素の空文字列を entrypoint クリアとして扱い、ユーザー cmd、無ければイメージ cmd の先頭を executable にする)
  - @voluntas

### misc

- [UPDATE] PBT を proptest から noprop に切り替える
  - @voluntas
- [UPDATE] ツールチェーンを `rust-toolchain.toml` で MSRV の 1.93 に固定する
  - `Cargo.toml` の `rust-version` を `1.93` 表記に統一する
  - CI で `rustup show` により MSRV のツールチェーンを導入する
  - @voluntas

## 2026.1.0

**リリース日**: 2026-08-18

**公開**
