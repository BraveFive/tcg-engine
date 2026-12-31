//! 読み取り用の状態（spec 4.13）。書き換えても、対戦には影響しない。

use crate::ids::{CardId, PlayerId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 対戦の状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchView {
    /// 今のターン。両者のターンを合わせて 1 から数える。
    pub turn: u32,
    /// ターンを進めているプレイヤー。
    pub active_player: PlayerId,
    /// 今のフェーズの ID。
    pub phase: String,
    /// いま判断するプレイヤー。対戦が終わっていれば空。
    pub decision_player: Option<PlayerId>,
    /// 選択待ちの内容。選択待ちでなければ空。相手だけが知る内容の選択待ちも空になる。
    pub choice: Option<ChoiceView>,
    /// いま行っている効果と、行うのを待っている誘発。先に行うものから順に並ぶ。
    pub effects: Vec<EffectView>,
    /// プレイヤーの番号の順。
    pub players: Vec<PlayerView>,
    pub result: Option<MatchResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerView {
    pub id: PlayerId,
    /// 体力やマナなど。キーはルール定義の `player_values` の ID。
    pub values: BTreeMap<String, i64>,
    /// キーはルール定義の `zones` の ID。
    pub zones: BTreeMap<String, ZoneView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneView {
    /// 枚数。中身が見えなくても入る。
    pub count: usize,
    /// 中身。山札は先頭が次に引くカード。移ってきたカードは末尾に加わる。
    /// 見えないゾーンでは空（`None`）。
    pub cards: Option<Vec<CardView>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardView {
    pub id: CardId,
    /// カード定義の ID。
    pub card: String,
    pub owner: PlayerId,
    /// 今の能力の値。`health` に指定した能力は、受けたダメージを引いた値になる。
    pub values: BTreeMap<String, i64>,
    /// 今の性質（タグ）。与えられたものを含む。
    pub tags: BTreeSet<String>,
    /// 付いている印の数。0 のものは含まない。
    pub marks: BTreeMap<String, i64>,
}

/// 行っている効果か、待っている誘発。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectView {
    pub player: PlayerId,
    /// 効果を持つカード。使ったカードは、処理が終わるまでどのゾーンにも入っていない。
    pub card: CardView,
}

/// 選択待ちの内容。選択肢そのものは `Match::actions` が返す。
///
/// `Match::view` では、判断するプレイヤーだけが知る内容（使う途中のカードと、見ているカード）は、相手の選択待ちに含まれない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChoiceView {
    /// 攻撃先を選ぶ。
    AttackTarget { attacker: CardId },
    /// `from` から `to` に移すカードを選ぶ。一枚ずつ選び、`remaining` は残りの枚数。
    MoveCard {
        from: String,
        to: String,
        remaining: u32,
    },
    /// カードを使うときか、誘発したときに、`card` の効果の一つを選ぶ。`modes` は、選べない効果も含む表示名の一覧。
    Mode { card: CardId, modes: Vec<String> },
    /// `card` の効果の対象を、一つずつ選ぶ。`remaining` は残りの数。
    Target { card: CardId, remaining: u32 },
    /// 効果の途中で、カードを一枚ずつ選ぶ。
    Card {
        card: Option<CardId>,
        remaining: u32,
    },
    /// 見ているカード `cards` から、`to` に移すカードを選ぶ。
    LookedCard {
        cards: Vec<CardView>,
        to: String,
        remaining: u32,
    },
}

/// 対戦の結果（spec 4.11）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchResult {
    /// 勝者。引き分けなら空。
    pub winner: Option<PlayerId>,
    pub reason: EndReason,
    /// 終わったときのターン。
    pub turns: u32,
}

/// 終わった理由。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EndReason {
    /// 投了。
    Concede { player: PlayerId },
    /// ルール定義の `checks` に書いた条件。`id` と `name`（表示名）は、書いたものがそのまま入る。
    Rule { id: String, name: String },
}
