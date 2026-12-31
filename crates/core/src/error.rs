//! エラー（spec 7.2）。種類を表す決まった名前（`code`）と、関係する値で返す。

use crate::event::CardRef;
use crate::ids::{CardId, PlayerId};
use serde::Serialize;
use std::fmt;

/// 核が返すエラー。JSON では `{"code":"not_your_decision", ...}` の形になる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Error {
    /// 定義かデッキのデータに誤りがある。
    InvalidDefinition { issues: Vec<Issue> },
    /// デッキの数が、ルールの人数と合わない（spec 4.2）。
    PlayerCountMismatch { expected: usize, actual: usize },
    /// カード定義にないカードが、デッキに入っている。
    UnknownCard { player: PlayerId, card: String },
    /// 対戦に存在できるカードの上限を超えた。
    TooManyCards { limit: usize, actual: usize },
    /// 対戦や AI の設定の値が、範囲の外にある。
    OutOfRange {
        item: String,
        value: i64,
        min: i64,
        max: i64,
    },
    /// 対戦は終了している（spec 2.2）。
    MatchOver { player: PlayerId },
    /// 判断する番ではないプレイヤーの行動。
    NotYourDecision {
        player: PlayerId,
        decision_player: PlayerId,
    },
    /// 今は選べない行動。
    ActionNotAvailable {
        player: PlayerId,
        card: Option<CardId>,
        reason: Reason,
    },
    /// 自動の処理が、上限の回数を超えて続いた（spec 4.8）。`cards` は、続いていた処理に関係するカード。
    ProcessingLimit { limit: i64, cards: Vec<CardRef> },
    /// AI が選べる行動がない。
    NoAction,
}

/// 行動を選べない理由。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reason {
    /// 選択待ちなので、先に選ぶ必要がある。
    ChoicePending,
    /// 選択待ちではない。
    NoChoicePending,
    /// 選択肢にない。
    NotAnOption,
    /// 今のフェーズではできない。
    WrongPhase,
    /// カードが、必要なゾーンにない。または種類が違う。
    WrongCard,
    /// コストが足りない。
    NotEnough {
        value: String,
        required: i64,
        available: i64,
    },
    /// 行き先のゾーンに空きがない。
    ZoneFull { zone: String },
    /// 場に出たターンなので攻撃できない。
    JustEntered,
    /// このターンの攻撃の回数を使い切った。
    AlreadyAttacked,
    /// 攻撃できる相手か、効果の対象が足りない。
    NoTarget,
}

/// 定義の誤り。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    /// 定義の中の場所（`rules.phases[0].on_start[1].amount` など）。
    pub path: String,
    #[serde(flatten)]
    pub kind: IssueKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IssueKind {
    /// JSON として読めない。
    Syntax { line: usize, column: usize },
    /// 必須の項目がない。
    Missing,
    /// 型が違う。
    WrongType { expected: &'static str },
    /// 決められていない項目の名前。
    UnknownField,
    /// 選択肢にない値。
    InvalidChoice {
        value: String,
        choices: Vec<&'static str>,
    },
    /// 範囲の外の値。
    OutOfRange { value: i64, min: i64, max: i64 },
    /// 存在しないものの参照。
    UnknownReference { value: String },
    /// ID の重複。
    Duplicate { value: String },
    /// 決まった数より少ない。
    Empty,
}

impl Error {
    /// 種類を表す決まった名前。
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidDefinition { .. } => "invalid_definition",
            Self::PlayerCountMismatch { .. } => "player_count_mismatch",
            Self::UnknownCard { .. } => "unknown_card",
            Self::TooManyCards { .. } => "too_many_cards",
            Self::OutOfRange { .. } => "out_of_range",
            Self::MatchOver { .. } => "match_over",
            Self::NotYourDecision { .. } => "not_your_decision",
            Self::ActionNotAvailable { .. } => "action_not_available",
            Self::ProcessingLimit { .. } => "processing_limit",
            Self::NoAction => "no_action",
        }
    }
}

impl fmt::Display for Error {
    /// 開発者向けの補足の文（英語）。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {self:?}", self.code())
    }
}

impl std::error::Error for Error {}
