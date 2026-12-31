//! 核の受け入れテスト。仕様書の受け入れ条件（AC）ごとに、テスト名に ID を入れて書く。
//! 例: `ac_2_1_01_...`

#[path = "core/battle.rs"]
mod battle;
#[path = "core/common.rs"]
mod common;
#[path = "core/continuous.rs"]
mod continuous;
#[path = "core/effects.rs"]
mod effects;
#[path = "core/progress.rs"]
mod progress;
#[path = "core/sample_a.rs"]
mod sample_a;
#[path = "core/triggers.rs"]
mod triggers;

/// 雛形が動くことの確認。パラメータのファイルを読み込める。
#[test]
fn scaffold_params_are_readable() {
    assert!(tcg_engine_core::params::all().is_ok());
}
