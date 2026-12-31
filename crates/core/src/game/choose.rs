//! 選択待ち（spec 4.5）と、カードを使うとき・誘発したときの対象の選択（spec 4.7）。

use super::{CardAt, Chosen, Context, Match, block_task};
use crate::action::Action;
use crate::effect::{BlockId, Effect, Mode, TargetRule};
use crate::event::{CardRef, Event};
use crate::ids::PlayerId;
use crate::view::ChoiceView;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Choice {
    /// 攻撃先を選ぶ。
    Attack { attacker: CardAt },
    /// 一枚ずつ選んで移す。
    Move {
        player: PlayerId,
        from: String,
        to: String,
        remaining: u32,
    },
    /// 使うカードか、誘発した効果の、効果と対象を選ぶ。
    Effect(Selecting),
    /// 効果の途中でカードを選ぶ。
    Pick {
        player: PlayerId,
        cards: Vec<CardAt>,
        picked: Vec<CardAt>,
        remaining: u32,
        up_to: bool,
        block: BlockId,
    },
    /// 見ているカードから選んで移す。
    Look {
        player: PlayerId,
        cards: Vec<CardAt>,
        to: String,
        remaining: u32,
        up_to: bool,
        rest_to_bottom: bool,
        cause: Option<CardRef>,
    },
}

/// 効果と対象の、選びかけの内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Selecting {
    /// カードを使う行動の ID。誘発なら空。
    pub action: Option<String>,
    pub context: Context,
    /// `targets` の何番目を選んでいるか。
    pub group: usize,
}

impl Match {
    pub(super) fn choosing_player(&self, choice: &Choice) -> PlayerId {
        match choice {
            Choice::Attack { .. } => self.active,
            Choice::Effect(s) => s.context.player,
            Choice::Move { player, .. }
            | Choice::Pick { player, .. }
            | Choice::Look { player, .. } => *player,
        }
    }

    /// 選択待ちの選択肢。
    pub(super) fn options(&self, choice: &Choice) -> Vec<Action> {
        let current = |cards: &[CardAt]| -> Vec<Action> {
            let cards = cards.iter().filter(|c| self.is_current(**c));
            cards.map(|c| Action::ChooseCard { card: c.id }).collect()
        };
        let mut options = match choice {
            Choice::Attack { .. } => self.attack_targets(),
            Choice::Move { player, from, .. } => self.players[player.0].zones[from]
                .iter()
                .map(|&card| Action::ChooseCard { card })
                .collect(),
            Choice::Effect(s) => self.effect_options(s),
            Choice::Pick { cards, .. } | Choice::Look { cards, .. } => current(cards),
        };
        let can_stop = match choice {
            Choice::Pick { up_to, .. } | Choice::Look { up_to, .. } => *up_to,
            Choice::Effect(s) => self.current_rule(s).is_some_and(|r| r.up_to),
            _ => false,
        };
        if can_stop {
            options.push(Action::Done);
        }
        if let Choice::Attack { .. }
        | Choice::Effect(Selecting {
            action: Some(_), ..
        }) = choice
        {
            options.push(Action::Cancel);
        }
        options
    }

    /// 選択待ちにする。選ぶものがなければ、選び終えたものとして進める。
    pub(super) fn ask(&mut self, choice: Choice, events: &mut Vec<Event>) {
        let is_done = match &choice {
            Choice::Attack { .. } => false,
            Choice::Move { remaining, .. }
            | Choice::Pick { remaining, .. }
            | Choice::Look { remaining, .. } => {
                *remaining == 0
                    || !self
                        .options(&choice)
                        .iter()
                        .any(|a| matches!(a, Action::ChooseCard { .. }))
            }
            Choice::Effect(s) => {
                let mut s = s.clone();
                if self.advance(&mut s) {
                    self.selected(s, events);
                } else {
                    self.choice = Some(Choice::Effect(s));
                }
                return;
            }
        };
        if is_done {
            self.end_choice(choice);
        } else {
            self.choice = Some(choice);
        }
    }

