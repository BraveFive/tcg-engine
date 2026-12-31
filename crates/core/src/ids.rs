//! プレイヤーとカードを見分ける番号。

use serde::{Deserialize, Serialize};

/// プレイヤーの番号。渡したデッキの順に 0 から数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlayerId(pub usize);

/// 対戦中のカード一枚ごとの番号（spec 4.3）。同じ種類のカードでも、一枚ごとに違う。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CardId(pub u32);
