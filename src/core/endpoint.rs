//! 公開ポートからテストプロセス向けの具体的な接続先を解決する。
//!
//! testcontainers-rs 0.29 で追加された `EndpointError` と、ホストの
//! address family に一致するバインディングを選ぶ解決ロジックを持つ。

use std::{
    fmt, io,
    net::{IpAddr, SocketAddr},
};

use crate::{
    Error,
    core::{
        host::Host,
        ports::{ContainerPort, Ports},
    },
};

/// 公開ポートから具体的な接続先を解決できなかったことを表す。
#[derive(Debug)]
pub enum EndpointError {
    /// ホストやポートマッピングの取得に失敗した。
    Inspect(Error),
    /// コンテナポートに公開 IP バインディングが無い。
    PortNotPublished {
        /// 公開されていないコンテナポート。
        port: ContainerPort,
    },
    /// 設定されたホストを解決できなかった。
    ResolveHost {
        /// 解決対象のホスト。
        host: Host,
        /// 名前解決の失敗。
        source: io::Error,
    },
    /// 解決したホストのアドレスに、公開バインディングの address family が一致しない。
    NoMatchingBinding {
        /// 解決対象のホスト。
        host: Host,
        /// 公開バインディングが無いコンテナポート。
        port: ContainerPort,
    },
}

impl fmt::Display for EndpointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EndpointError::Inspect(error) => write!(f, "{error}"),
            EndpointError::PortNotPublished { port } => {
                write!(f, "container port {port} has no published IP bindings")
            }
            EndpointError::ResolveHost { host, source } => {
                write!(f, "failed to resolve container host '{host}': {source}")
            }
            EndpointError::NoMatchingBinding { host, port } => write!(
                f,
                "host '{host}' has no address matching the published bindings for {port}"
            ),
        }
    }
}

impl std::error::Error for EndpointError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            EndpointError::Inspect(error) => Some(error),
            EndpointError::ResolveHost { source, .. } => Some(source),
            EndpointError::PortNotPublished { .. } | EndpointError::NoMatchingBinding { .. } => {
                None
            }
        }
    }
}

impl From<Error> for EndpointError {
    fn from(error: Error) -> Self {
        Self::Inspect(error)
    }
}

/// ホストを IP アドレスの一覧に解決する。
///
/// IP アドレスリテラルならそのまま返し、ドメイン名なら名前解決する。
/// 名前解決の結果はファミリごとの順序を保つ。
async fn resolve_host(host: &Host) -> io::Result<Vec<IpAddr>> {
    match host {
        Host::Addr(ip) => Ok(vec![*ip]),
        Host::Domain(name) => {
            let addresses = tokio::net::lookup_host((name.as_str(), 0)).await?;
            Ok(addresses.map(|address| address.ip()).collect())
        }
    }
}

impl Ports {
    /// ホストとコンテナポートから、テストプロセスが接続するアドレスを解決する。
    ///
    /// まずホストを解決してから、address family が一致するバインディングを選ぶ。
    pub(crate) async fn endpoint_for(
        &self,
        host: &Host,
        port: ContainerPort,
    ) -> Result<SocketAddr, EndpointError> {
        if self.bindings(port).is_empty() {
            return Err(EndpointError::PortNotPublished { port });
        }
        let addresses = resolve_host(host)
            .await
            .map_err(|source| EndpointError::ResolveHost {
                host: host.clone(),
                source,
            })?;
        self.endpoint_for_addresses(host, port, &addresses)
    }

