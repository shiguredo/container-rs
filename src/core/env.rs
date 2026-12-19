//! コンテナへ渡す環境変数の整形。

use std::collections::BTreeMap;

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
