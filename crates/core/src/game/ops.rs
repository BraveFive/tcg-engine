//! 処理（`do` に書く部品）を一つずつ行う（spec 4.7）。

use super::choose::Choice;
use super::{Applied, CardAt, Chosen, Match, SelfEffect, Task, block_task, clamp};
use crate::effect::{Amount, BlockId, Change, Op, Until, Who};
use crate::event::{CardRef, Event};
use crate::ids::PlayerId;
use crate::params;
use crate::view::EndReason;
use std::sync::Arc;

impl Match {
    /// 処理の一覧の `at` 番目を行い、続きを積む。
    pub(super) fn run_block(
        &mut self,
        block: BlockId,
        at: usize,
        it: Option<CardAt>,
        events: &mut Vec<Event>,
    ) {
        let definition = Arc::clone(&self.definition);
        let (Some(op), Some(context)) = (definition.blocks[block].get(at), self.context.clone())
        else {
            return;
        };
        self.tasks.push(Task::Block {
            block,
            at: at + 1,
            it,
        });
        self.left.clear();
        let own = SelfEffect {
            context: &context,
            it,
        };
        let it_was_current = it.filter(|c| self.is_current(*c));
        let cause = context.source.map(|c| self.card_ref(c.id));
        self.run_op(op, own, cause.as_ref(), events);
        // 処理しているカードが自分の処理で移っても、続きの `it` で指せる
        if let Some(old) = it_was_current
            && !self.is_current(old)
        {
            let new = self.at(old.id);
            for task in &mut self.tasks {
                if let Task::Block { it: Some(it), .. } = task
                    && *it == old
                {
                    *it = new;
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)] // 処理の種類ごとに一つずつ並べた、一覧のため
    fn run_op(
        &mut self,
        op: &Op,
        own: SelfEffect,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        match op {
            Op::Add {
                player,
                value,
                amount,
            } => {
                let amount = self.amount(amount, own);
                for p in self.players_of(player, own) {
                    let after = self.players[p.0].values[value] + amount;
                    self.set_value(p, value, after, cause, events);
                }
            }
            Op::Set {
                player,
                value,
                amount,
            } => {
                let after = self.amount(amount, own);
                for p in self.players_of(player, own) {
                    self.set_value(p, value, after, cause, events);
                }
            }
            Op::Draw {
                player,
                from,
                to,
                count,
            } => {
                let count = self.count(count, own);
                for p in self.players_of(player, own) {
                    self.draw(p, (from, to), count, cause, events);
                }
            }
            Op::Shuffle { player, zone } => {
                for player in self.players_of(player, own) {
                    if let Some(cards) = self.players[player.0].zones.get_mut(zone) {
                        self.rng.shuffle(cards);
                    }
                    let zone = zone.clone();
                    events.push(Event::ZoneShuffled { player, zone });
                }
            }
            Op::Ready { player, zone } => {
                for p in self.players_of(player, own) {
                    for card in &self.players[p.0].zones[zone] {
                        self.cards[card.0 as usize].attacks = 0;
                    }
                }
            }
            Op::ChooseAndMove {
                player,
                from,
                to,
                count,
            } => {
                let remaining = self.count(count, own);
                for player in self.players_of(player, own).into_iter().rev() {
                    self.tasks.push(Task::Ask(Choice::Move {
                        player,
                        from: from.clone(),
                        to: to.clone(),
                        remaining,
                    }));
                }
            }
            Op::LookAndMove {
                player,
                from,
                look,
                to,
                count,
                up_to,
                rest_to_bottom,
            } => {
                let look = self.count(look, own) as usize;
                let remaining = self.count(count, own);
                for player in self.players_of(player, own).into_iter().rev() {
                    let cards = self.players[player.0].zones[from].iter().take(look);
                    self.tasks.push(Task::Ask(Choice::Look {
                        player,
                        cards: cards.map(|&c| self.at(c)).collect(),
                        to: to.clone(),
                        remaining,
                        up_to: *up_to,
                        rest_to_bottom: *rest_to_bottom,
                        cause: cause.cloned(),
                    }));
                }
            }
            Op::MoveSelf { to } => {
                if let Some(card) = own.context.source {
                    self.move_card(card.id, to, false, cause, events);
                }
            }
            Op::CardEffect => {
                if let Some(mode) = self.mode(own.context) {
                    let block = mode.block;
                    if self.lost_all_targets(own.context) {
                        self.targets_lost(own.context, events);
                    } else {
                        self.tasks.push(block_task(block, own.context.it));
                    }
                }
            }
            Op::Move { cards, to, top } => {
                for card in self.cards_of(cards, own) {
                    self.move_card(card.id, to, *top, cause, events);
                }
            }
            Op::Reveal { cards } => {
                for card in self.cards_of(cards, own) {
                    events.push(Event::CardRevealed {
                        player: self.card(card.id).owner,
                        card: self.card_ref(card.id),
                    });
                }
            }
            Op::Create {
                player,
                card,
                to,
                count,
            } => {
                let count = self.count(count, own);
                for player in self.players_of(player, own) {
                    let made = (0..count)
                        .take_while(|_| self.create(player, card, to, cause, events))
                        .count();
                    let left = count - u32::try_from(made).unwrap_or(count);
                    if left > 0 {
                        events.push(Event::CreateFailed {
                            player,
                            card: card.clone(),
                            count: left,
                        });
                    }
                }
            }
            Op::Damage { to, amount } => {
                let amount = self.amount(amount, own).max(0);
                self.change_health(to, -amount, own, cause, events);
            }
            Op::Heal { to, amount } => {
                let amount = self.amount(amount, own).max(0);
                self.change_health(to, amount, own, cause, events);
            }
            Op::Modify {
                cards,
                value,
                change: (kind, amount),
                until,
            } => {
                let amount = self.amount(amount, own);
                let change = match kind {
                    Change::Add(()) => Change::Add(amount),
                    Change::Set(()) => Change::Set(amount),
                };
                for card in self.cards_of(cards, own) {
                    self.modify(card, value, change, *until, cause, events);
                }
            }
            Op::Grant { cards, tag, until } => {
                for card in self.cards_of(cards, own) {
                    self.card_mut(card.id).tags.push((tag.clone(), *until));
                    events.push(Event::TagGranted {
                        card: self.card_ref(card.id),
                        tag: tag.clone(),
                        cause: cause.cloned(),
                    });
                }
            }
            Op::Mark {
                cards,
                mark,
                amount,
            } => {
                let amount = self.amount(amount, own);
                for card in self.cards_of(cards, own) {
                    self.mark(card, mark, amount, cause, events);
                }
            }
            Op::ExtraTurn { player } => {
                for player in self.players_of(player, own) {
                    self.extra_turns.push(player);
                    events.push(Event::ExtraTurnGained { player });
                }
            }
            Op::SkipPhase { player, phase } => {
                for player in self.players_of(player, own) {
                    self.skips.push((player, phase.clone()));
                }
            }
            Op::EndTurn => self.ending = true,
            Op::EndMatch { winner, id, name } => {
                let winner = winner.map(|side| self.side(side, own.context.player)[0]);
                let reason = EndReason::Rule {
                    id: id.clone(),
                    name: name.clone(),
                };
                self.finish(winner, reason, events);
            }
            Op::If {
                condition,
                then,
                otherwise,
            } => {
                let block = if self.condition(condition, own) {
                    *then
                } else {
                    *otherwise
                };
                self.tasks.push(block_task(block, own.it));
            }
            Op::Repeat { count, block } => {
                let limit = u32::try_from(params::int("P-046")).unwrap_or_default();
                for _ in 0..self.count(count, own).min(limit) {
                    self.tasks.push(block_task(*block, own.it));
                }
            }
            Op::ForEach { cards, block } => {
                let cards = self.cards_of(cards, own);
                self.for_each(cards, *block);
            }
            Op::Choose {
                player,
                cards,
                count,
                up_to,
                block,
            } => {
                let remaining = self.count(count, own);
                let cards = self.cards_of(cards, own);
                for player in self.players_of(player, own).into_iter().rev() {
                    self.tasks.push(Task::Ask(Choice::Pick {
                        player,
                        cards: cards.clone(),
                        picked: Vec::new(),
                        remaining,
                        up_to: *up_to,
                        block: *block,
                    }));
                }
            }
            Op::Random {
                cards,
                count,
                block,
            } => {
                let count = self.count(count, own) as usize;
                let mut cards = self.cards_of(cards, own);
                self.rng.shuffle(&mut cards);
                cards.truncate(count);
                self.for_each(cards, *block);
            }
        }
    }

    fn for_each(&mut self, cards: Vec<CardAt>, block: BlockId) {
        let each = cards.into_iter().rev();
        self.tasks.extend(each.map(|c| block_task(block, Some(c))));
    }

    /// 山札が足りなければ、引ける分だけ引く（spec 4.7）。
    fn draw(
        &mut self,
        player: PlayerId,
        (from, to): (&str, &str),
        count: u32,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        for drawn in 0..count {
            let Some(&card) = self.players[player.0].zones[from].first() else {
                self.players[player.0].failed_draw = true;
                events.push(Event::DrawFailed {
                    player,
                    count: count - drawn,
                });
                return;
            };
            if !self.move_card(card, to, false, cause, events) {
                return;
            }
        }
    }

    /// 回復する。負の数ならダメージを与える。
    fn change_health(
        &mut self,
        to: &Who,
        amount: i64,
        own: SelfEffect,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        let (players, cards) = (self.players_of(to, own), self.cards_of(to, own));
        let definition = Arc::clone(&self.definition);
        if let Some(value) = &definition.player_health {
            for p in players {
                let after = self.players[p.0].values[value] + amount;
                self.set_value(p, value, after, cause, events);
            }
        }
        for card in cards {
            if amount < 0 {
                self.damage_card(card.id, -amount, cause, events);
            } else {
                self.heal_card(card.id, amount, cause, events);
            }
        }
    }

    fn modify(
        &mut self,
        card: CardAt,
        value: &str,
        change: Change,
        until: Until,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        let before = self.card_value(card.id, value);
        self.clock += 1;
        let order = self.clock;
        self.card_mut(card.id).changes.push(Applied {
            order,
            value: value.to_owned(),
            change,
            until,
        });
        self.value_changed(card.id, value, before, cause, events);
    }

    fn mark(
        &mut self,
        card: CardAt,
        mark: &str,
        amount: i64,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        let marks = &mut self.card_mut(card.id).marks;
        let before = marks.get(mark).copied().unwrap_or(0);
        let after = clamp(before + amount).max(0);
        if after == before {
            return;
        }
        if after == 0 {
            marks.remove(mark);
        } else {
            marks.insert(mark.to_owned(), after);
        }
        events.push(Event::MarksChanged {
            card: self.card_ref(card.id),
            mark: mark.to_owned(),
            before,
            after,
            cause: cause.cloned(),
        });
    }

    // ------------------------------------------------------------ 指定と数

    fn players_of(&self, who: &Who, own: SelfEffect) -> Vec<PlayerId> {
        match who {
            Who::Player(side) => self.side(*side, own.context.player),
            Who::Targets(group) => self
                .valid_targets(own.context, *group)
                .into_iter()
                .filter_map(|c| match c {
                    Chosen::Player(p) => Some(p),
                    Chosen::Card(_) => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn cards_of(&self, who: &Who, own: SelfEffect) -> Vec<CardAt> {
        let source = own.context.source;
        let current = |c: Option<CardAt>| c.filter(|c| self.is_current(*c)).into_iter().collect();
        match who {
            Who::SelfCard => current(source),
            Who::It => current(own.it),
            Who::Targets(group) => self
                .valid_targets(own.context, *group)
                .into_iter()
                .filter_map(|c| match c {
                    Chosen::Card(card) => Some(card),
                    Chosen::Player(_) => None,
                })
                .collect(),
            Who::Zone(filter) => self
                .filtered(filter, own.context.player, source.map(|c| c.id))
                .into_iter()
                .map(|c| self.at(c))
                .collect(),
            Who::Player(_) => Vec::new(),
        }
    }

    pub(super) fn amount(&self, amount: &Amount, own: SelfEffect) -> i64 {
        let players = |side| self.side(side, own.context.player).into_iter();
        let length = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        let each =
            |list: &[Amount]| -> Vec<i64> { list.iter().map(|a| self.amount(a, own)).collect() };
        clamp(match amount {
            Amount::Int(n) => *n,
            Amount::Turn => i64::from(self.turn),
            Amount::Value(value, side) => players(*side)
                .map(|p| self.players[p.0].values[value])
                .sum(),
            Amount::CardsIn(zone, side) => players(*side)
                .map(|p| length(self.players[p.0].zones[zone].len()))
                .sum(),
            Amount::Count(who) => length(self.cards_of(who, own).len()),
            Amount::CardValue(value, who) => self
                .cards_of(who, own)
                .into_iter()
                .filter_map(|c| self.card_value(c.id, value))
                .sum(),
            Amount::Marks(mark, who) => self
                .cards_of(who, own)
                .into_iter()
                .filter_map(|c| self.card(c.id).marks.get(mark))
                .sum(),
            Amount::Subtract(ab) => self.amount(&ab.0, own) - self.amount(&ab.1, own),
            Amount::Add(list) => each(list).into_iter().fold(0, |a, b| clamp(a + b)),
            // 範囲の端どうしを掛けても、i64 に収まる
            Amount::Multiply(list) => each(list).into_iter().fold(1, |a, b| clamp(a * b)),
            Amount::Max(list) => each(list).into_iter().max().unwrap_or(0),
            Amount::Min(list) => each(list).into_iter().min().unwrap_or(0),
        })
    }

    /// 枚数や回数。0 より小さければ 0 として扱う（spec 4.20）。
    fn count(&self, amount: &Amount, own: SelfEffect) -> u32 {
        u32::try_from(self.amount(amount, own)).unwrap_or(0)
    }
}
