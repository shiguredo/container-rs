//! `ImageSelection` と `ImageReference`。
//!
//! testcontainers-rs 0.29 で追加されたイメージ参照の型。
//! タグだけ・ダイジェストだけ・タグとダイジェストの組を表現し、
//! 完全な Docker 参照文字列への整形を提供する。

use std::fmt;

/// イメージの内容を選ぶ指定。
///
/// タグのみ・ダイジェストのみ・タグとダイジェストの組のいずれかを表す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSelection {
    /// 可変のタグ (`name:tag` 形式)。
    Tag(String),
    /// アルゴリズムを含むダイジェスト (`name@digest` 形式)。
    Digest(String),
    /// 説明用のタグと内容を決めるダイジェストの組 (`name:tag@digest` 形式)。
    TagAndDigest {
        /// タグ。
        tag: String,
        /// ダイジェスト (アルゴリズム付き)。
        digest: String,
    },
}

impl ImageSelection {
    /// タグ文字列を解釈する。
    ///
    /// 0.28 以前の `tag()` が受け取っていた文字列との互換のため、
    /// `tag@digest` の形なら [`ImageSelection::TagAndDigest`] にする。
    /// 参照としての妥当性は Docker が pull / create 時に検証する。
    pub fn from_tag(tag: impl Into<String>) -> Self {
        let tag = tag.into();
        match tag.split_once('@') {
            Some((tag, digest)) => Self::TagAndDigest {
                tag: tag.to_owned(),
                digest: digest.to_owned(),
            },
            None => Self::Tag(tag),
        }
    }
}

/// イメージ名と、その内容選択。
///
/// 名前にはレジストリ・ポート・名前空間を含み得るが、タグとダイジェストは含まない。
/// 構成要素を保持するだけで、[`ImageReference::new`] と [`fmt::Display`] は
/// Docker 参照の構文を検証しない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageReference {
    name: String,
    selection: ImageSelection,
}

impl ImageReference {
    /// 名前と内容選択を検証せずに組み合わせる。
    pub fn new(name: impl Into<String>, selection: ImageSelection) -> Self {
        Self {
            name: name.into(),
            selection,
        }
    }

    /// 名前と内容選択を分解する。
    pub(crate) fn into_parts(self) -> (String, ImageSelection) {
        (self.name, self.selection)
    }

    /// イメージ名を返す。レジストリ・ポート・名前空間を含む。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 内容選択を返す。
    pub fn selection(&self) -> &ImageSelection {
        &self.selection
    }

    /// ダイジェストだけで表した参照 (`name@digest`) を返す。
    ///
    /// タグのみの選択では `None` を返す。タグ付きダイジェストの参照
    /// (`name:tag@digest`) をコンテナ作成に渡すと、Apple container は
    /// その名前のイメージを見つけられないため、内容を選ぶダイジェスト参照を使う。
    pub(crate) fn digest_reference(&self) -> Option<String> {
        match &self.selection {
            ImageSelection::Digest(digest) | ImageSelection::TagAndDigest { digest, .. } => {
                Some(format!("{}@{digest}", self.name))
            }
            ImageSelection::Tag(_) => None,
        }
    }
}

impl fmt::Display for ImageReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.selection {
            ImageSelection::Tag(tag) => write!(f, "{}:{tag}", self.name),
            ImageSelection::Digest(digest) => write!(f, "{}@{digest}", self.name),
            ImageSelection::TagAndDigest { tag, digest } => {
                write!(f, "{}:{tag}@{digest}", self.name)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `from_tag` が通常のタグを Tag として扱い、`@` を含む入力を TagAndDigest にすること。
    #[test]
    fn from_tag_preserves_tag_and_digest() {
        assert_eq!(
            ImageSelection::from_tag("7.4"),
            ImageSelection::Tag("7.4".to_string()),
            "通常のタグは Tag になること"
        );
        assert_eq!(
            ImageSelection::from_tag("7.4@sha256:abc"),
            ImageSelection::TagAndDigest {
                tag: "7.4".to_string(),
                digest: "sha256:abc".to_string(),
            },
            "tag@digest は TagAndDigest になること"
        );
    }

    /// Display が選択の種類ごとに Docker 参照の形で出力すること。
    #[test]
    fn display_formats_each_selection() {
        let name = "ghcr.io/org/app";
        assert_eq!(
            ImageReference::new(name, ImageSelection::Tag("1.0".into())).to_string(),
            "ghcr.io/org/app:1.0",
            "タグのみの参照"
        );
        assert_eq!(
            ImageReference::new(name, ImageSelection::Digest("sha256:abc".into())).to_string(),
            "ghcr.io/org/app@sha256:abc",
            "ダイジェストのみの参照"
        );
        assert_eq!(
            ImageReference::new(
                name,
                ImageSelection::TagAndDigest {
                    tag: "1.0".into(),
                    digest: "sha256:abc".into(),
                }
            )
            .to_string(),
            "ghcr.io/org/app:1.0@sha256:abc",
            "タグとダイジェストの参照"
        );
    }
}
