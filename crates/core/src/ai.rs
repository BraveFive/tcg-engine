//! AI（spec 4.19）。行動を選んで返すだけで、対戦は変えない。

use crate::action::Action;
use crate::error::Error;
use crate::game::Match;
use crate::params;
use crate::rng::Rng;

/// 選べる行動から、投了を除いて無作為に選ぶ AI。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RandomAi {
    rng: Rng,
    /// 最後に選んだターンと、そのターンに選んだ行動の数。
    turn: u32,
    chosen: i64,
}

impl RandomAi {
    /// AI の種を指定して作る。種が同じなら、同じ対戦で同じ選択をする。
    #[must_use]
    pub fn new(seed: u64) -> Self {
        // 対戦と同じ種を渡しても、対戦の乱数と同じ並びにならないようにする
        Self {
            rng: Rng::new(seed ^ 0xA5A5_5A5A_C3C3_3C3C),
            turn: 0,
            chosen: 0,
        }
    }

    /// いま判断するプレイヤーの行動を選ぶ。
    ///
    /// # Errors
    /// 選べる行動がないとき。
    pub fn choose(&mut self, game: &Match) -> Result<Action, Error> {
        let mut actions = game.actions();
        actions.retain(|a| *a != Action::Concede);
        if actions.is_empty() {
            return Err(Error::NoAction);
        }
        let turn = game.turn();
        if self.turn != turn {
            self.turn = turn;
            self.chosen = 0;
        }
        // 止められる繰り返しを続けないよう、上限に達したらフェーズを終える
        if self.chosen >= params::int("P-009") && actions.contains(&Action::EndPhase) {
            return Ok(Action::EndPhase);
        }
        self.chosen += 1;
        Ok(actions.swap_remove(self.rng.below(actions.len())))
    }
}