    /// 選択待ちに答える。`action` は選択肢にあることを確かめてある。
    pub(super) fn choose(&mut self, action: &Action, events: &mut Vec<Event>) {
        let Some(mut choice) = self.choice.take() else {
            return;
        };
        if *action == Action::Done {
            if let Choice::Effect(s) = &mut choice {
                s.group += 1;
                self.ask(choice, events);
            } else {
                self.end_choice(choice);
            }
            return;
        }
        let card = match action {
            Action::ChooseCard { card } => Some(self.at(*card)),
            _ => None,
        };
        match &mut choice {
            Choice::Attack { attacker } => {
                let attacker = attacker.id;
                self.attack(attacker, action, events);
                return;
            }
            Choice::Move { to, remaining, .. } => {
                if let Some(card) = card {
                    self.move_card(card.id, to, false, None, events);
                }
                *remaining -= 1;
            }
            Choice::Pick {
                cards,
                picked,
                remaining,
                ..
            } => {
                cards.retain(|c| Some(*c) != card);
                picked.extend(card);
                *remaining -= 1;
            }
            Choice::Look {
                cards,
                to,
                remaining,
                cause,
                ..
            } => {
                cards.retain(|c| Some(*c) != card);
                if let Some(card) = card {
                    self.move_card(card.id, to, false, cause.as_ref(), events);
                }
                *remaining -= 1;
            }
            Choice::Effect(s) => match action {
                Action::ChooseMode { mode } => s.context.mode = Some(*mode),
                Action::ChoosePlayer { player } => {
                    s.context.targets[s.group].push(Chosen::Player(*player));
                }
                _ => s.context.targets[s.group].extend(card.map(Chosen::Card)),
            },
        }
        self.ask(choice, events);
    }

