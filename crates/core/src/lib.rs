//! TCG の対戦を進行する核。
//!
//! ファイル・通信・画面・時刻・環境の乱数は使わない（spec 4.2、spec 7.4）。

pub mod params;

/// 核の版番号。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
