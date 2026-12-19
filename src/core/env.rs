//! コンテナへ渡す環境変数の整形。

use std::collections::BTreeMap;

/// `SHIGUREDO_CONTAINER_COMMAND=keep` のとき、コンテナの自動削除を抑止する。
///
/// テスト終了後にコンテナを残して調査したい場合に使う。`Drop` 時の自動削除と
/// 起動失敗時のロールバックだけを抑止し、明示的な `rm` には影響しない。
/// `keep` 以外の値や未設定のときは通常どおり自動削除する。
pub(crate) fn keep() -> bool {
    matches!(
        std::env::var("SHIGUREDO_CONTAINER_COMMAND").as_deref(),
        Ok("keep")
    )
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
