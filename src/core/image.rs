//! `Image` トレイトと `ImageExt` 拡張トレイト。
//! 元の 0.29 の `core::image` のサブセット。

pub(crate) mod exec;
pub(crate) mod image_ext;
mod reference;

pub use exec::ExecCommand;
pub use image_ext::ImageExt;
pub use reference::{ImageReference, ImageSelection, ParseImageReferenceError};

use std::borrow::Cow;
use std::future::Future;
use std::net::SocketAddr;

use crate::core::host::Host;
use crate::{
    ContainerAsync, Error,
    core::{
        WaitFor,
        copy::CopyToContainer,
        endpoint::EndpointError,
        error::Result,
        mounts::Mount,
        ports::{ContainerPort, Ports},
    },
};

/// Docker イメージを表すトレイト。
pub trait Image
where
    Self: Sized + Sync + Send,
{
    /// イメージ名。
    fn name(&self) -> &str;

    /// イメージの内容選択。
    ///
    /// タグ・ダイジェスト・タグとダイジェストの組のいずれかを返す。
    /// `latest` を暗黙に補うことはないため、実装側が明示的に選ぶこと。
    fn image_selection(&self) -> ImageSelection;

    /// コンテナが準備完了と見なされるための条件リスト。
    fn ready_conditions(&self) -> Vec<WaitFor>;

    /// 環境変数。
    fn env_vars(
        &self,
    ) -> impl IntoIterator<Item = (impl Into<Cow<'_, str>>, impl Into<Cow<'_, str>>)> {
        std::iter::empty::<(String, String)>()
    }

    /// マウント。
    fn mounts(&self) -> impl IntoIterator<Item = &Mount> {
        std::iter::empty()
    }

    /// コンテナへコピーするファイル。
    ///
    /// 投入タイミングは `ImageExt::with_copy_to` のタイミング契約に従う。
    /// Linux は初回 start の create 後・start 前、macOS は start_process 後である。
    fn copy_to_sources(&self) -> impl IntoIterator<Item = &CopyToContainer> {
        std::iter::empty()
    }

    /// entrypoint。
    fn entrypoint(&self) -> Option<&str> {
        None
    }

    /// CMD。
    fn cmd(&self) -> impl IntoIterator<Item = impl Into<Cow<'_, str>>> {
        std::iter::empty::<String>()
    }

    /// 公開ポート。
    fn expose_ports(&self) -> &[ContainerPort] {
        &[]
    }

    /// 起動後に実行するコマンド。
    fn exec_after_start(&self, _cs: ContainerState) -> Result<Vec<ExecCommand>> {
        Ok(Default::default())
    }

    /// 起動後に実行するコマンドの非同期版。
    ///
    /// ランナーはこのフックを呼ぶ。既定では同期版の [`Image::exec_after_start`] に
    /// 委譲するため、既存の実装はそのまま動く。`ContainerState::endpoint` の解決など
    /// 非同期処理が必要な場合はこちらを実装すること。両方は実装しないこと。
    fn exec_after_start_async(
        &self,
        cs: ContainerState,
    ) -> impl Future<Output = Result<Vec<ExecCommand>>> + Send {
        std::future::ready(self.exec_after_start(cs))
    }

    /// 起動後・準備完了待機前に実行するコマンド。
    fn exec_before_ready(&self, _cs: ContainerState) -> Result<Vec<ExecCommand>> {
        Ok(Default::default())
    }
}

/// コンテナの状態 snapshot。
#[derive(Debug)]
pub struct ContainerState {
    id: String,
    host: Host,
    ports: Ports,
}

impl ContainerState {
    pub(crate) fn new(id: String, host: Host, ports: Ports) -> Self {
        Self { id, host, ports }
    }

    /// 実行中コンテナから状態 snapshot を取得する。
    ///
    /// 本家 testcontainers-rs と同じシグネチャ。
    pub async fn from_container<I: Image>(container: &ContainerAsync<I>) -> Result<Self> {
        container.container_state().await
    }

    /// コンテナ ID を返す。
    pub fn id(&self) -> &str {
        &self.id
    }

    /// ホストを返す。
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// 起動時に取得した全ポートマッピングを返す。
    pub fn ports(&self) -> &Ports {
        &self.ports
    }

    /// コンテナのホストと公開ポートから具体的な接続先を解決する。
    ///
    /// IPv4 のアドレスとバインディングが揃う場合は IPv4 を優先し、
    /// 無ければ IPv6 を使う。接続の疎通確認は行わない。
    pub async fn endpoint(
        &self,
        internal_port: impl Into<ContainerPort>,
    ) -> std::result::Result<SocketAddr, EndpointError> {
        self.ports
            .endpoint_for(&self.host, internal_port.into())
            .await
    }

    /// コンテナポートに対応するホストの IPv4 ポートを返す。
    pub fn host_port_ipv4(&self, internal_port: ContainerPort) -> Result<u16> {
        self.ports
            .map_to_host_port_ipv4(internal_port)
            .ok_or_else(|| Error::PortNotExposed {
                id: self.id.clone(),
                port: internal_port,
            })
    }

    /// コンテナポートに対応するホストの IPv6 ポートを返す。
    pub fn host_port_ipv6(&self, internal_port: ContainerPort) -> Result<u16> {
        self.ports
            .map_to_host_port_ipv6(internal_port)
            .ok_or_else(|| Error::PortNotExposed {
                id: self.id.clone(),
                port: internal_port,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::host::Host;
    use crate::core::ports::Ports;

    /// `ContainerState::new` に渡した ID が `id()` で取得できること。
    #[test]
    fn container_state_id_returns_constructed_value() {
        let state = ContainerState::new(
            "test-container-id".to_string(),
            Host::parse("127.0.0.1"),
            Ports::default(),
        );
        assert_eq!(
            state.id(),
            "test-container-id",
            "構築時に渡したコンテナ ID が取得できること"
        );
    }

    /// 既定の `exec_after_start_async` が同期フックに委譲すること。
    struct LegacyHookImage;

    impl Image for LegacyHookImage {
        fn name(&self) -> &str {
            "legacy-hook"
        }

        fn image_selection(&self) -> ImageSelection {
            ImageSelection::from_tag("test")
        }

        fn ready_conditions(&self) -> Vec<WaitFor> {
            Vec::new()
        }

        fn exec_after_start(&self, _cs: ContainerState) -> Result<Vec<ExecCommand>> {
            Ok(vec![ExecCommand::new(["echo", "legacy"])])
        }
    }

    /// 同期フックを実装した既存の Image が、非同期フックの既定実装を通じて呼ばれること。
    #[tokio::test]
    async fn exec_after_start_async_default_delegates_to_sync_hook() {
        let state = ContainerState::new(
            "test-container-id".to_string(),
            Host::parse("127.0.0.1"),
            Ports::default(),
        );
        let commands = LegacyHookImage
            .exec_after_start_async(state)
            .await
            .expect("同期フックの結果が返ること");
        assert_eq!(
            commands.len(),
            1,
            "同期フックが返したコマンドが非同期フックの結果になること"
        );
    }
}
