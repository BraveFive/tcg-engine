//! 仕様書のパラメータ（P-nnn）の値。`params/params.json` をビルドのときに取り込む。

use serde_json::{Map, Value};
use std::sync::LazyLock;

const SOURCE: &str = include_str!("../../../params/params.json");

/// すべてのパラメータを、ID をキーにして返す。
///
/// # Errors
/// `params.json` が JSON のオブジェクトでないとき。
pub fn all() -> Result<Map<String, Value>, serde_json::Error> {
    serde_json::from_str(SOURCE)
}

/// 整数のパラメータを、ID（`P-010` など）で読む。
///
/// # Panics
/// ID がないか、整数でないとき。`params.json` はビルドのときに取り込むため、テストで見つかる。
#[must_use]
pub fn int(id: &str) -> i64 {
    static PARAMS: LazyLock<Map<String, Value>> = LazyLock::new(|| all().unwrap_or_default());
    PARAMS
        .get(id)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("params.json has no integer {id}"))
}
