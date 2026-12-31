//! TCG の対戦を進行する核。
//!
//! ファイル・通信・画面・時刻・環境の乱数は使わない（spec 4.2、spec 7.4）。
//!
//! 使い方の流れ（spec 2.1）:
//! 1. [`Definition::from_json`] と [`Deck::from_json`] で定義を読み、[`Match::new`] で対戦を作る
//! 2. [`Match::decision_player`] と [`Match::actions`] で、判断するプレイヤーと選べる行動を得る
//! 3. 選んだ行動を [`Match::apply`] に渡し、起きた出来事を受け取る
//! 4. [`Match::result`] に結果が入るまで、2 に戻る

pub mod action;
pub mod ai;
pub mod definition;
pub mod effect;
pub mod error;
pub mod event;
pub mod game;
pub mod ids;
pub mod params;
mod parser;
mod read;
mod rng;
pub mod view;

pub use action::Action;
pub use ai::RandomAi;
pub use definition::{Deck, Definition};
pub use error::{Error, Issue, IssueKind, Reason};
pub use event::{CardRef, Event, Target};
pub use game::{Match, MatchConfig};
pub use ids::{CardId, PlayerId};
pub use view::{
    CardView, ChoiceView, EffectView, EndReason, MatchResult, MatchView, PlayerView, ZoneView,
};

/// 核の版番号。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
