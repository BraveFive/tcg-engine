//! プレイヤーが選ぶ行動と選択（spec 4.5）。

use crate::ids::{CardId, PlayerId};
use serde::{Deserialize, Serialize};

/// 行動。JSON では `{"type":"attack","card":12}` の形になる。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// ルール定義の `actions` に書いた行動を、カードを指定して行う（カードを使うなど）。
    UseCard { action: String, card: CardId },
    /// このカードで攻撃する。続けて攻撃先の選択待ちになる（spec 4.10）。
    Attack { card: CardId },
    /// 選択待ちで、カードを選ぶ。
    ChooseCard { card: CardId },
    /// 選択待ちで、プレイヤーを選ぶ。
    ChoosePlayer { player: PlayerId },
    /// 選択待ちで、選ばせる効果（`modes`）の一つを選ぶ。`mode` は、書いた順に 0 から数える。
    ChooseMode { mode: usize },
    /// 選択待ちで、これ以上は選ばずに終える。`up_to` と書いた選択だけで選べる。
    Done,
    /// 選択待ちをやめて、選ぶ前に戻る。やめられる選択待ちだけで選べる。
    Cancel,
    /// 今のフェーズを終える。
    EndPhase,
    /// 投了する（spec 2.2）。
    Concede,
}
