//! `ImageSelection` と `ImageReference`。
//!
//! testcontainers-rs 0.29 で追加されたイメージ参照の型。
//! タグだけ・ダイジェストだけ・タグとダイジェストの組を表現し、
//! 完全な Docker 参照文字列への整形とパースを提供する。

use std::{fmt, str::FromStr};

use container_image_dist_ref::{
    ImgRef,
    digest::{Compliance, Standard},
};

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
/// Docker 参照の構文を検証しない。`FromStr` は外部に問い合わせずに構文を検証する。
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

/// Docker の完全なイメージ参照のパースに失敗したことを表す。
#[derive(Debug)]
pub enum ParseImageReferenceError {
    /// Docker の参照構文に合わない。
    Syntax {
        /// 失敗位置 (byte offset)。
        position: usize,
        /// 失敗内容の詳細。
        detail: String,
    },
    /// ダイジェストのエンコードや長さがアルゴリズムと合わない。
    Digest {
        /// 失敗内容の詳細。
        detail: String,
    },
}

impl fmt::Display for ParseImageReferenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseImageReferenceError::Syntax { position, detail } => {
                write!(f, "invalid image reference at byte {position}: {detail}")
            }
            ParseImageReferenceError::Digest { detail } => {
                write!(f, "invalid image digest: {detail}")
            }
        }
    }
}

impl std::error::Error for ParseImageReferenceError {}

impl FromStr for ImageReference {
    type Err = ParseImageReferenceError;

    /// 完全な参照をパースする。
    ///
    /// 名前はレジストリ展開せずそのまま保持する。タグもダイジェストも無い名前は、
    /// Docker の慣例と同じく `latest` タグとして扱う。
    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let parsed = ImgRef::new(input).map_err(|error| ParseImageReferenceError::Syntax {
            position: usize::from(error.index()),
            detail: format!("{:?}", error.kind()),
        })?;
        if let Some(digest) = parsed.digest() {
            if !digest.compliance().compliant_with(Standard::Distribution) {
                return Err(ParseImageReferenceError::Digest {
                    detail: "digest must follow Docker distribution syntax".into(),
                });
            }
            digest
                .encoded()
                .validate_algorithm(&digest.algorithm(), Compliance::Distribution)
                .map_err(|error| ParseImageReferenceError::Digest {
                    detail: format!("{:?}", error.kind()),
                })?;
        }
        let selection = match (parsed.tag(), parsed.digest()) {
            (Some(tag), Some(digest)) => ImageSelection::TagAndDigest {
                tag: tag.into(),
                digest: digest.to_str().into(),
            },
            (None, Some(digest)) => ImageSelection::Digest(digest.to_str().into()),
            (Some(tag), None) => ImageSelection::Tag(tag.into()),
            (None, None) => ImageSelection::Tag("latest".into()),
        };
        Ok(Self::new(parsed.name().to_str(), selection))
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

    /// FromStr が名前・タグ・ダイジェストを分解し、無指定なら latest を選ぶこと。
    #[test]
    fn from_str_parses_tag_digest_and_default() {
        let reference: ImageReference = "localhost:5000/team/redis:7.4"
            .parse()
            .expect("タグ付き参照のパースに成功すること");
        assert_eq!(reference.name(), "localhost:5000/team/redis");
        assert_eq!(reference.selection(), &ImageSelection::Tag("7.4".into()));

        let default: ImageReference = "redis".parse().expect("タグ無し参照のパースに成功すること");
        assert_eq!(default.name(), "redis");
        assert_eq!(
            default.selection(),
            &ImageSelection::Tag("latest".into()),
            "タグもダイジェストも無い名前は latest になること"
        );

        let digest: ImageReference =
            "redis@sha256:0000000000000000000000000000000000000000000000000000000000000000"
                .parse()
                .expect("ダイジェスト参照のパースに成功すること");
        assert_eq!(digest.name(), "redis");
        assert!(matches!(digest.selection(), ImageSelection::Digest(_)));

        let both: ImageReference =
            "redis:7.4@sha256:0000000000000000000000000000000000000000000000000000000000000000"
                .parse()
                .expect("タグとダイジェストの参照のパースに成功すること");
        assert_eq!(both.name(), "redis");
        assert!(matches!(
            both.selection(),
            ImageSelection::TagAndDigest { .. }
        ));
    }

    /// 不正な参照が構文エラーになること。
    #[test]
    fn from_str_rejects_invalid_syntax() {
        assert!(
            "".parse::<ImageReference>().is_err(),
            "空の参照は拒否されること"
        );
        assert!(
            "Redis:7.4".parse::<ImageReference>().is_err(),
            "大文字を含む名前は Docker の構文に合わないこと"
        );
    }
}
