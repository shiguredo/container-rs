//! `NetworkAttachment` と関連するネットワーク添付の型。
//!
//! testcontainers-rs 0.29 で追加された、コンテナごと・ネットワークごとの
//! エイリアス設定と複数ネットワーク添付を表現する。

use std::fmt;

/// 1 つのネットワークへの添付設定。
///
/// クローンするとエイリアスの一覧も複製される。同じネットワーク名を共有しても
/// エイリアスは共有されない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkAttachment {
    name: String,
    aliases: Vec<String>,
}

impl NetworkAttachment {
    /// ネットワーク名だけを指定して添付設定を作る。
    ///
    /// 実際のネットワークの作成はここでは行わない。
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
        }
    }

    /// ネットワーク名、または Docker のネットワークモードを返す。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// この添付に明示されたエイリアスを返す。
    ///
    /// Docker が暗黙に追加する名前 (コンテナ名など) は含まれない。
    pub fn aliases(&self) -> &[String] {
        &self.aliases
    }

    /// エイリアスを 1 つ追加する。重複は無視する。
    ///
    /// コンテナのホスト名は変更しない。
    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        let alias = alias.into();
        if !self.aliases.contains(&alias) {
            self.aliases.push(alias);
        }
        self
    }

    /// エイリアスを複数追加する。重複は無視する。
    pub fn with_aliases(mut self, aliases: impl IntoIterator<Item = impl Into<String>>) -> Self {
        for alias in aliases {
            self = self.with_alias(alias);
        }
        self
    }

    /// Docker の組み込みモード (`default` / `bridge` / `host` / `none` /
    /// `container:<id>`) かどうかを返す。
    pub(crate) fn is_mode(&self) -> bool {
        matches!(self.name.as_str(), "default" | "bridge" | "host" | "none")
            || self.name.starts_with("container:")
    }
}

impl From<String> for NetworkAttachment {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}

impl From<&str> for NetworkAttachment {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<&String> for NetworkAttachment {
    fn from(name: &String) -> Self {
        Self::new(name)
    }
}

impl From<&NetworkAttachment> for NetworkAttachment {
    fn from(attachment: &NetworkAttachment) -> Self {
        attachment.clone()
    }
}

impl<N, A, S> From<(N, A)> for NetworkAttachment
where
    N: Into<String>,
    A: IntoIterator<Item = S>,
    S: Into<String>,
{
    fn from((name, aliases): (N, A)) -> Self {
        Self::new(name).with_aliases(aliases)
    }
}

/// ネットワーク添付の設定が不正であることを表す。
#[derive(Debug)]
pub enum NetworkConfigurationError {
    /// ネットワーク名またはエイリアスが空。
    EmptyName,
    /// ネットワークモードを他のネットワークと併用した。
    MixedMode(String),
    /// ネットワークモードにエイリアスを指定した。
    UnsupportedAliases(String),
    /// `container:` モードにコンテナ名または ID が無い。
    MissingContainer,
}

impl fmt::Display for NetworkConfigurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetworkConfigurationError::EmptyName => {
                write!(f, "network names and aliases must not be empty")
            }
            NetworkConfigurationError::MixedMode(mode) => {
                write!(
                    f,
                    "network mode {mode} cannot be combined with other networks"
                )
            }
            NetworkConfigurationError::UnsupportedAliases(mode) => {
                write!(f, "network mode {mode} does not support aliases")
            }
            NetworkConfigurationError::MissingContainer => {
                write!(f, "container network mode requires a container name or ID")
            }
        }
    }
}

impl std::error::Error for NetworkConfigurationError {}

/// ネットワーク添付の一覧。同じネットワーク名の添付はエイリアスをマージする。
#[derive(Debug, Default, Clone)]
pub(crate) struct NetworkAttachments(Vec<NetworkAttachment>);

impl NetworkAttachments {
    /// 添付一覧のスライスを返す。
    pub(crate) fn as_slice(&self) -> &[NetworkAttachment] {
        &self.0
    }

    /// 先頭の添付のネットワーク名を返す。
    pub(crate) fn first_name(&self) -> Option<&str> {
        self.0.first().map(NetworkAttachment::name)
    }

    /// 添付を追加する。同名の添付があればエイリアスをマージする。
    pub(crate) fn add(&mut self, attachment: NetworkAttachment) {
        if let Some(existing) = self.0.iter_mut().find(|item| item.name == attachment.name) {
            for alias in attachment.aliases {
                if !existing.aliases.contains(&alias) {
                    existing.aliases.push(alias);
                }
            }
        } else {
            self.0.push(attachment);
        }
    }

    /// 添付一覧を置き換える。重複する名前はマージする。
    pub(crate) fn replace(
        &mut self,
        networks: impl IntoIterator<Item = impl Into<NetworkAttachment>>,
    ) {
        self.0.clear();
        for network in networks {
            self.add(network.into());
        }
    }