    /// 解決済みのホストアドレスから、address family が一致するバインディングを選ぶ。
    pub(crate) fn endpoint_for_addresses(
        &self,
        host: &Host,
        port: ContainerPort,
        addresses: &[IpAddr],
    ) -> Result<SocketAddr, EndpointError> {
        let bindings = self.bindings(port);
        if bindings.is_empty() {
            return Err(EndpointError::PortNotPublished { port });
        }
        // runtimes の中には IPv4 の公開だけを転送するものがあるため IPv4 を優先する。
        // リテラルで IPv6 ホストが指定された場合は候補が IPv6 だけなので書き換わらない。
        for ipv4 in [true, false] {
            let mut candidates = addresses
                .iter()
                .copied()
                .filter(|address| address.is_ipv4() == ipv4);
            // 完全一致する候補をすべて調べてから、別インターフェースのバインディングへ
            // フォールバックする。
            for address in candidates.clone() {
                if let Some(binding) = bindings.iter().find(|binding| binding.ip() == address) {
                    return Ok(SocketAddr::new(address, binding.port()));
                }
            }
            if let Some(address) = candidates.next() {
                let same_family = |binding: &&SocketAddr| binding.is_ipv4() == ipv4;
                let binding = bindings
                    .iter()
                    .filter(same_family)
                    .find(|binding| binding.ip().is_unspecified())
                    // NAT などで Docker のインターフェースと到達先ホストが異なる場合がある。
                    .or_else(|| bindings.iter().find(same_family));
                if let Some(binding) = binding {
                    return Ok(SocketAddr::new(address, binding.port()));
                }
            }
        }
        Err(EndpointError::NoMatchingBinding {
            host: host.clone(),
            port,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    /// バインディング文字列の配列からテスト用の `Ports` を作る。
    fn mappings(bindings: &[&str]) -> Ports {
        let mut ports = Ports::default();
        for binding in bindings {
            let address: SocketAddr = binding.parse().expect("バインディングをパースできること");
            ports.add_binding(ContainerPort::Tcp(8080), address);
        }
        ports
    }

    /// ホストアドレスを指定して解決する。
    fn select(bindings: &[&str], addresses: &[&str]) -> Result<SocketAddr, EndpointError> {
        let host = Host::Domain("docker.example".to_string());
        mappings(bindings).endpoint_for_addresses(
            &host,
            ContainerPort::Tcp(8080),
            &addresses
                .iter()
                .map(|address| {
                    address
                        .parse::<IpAddr>()
                        .expect("IP アドレスとして読めること")
                })
                .collect::<Vec<_>>(),
        )
    }

    /// IPv4 のバインディングしかないとき IPv6 優先の名前解決結果でも IPv4 を選ぶこと。
    #[test]
    fn ipv4_only_mapping_ignores_ipv6_dns_preference() {
        assert_eq!(
            select(&["0.0.0.0:32000"], &["::1", "127.0.0.1"]).expect("解決できること"),
            "127.0.0.1:32000"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
    }

    /// デュアルスタックでは選んだファミリのポートを使うこと。
    #[test]
    fn dual_stack_uses_port_for_selected_family() {
        assert_eq!(
            select(&["[::]:32001", "0.0.0.0:32000"], &["::1", "127.0.0.1"])
                .expect("IPv4 で解決できること"),
            "127.0.0.1:32000"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
        assert_eq!(
            select(&["0.0.0.0:32000", "[::]:32001"], &["::1"]).expect("IPv6 で解決できること"),
            "[::1]:32001"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
    }

    /// IPv6 の公開だけでも、デュアルスタックのホストなら IPv6 で解決できること。
    #[test]
    fn ipv6_only_mapping_works_with_dual_stack_host() {
        assert_eq!(
            select(&["[::]:32001"], &["127.0.0.1", "::1"]).expect("IPv6 で解決できること"),
            "[::1]:32001"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
    }

    /// リモートホストをループバックに置き換えないこと。
    #[test]
    fn remote_host_is_not_replaced_with_loopback() {
        assert_eq!(
            select(&["0.0.0.0:32000"], &["192.0.2.10"]).expect("リモートホストで解決できること"),
            "192.0.2.10:32000"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
    }

    /// 完全一致するバインディングを未指定アドレスより優先すること。
    #[test]
    fn matching_interface_takes_priority_over_wildcard() {
        assert_eq!(
            select(&["0.0.0.0:32000", "192.0.2.10:32001"], &["192.0.2.10"])
                .expect("完全一致で解決できること"),
            "192.0.2.10:32001"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
    }

    /// DNS の後ろの候補でも完全一致すれば、先頭の候補向けの空バインディングより優先すること。
    #[test]
    fn later_exact_dns_candidate_wins_over_an_unrelated_binding() {
        assert_eq!(
            select(&["192.0.2.11:32001"], &["192.0.2.10", "192.0.2.11"])
                .expect("2 番目の候補で解決できること"),
            "192.0.2.11:32001"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
        assert_eq!(
            select(
                &["0.0.0.0:32000", "192.0.2.11:32001"],
                &["192.0.2.10", "192.0.2.11"]
            )
            .expect("2 番目の候補で解決できること"),
            "192.0.2.11:32001"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
    }

    /// 複数のバインディングを保持し、従来の IPv4 / IPv6 選択も変わらないこと。
    #[test]
    fn multiple_bindings_are_preserved_and_legacy_selection_is_unchanged() {
        let ports = mappings(&["127.0.0.1:32000", "192.0.2.10:32001", "[::]:32002"]);
        assert_eq!(
            ports.bindings(8080).len(),
            3,
            "3 件のバインディングを保持すること"
        );
        assert_eq!(
            ports.map_to_host_port_ipv4(8080),
            None,
            "bindings だけでは従来のマッピングは更新されないこと"
        );
        assert!(
            ports.bindings(9999).is_empty(),
            "未知のポートは空であること"
        );
    }

    /// ポートが無い場合とファミリが合わない場合を区別すること。
    #[test]
    fn missing_port_and_incompatible_family_are_distinct() {
        assert!(matches!(
            select(&[], &["127.0.0.1"]),
            Err(EndpointError::PortNotPublished { .. })
        ));
        assert!(matches!(
            select(&["0.0.0.0:32000"], &["::1"]),
            Err(EndpointError::NoMatchingBinding { .. })
        ));
    }

    /// IPv6 リテラルのホストは IPv4 のバインディングへフォールバックしないこと。
    #[tokio::test]
    async fn literal_ipv6_override_never_falls_back_to_ipv4() {
        let host = Host::Addr(IpAddr::V6(
            "2001:db8::10"
                .parse::<Ipv6Addr>()
                .expect("IPv6 アドレスとして読めること"),
        ));
        let ports = mappings(&["0.0.0.0:32000"]);
        assert!(matches!(
            ports.endpoint_for(&host, ContainerPort::Tcp(8080)).await,
            Err(EndpointError::NoMatchingBinding { .. })
        ));
        let ports = mappings(&["0.0.0.0:32000", "[::]:32001"]);
        assert_eq!(
            ports
                .endpoint_for(&host, ContainerPort::Tcp(8080))
                .await
                .expect("IPv6 で解決できること"),
            "[2001:db8::10]:32001"
                .parse::<SocketAddr>()
                .expect("アドレスとして読めること")
        );
    }

    /// localhost を解決しても、解決結果のホスト名が endpoint に混ざらないこと。
    #[tokio::test]
    async fn resolves_localhost_without_leaking_hostname_into_endpoint() {
        let address = mappings(&["0.0.0.0:32000"])
            .endpoint_for(
                &Host::Domain("localhost".to_string()),
                ContainerPort::Tcp(8080),
            )
            .await
            .expect("localhost を解決できること");
        assert_eq!(address.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(address.port(), 32000);
    }
}
