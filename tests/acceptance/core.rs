//! 核の受け入れテスト。仕様書の受け入れ条件（AC）ごとに、テスト名に ID を入れて書く。
//! 例: `ac_2_1_01_...`

/// 雛形が動くことの確認。パラメータのファイルを読み込める。
#[test]
fn scaffold_params_are_readable() {
    assert!(tcg_engine_core::params::all().is_ok());
}
