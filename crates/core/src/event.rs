//! 起きた出来事（spec 4.12）。起きた順に並べて返す。

use crate::ids::{CardId, PlayerId};
use crate::view::MatchResult;
use serde::{Deserialize, Serialize};

/// 出来事に関係するカード。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRef {
    /// 対戦中の一枚ごとの番号。
    pub id: CardId,
    /// カード定義の ID（`MA-01` など）。
    pub card: String,
}

/// 攻撃先や、値が変わった相手。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Player(PlayerId),
    Card(CardRef),
}

/// 出来事。JSON では `{"type":"card_moved", ...}` の形になる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// 対戦が始まった。
    MatchStarted { first: PlayerId },
    /// ターンが始まった。`turn` は両者のターンを合わせて 1 から数える。
    TurnStarted { turn: u32, player: PlayerId },
    /// フェーズに入った。
    PhaseStarted { player: PlayerId, phase: String },
    /// ゾーンのカードを混ぜた。
    ZoneShuffled { player: PlayerId, zone: String },
    /// カードを使う行動をした。コストの支払いより先に通知する。
    CardUsed {
        player: PlayerId,
        action: String,
        card: CardRef,
    },
    /// カードがゾーンを移った。見えないカードは `card` が空になる。
    CardMoved {
        player: PlayerId,
        card: Option<CardRef>,
        from: String,
        to: String,
        cause: Option<CardRef>,
    },
    /// 行き先に空きがなく、カードを移せなかった。
    MoveFailed {
        player: PlayerId,
        card: Option<CardRef>,
        from: String,
        to: String,
    },
    /// カードを引けなかった。`count` は足りなかった枚数。
    DrawFailed { player: PlayerId, count: u32 },
    /// プレイヤーかカードの値が変わった。ダメージもこれで通知する。`cause` は原因となったカード。
    ValueChanged {
        target: Target,
        value: String,
        before: i64,
        after: i64,
        cause: Option<CardRef>,
    },
    /// 誘発した効果が始まった（spec 4.8）。
    Triggered { player: PlayerId, card: CardRef },
    /// すべての対象がいなくなり、`card` の効果を行わなかった（spec 4.7）。
    TargetsLost { player: PlayerId, card: CardRef },
    /// カードを見せた。
    CardRevealed { player: PlayerId, card: CardRef },
    /// 新しいカードを作った。見えないゾーンに作ったカードは `card` が空になる。
    CardCreated {
        player: PlayerId,
        card: Option<CardRef>,
        to: String,
        cause: Option<CardRef>,
    },
    /// 枚数の上限のため、カードを作れなかった。`card` はカード定義の ID、`count` は作れなかった枚数。
    CreateFailed {
        player: PlayerId,
        card: String,
        count: u32,
    },
    /// カードに性質（タグ）を与えた。
    TagGranted {
        card: CardRef,
        tag: String,
        cause: Option<CardRef>,
    },
    /// カードに付いた印の数が変わった。
    MarksChanged {
        card: CardRef,
        mark: String,
        before: i64,
        after: i64,
        cause: Option<CardRef>,
    },
    /// 追加のターンを得た。
    ExtraTurnGained { player: PlayerId },
    /// フェーズを飛ばした。
    PhaseSkipped { player: PlayerId, phase: String },
    /// 攻撃した。
    Attacked {
        player: PlayerId,
        attacker: CardRef,
        target: Target,
    },
    /// 対戦が終わった。
    MatchEnded { result: MatchResult },
}
