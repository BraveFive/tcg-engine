//! 仕様書のパラメータ（P-nnn）の値。`params/params.json` をビルドのときに取り込む。

use serde_json::{Map, Value};

const SOURCE: &str = include_str!("../../../params/params.json");

/// すべてのパラメータを、ID をキーにして返す。
///
/// # Errors
/// `params.json` が JSON のオブジェクトでないとき。
pub fn all() -> Result<Map<String, Value>, serde_json::Error> {
    serde_json::from_str(SOURCE)
}
