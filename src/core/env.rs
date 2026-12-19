//! 環境設定。本家 testcontainers-rs の `core::env` に相当するが、
//! macOS (XPC) バックエンドでは最小限の実装にとどめる。

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::core::error::ClientError;
use crate::core::host::Host;

/// コンテナ終了時のコマンド。本家と同じ。
#[derive(Debug, Clone, Copy, Default)]
pub enum Command {
    #[default]
    Remove,
    Keep,
}

/// `TESTCONTAINERS_COMMAND` 環境変数からコンテナ終了コマンドを返す。
pub fn command() -> Command {
    // `TESTCONTAINERS_COMMAND=keep` 環境変数で挙動を変える（本家と同じ）。
    match std::env::var("TESTCONTAINERS_COMMAND").as_deref() {
        Ok("keep") => Command::Keep,
        _ => Command::Remove,
    }
}

/// `TESTCONTAINERS_HOST_OVERRIDE` 環境変数から、`get_host()` が返すホストを読む。
///
/// 未設定・空白のみなら `None`。IPv6 アドレスは `[::1]` のように角括弧で囲むこと。
/// 値が不正な場合は `ClientError::Configuration` を返す (0.29 と同じ扱い)。
pub(crate) fn host_override() -> crate::core::error::Result<Option<Host>> {
    let Ok(value) = std::env::var("TESTCONTAINERS_HOST_OVERRIDE") else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    parse_host_override(value).map(Some).map_err(|detail| {
        ClientError::Configuration(format!("invalid TESTCONTAINERS_HOST_OVERRIDE: {detail}")).into()
    })
}

/// ホスト上書きの値をホスト名または IP アドレスとして解釈する。
fn parse_host_override(value: &str) -> std::result::Result<Host, String> {
    if let Some(inner) = value.strip_prefix('[') {
        let Some(inner) = inner.strip_suffix(']') else {
            return Err(format!("unterminated IPv6 address {value:?}"));
        };
        return inner
            .parse::<Ipv6Addr>()
            .map(|ip| Host::Addr(IpAddr::V6(ip)))
            .map_err(|_| format!("invalid IPv6 address {value:?}"));
    }
    if let Ok(ip) = value.parse::<Ipv4Addr>() {
        return Ok(Host::Addr(IpAddr::V4(ip)));
    }
    if value.parse::<Ipv6Addr>().is_ok() {
        return Err(format!(
            "IPv6 address {value:?} must be enclosed in square brackets"
        ));
    }
    // URL スキームやポート、パスを含む値はホスト名として扱わない。
    if value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '/' | ':' | '?' | '#' | '@' | '[' | ']'))
    {
        return Err(format!("invalid host {value:?}"));
    }
    Ok(Host::Domain(value.to_string()))
}

/// `KEY=VALUE` 形式の env リストを生成する。
///
/// `base` に `overrides` を上書きしてから `KEY=VALUE` のリストに整形する。
/// BTreeMap に畳むことで、同名キーは後から来た値 (上書き) が勝ち・キーソート済みの
/// 出力になる。macOS / Linux の全経路 (build 側 2 箇所・exec 側 2 箇所) で同一規則を
/// 適用するため、ランタイム実装依存の重複エントリ解決に頼らない。
pub(crate) fn fold_env(
    base: impl IntoIterator<Item = (String, String)>,
    overrides: impl IntoIterator<Item = (String, String)>,
) -> Vec<String> {
    let mut merged: BTreeMap<String, String> = base.into_iter().collect();
    for (k, v) in overrides {
        merged.insert(k, v);
    }
    merged
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ホスト上書きの値を IPv4・角括弧付き IPv6・ドメイン名として解釈すること。
    #[test]
    fn parse_host_override_accepts_ip_and_domain() {
        assert_eq!(
            parse_host_override("172.31.254.2").expect("IPv4 として読めること"),
            Host::Addr("172.31.254.2".parse().expect("テスト用 IPv4 であること")),
            "IPv4 アドレスを受理すること"
        );
        assert_eq!(
            parse_host_override("[::1]").expect("角括弧付き IPv6 として読めること"),
            Host::Addr("::1".parse().expect("テスト用 IPv6 であること")),
            "角括弧付き IPv6 アドレスを受理すること"
        );
        assert_eq!(
            parse_host_override("host.docker.internal").expect("ドメインとして読めること"),
            Host::Domain("host.docker.internal".to_string()),
            "ドメイン名を受理すること"
        );
    }

    /// 角括弧の無い IPv6、空白を含む値、ポート付きの値を拒否すること。
    #[test]
    fn parse_host_override_rejects_invalid_values() {
        for value in [
            "::1",
            "not a host",
            "host:8080",
            "http://host",
            "[::1",
            "host/path",
            "",
        ] {
            assert!(
                parse_host_override(value).is_err(),
                "{value:?} は不正なホスト上書きとして拒否されること"
            );
        }
    }
}