    /// 効果の途中の選択を終える。
    fn end_choice(&mut self, choice: Choice) {
        match choice {
            Choice::Pick { picked, block, .. } => {
                let each = picked.into_iter().rev();
                self.tasks.extend(each.map(|c| block_task(block, Some(c))));
            }
            Choice::Look {
                player,
                cards,
                rest_to_bottom: true,
                ..
            } => {
                let rest: Vec<_> = cards
                    .into_iter()
                    .filter(|c| self.is_current(*c))
                    .map(|c| c.id)
                    .collect();
                if let Some(first) = rest.first() {
                    let zone = self.card(*first).zone.clone();
                    if let Some(all) = self.players[player.0].zones.get_mut(&zone) {
                        all.retain(|c| !rest.contains(c));
                        all.extend(rest);
                    }
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ 効果と対象

    pub(super) fn effect(&self, context: &Context) -> Option<&Effect> {
        let id = context.effect.as_ref()?;
        let card = &self.definition.cards[&id.card];
        match id.trigger {
            Some(i) => card.triggers.get(i).map(|t| &t.effect),
            None => card.on_use.as_ref(),
        }
    }

    pub(super) fn mode(&self, context: &Context) -> Option<&Mode> {
        self.effect(context)?.modes.get(context.mode?)
    }

    fn current_rule(&self, s: &Selecting) -> Option<&TargetRule> {
        self.mode(&s.context)?.targets.get(s.group)
    }

    /// 対象に選べるもの。
    fn candidates(&self, rule: &TargetRule, context: &Context) -> Vec<Chosen> {
        let source = context.source.map(|c| c.id);
        let mut all = Vec::new();
        if let Some(side) = rule.players {
            all.extend(
                self.side(side, context.player)
                    .into_iter()
                    .map(Chosen::Player),
            );
        }
        if let Some(filter) = &rule.cards {
            let mut cards = self.filtered(filter, context.player, source);
            // 使うカードは、効果が起きるときには元のゾーンにない
            cards.retain(|&c| !(context.moves_source && source == Some(c)));
            all.extend(cards.into_iter().map(|c| Chosen::Card(self.at(c))));
        }
        all
    }

    fn is_mode_available(&self, mode: &Mode, context: &Context) -> bool {
        mode.targets
            .iter()
            .all(|rule| rule.up_to || self.candidates(rule, context).len() >= rule.count)
    }

    /// 必要な数の対象を選べる効果が、一つでもある。
    pub(super) fn is_effect_available(&self, context: &Context) -> bool {
        self.effect(context)
            .is_none_or(|e| e.modes.iter().any(|m| self.is_mode_available(m, context)))
    }

    fn effect_options(&self, s: &Selecting) -> Vec<Action> {
        let Some(rule) = self.current_rule(s) else {
            let modes = self.effect(&s.context).into_iter().flat_map(|e| &e.modes);
            return modes
                .enumerate()
                .filter(|(_, m)| self.is_mode_available(m, &s.context))
                .map(|(mode, _)| Action::ChooseMode { mode })
                .collect();
        };
        self.candidates(rule, &s.context)
            .into_iter()
            .filter(|c| !s.context.targets[s.group].contains(c))
            .map(|c| match c {
                Chosen::Player(player) => Action::ChoosePlayer { player },
                Chosen::Card(card) => Action::ChooseCard { card: card.id },
            })
            .collect()
    }

    /// 次に選ぶところまで進める。すべてを選び終えていれば `true`。
    fn advance(&self, s: &mut Selecting) -> bool {
        let Some(effect) = self.effect(&s.context) else {
            return true;
        };
        if s.context.mode.is_none() {
            if effect.choose_mode {
                return false;
            }
            s.context.mode = Some(0);
        }
        let count = self.mode(&s.context).map_or(0, |m| m.targets.len());
        s.context.targets.resize(count, Vec::new());
        while let Some(rule) = self.current_rule(s) {
            if s.context.targets[s.group].len() < rule.count && !self.effect_options(s).is_empty() {
                return false;
            }
            s.group += 1;
        }
        true
    }

    /// 選び終えた。カードなら使い、誘発なら順番を待つ。
    fn selected(&mut self, s: Selecting, events: &mut Vec<Event>) {
        match &s.action {
            Some(action) => self.use_selected(action, s.context, events),
            None => self.waiting.push_back(s.context),
        }
    }

    /// まだ条件に合う対象。`group` を省略すると、すべての対象。
    pub(super) fn valid_targets(&self, context: &Context, group: Option<usize>) -> Vec<Chosen> {
        let rules = self.mode(context).into_iter().flat_map(|m| &m.targets);
        rules
            .zip(&context.targets)
            .enumerate()
            .filter(|(i, _)| group.is_none_or(|g| g == *i))
            .flat_map(|(_, (rule, chosen))| chosen.iter().map(move |c| (rule, *c)))
            .filter(|(rule, chosen)| match chosen {
                Chosen::Player(_) => true,
                Chosen::Card(card) => {
                    self.is_current(*card)
                        && rule.cards.as_ref().is_some_and(|f| {
                            self.fits(f, card.id, context.player, context.source.map(|c| c.id))
                        })
                }
            })
            .map(|(_, chosen)| chosen)
            .collect()
    }

    /// 選んだ対象が、すべて条件に合わなくなった（spec 4.7）。
    pub(super) fn lost_all_targets(&self, context: &Context) -> bool {
        context.targets.iter().any(|t| !t.is_empty())
            && self.valid_targets(context, None).is_empty()
    }

    // ------------------------------------------------------------ 表示

    /// 選択待ちの内容。`viewer` に見えない内容なら `None`。
    pub(super) fn choice_view(&self, viewer: Option<PlayerId>) -> Option<ChoiceView> {
        let choice = self.choice.as_ref()?;
        let is_secret = matches!(
            choice,
            Choice::Look { .. }
                | Choice::Effect(Selecting {
                    action: Some(_),
                    ..
                })
        );
        if is_secret && viewer.is_some_and(|v| v != self.choosing_player(choice)) {
            return None;
        }
        Some(match choice {
            Choice::Attack { attacker } => ChoiceView::AttackTarget {
                attacker: attacker.id,
            },
            Choice::Move {
                from,
                to,
                remaining,
                ..
            } => ChoiceView::MoveCard {
                from: from.clone(),
                to: to.clone(),
                remaining: *remaining,
            },
            Choice::Effect(s) => {
                let card = s.context.source?.id;
                match self.current_rule(s) {
                    Some(rule) => {
                        let remaining = rule.count - s.context.targets[s.group].len();
                        ChoiceView::Target {
                            card,
                            remaining: u32::try_from(remaining).unwrap_or(u32::MAX),
                        }
                    }
                    None => ChoiceView::Mode {
                        card,
                        modes: self
                            .effect(&s.context)?
                            .modes
                            .iter()
                            .map(|m| m.name.clone())
                            .collect(),
                    },
                }
            }
            Choice::Pick { remaining, .. } => ChoiceView::Card {
                card: self.context.as_ref()?.source.map(|c| c.id),
                remaining: *remaining,
            },
            Choice::Look {
                cards,
                to,
                remaining,
                ..
            } => ChoiceView::LookedCard {
                cards: cards.iter().map(|c| self.card_view(c.id)).collect(),
                to: to.clone(),
                remaining: *remaining,
            },
        })
    }
}