    /// 先頭の添付にエイリアスを追加する。添付が無ければ Apple container の
    /// 既定ネットワーク名 `default` の添付を作る。
    pub(crate) fn add_alias_to_first(&mut self, alias: impl Into<String>) {
        let alias = alias.into();
        if let Some(first) = self.0.first_mut() {
            if !first.aliases.contains(&alias) {
                first.aliases.push(alias);
            }
        } else {
            self.0
                .push(NetworkAttachment::new("default").with_alias(alias));
        }
    }

    /// すべてのプラットフォームに共通の検証。
    ///
    /// 空の名前・エイリアスと、ID の無い `container:` モードを拒否する。
    pub(crate) fn validate_common(&self) -> Result<(), NetworkConfigurationError> {
        for network in &self.0 {
            if network.name.is_empty() || network.aliases.iter().any(String::is_empty) {
                return Err(NetworkConfigurationError::EmptyName);
            }
            if network.name == "container:" {
                return Err(NetworkConfigurationError::MissingContainer);
            }
        }
        Ok(())
    }

    /// Docker (Linux) 向けの検証。
    ///
    /// `default` / `bridge` / `host` / `none` / `container:<id>` は単独でのみ使え、
    /// エイリアスを付けられない。named network は複数指定できる。
    #[cfg_attr(not(any(target_os = "linux", test)), expect(dead_code))]
    pub(crate) fn validate_docker(&self) -> Result<(), NetworkConfigurationError> {
        self.validate_common()?;
        for network in &self.0 {
            if network.is_mode() {
                if self.0.len() > 1 {
                    return Err(NetworkConfigurationError::MixedMode(network.name.clone()));
                }
                if !network.aliases.is_empty() {
                    return Err(NetworkConfigurationError::UnsupportedAliases(
                        network.name.clone(),
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 文字列・タプル・参照から `NetworkAttachment` を作れること。
    #[test]
    fn from_strings_and_tuples() {
        assert_eq!(
            NetworkAttachment::from("net"),
            NetworkAttachment::new("net"),
            "&str から作れること"
        );
        assert_eq!(
            NetworkAttachment::from(String::from("net")),
            NetworkAttachment::new("net"),
            "String から作れること"
        );
        let with_aliases = NetworkAttachment::from(("net", ["a.example.test", "b.example.test"]));
        assert_eq!(with_aliases.name(), "net");
        assert_eq!(
            with_aliases.aliases(),
            &["a.example.test".to_string(), "b.example.test".to_string()],
            "タプルからエイリアス付きで作れること"
        );
    }

    /// エイリアスの重複を無視し、順序を保つこと。
    #[test]
    fn aliases_are_deduplicated_in_order() {
        let attachment = NetworkAttachment::new("net")
            .with_alias("a")
            .with_aliases(["b", "a", "c", "b"]);
        assert_eq!(
            attachment.aliases(),
            &["a".to_string(), "b".to_string(), "c".to_string()],
            "重複を除いて追加順に並ぶこと"
        );
    }

    /// 同名の添付を追加するとエイリアスがマージされること。
    #[test]
    fn add_merges_aliases_for_same_network() {
        let mut networks = NetworkAttachments::default();
        networks.add(NetworkAttachment::from(("backend", ["database"])));
        networks.add(NetworkAttachment::from(("monitoring", ["metrics"])));
        networks.add(NetworkAttachment::from((
            "backend",
            ["database", "postgres"],
        )));
        assert_eq!(networks.as_slice().len(), 2, "同名は 1 件にまとまること");
        assert_eq!(networks.as_slice()[0].name(), "backend");
        assert_eq!(
            networks.as_slice()[0].aliases(),
            &["database".to_string(), "postgres".to_string()],
            "重複を除いてエイリアスがマージされること"
        );
    }

    /// Docker 向けの検証がモードの併用とエイリアスを拒否すること。
    #[test]
    fn docker_validation_rejects_mode_combinations_and_aliases() {
        let mut mixed = NetworkAttachments::default();
        mixed.replace(["bridge", "backend"]);
        assert!(matches!(
            mixed.validate_docker(),
            Err(NetworkConfigurationError::MixedMode(_))
        ));

        let mut alias_on_mode = NetworkAttachments::default();
        alias_on_mode.add(NetworkAttachment::from(("default", ["api"])));
        assert!(matches!(
            alias_on_mode.validate_docker(),
            Err(NetworkConfigurationError::UnsupportedAliases(_))
        ));

        let mut missing = NetworkAttachments::default();
        missing.replace(["container:"]);
        assert!(matches!(
            missing.validate_docker(),
            Err(NetworkConfigurationError::MissingContainer)
        ));

        let mut named = NetworkAttachments::default();
        named.add(NetworkAttachment::from(("backend", ["api"])));
        named.add(NetworkAttachment::from("monitoring"));
        named
            .validate_docker()
            .expect("named network の複数添付は有効であること");
    }
}
