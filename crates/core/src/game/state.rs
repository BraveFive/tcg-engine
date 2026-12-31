//! カードとプレイヤーの状態、移動、誘発の検出（spec 4.3、4.8、4.9）。

use super::{Card, CardAt, Context, EffectId, Fired, Match, SelfEffect, card_id, clamp};
use crate::effect::{
    CardEvent, Change, Condition, Continuous, Filter, Gives, Side, Subject, Until, When, Who,
};
use crate::event::{CardRef, Event, Target};
use crate::ids::{CardId, PlayerId};
use crate::params;
use crate::view::CardView;
use std::collections::BTreeMap;
use std::sync::Arc;

/// カードに起きたこと。
#[derive(Clone, Copy)]
pub(super) enum Happened<'a> {
    Moved { from: Option<&'a str>, to: &'a str },
    Attacks,
    Damaged,
    Used,
}

impl Happened<'_> {
    fn matches(self, event: &CardEvent) -> bool {
        match (self, event) {
            (Self::Moved { from, to }, CardEvent::Moved { from: f, to: t }) => {
                f.as_deref().is_none_or(|f| from == Some(f)) && t.as_deref().is_none_or(|t| to == t)
            }
            (Self::Attacks, CardEvent::Attacks)
            | (Self::Damaged, CardEvent::Damaged)
            | (Self::Used, CardEvent::Used) => true,
            _ => false,
        }
    }
}

impl Match {
    /// 二人の対戦だけを受け付けるため、相手は一人に決まる（spec 4.2）。
    pub(super) fn opponent(&self, player: PlayerId) -> PlayerId {
        PlayerId((player.0 + 1) % self.definition.players)
    }

    pub(super) fn card(&self, id: CardId) -> &Card {
        &self.cards[id.0 as usize]
    }

    pub(super) fn card_mut(&mut self, id: CardId) -> &mut Card {
        &mut self.cards[id.0 as usize]
    }

    pub(super) fn at(&self, id: CardId) -> CardAt {
        let order = self.card(id).order;
        CardAt { id, order }
    }

    /// 覚えたときから、ゾーンを移っていない。
    pub(super) fn is_current(&self, card: CardAt) -> bool {
        self.at(card.id) == card
    }

    pub(super) fn card_ref(&self, id: CardId) -> CardRef {
        CardRef {
            id,
            card: self.card(id).definition.clone(),
        }
    }

    pub(super) fn card_view(&self, id: CardId) -> CardView {
        let card = self.card(id);
        let printed = &self.definition.cards[&card.definition];
        CardView {
            id,
            card: card.definition.clone(),
            owner: card.owner,
            values: printed
                .values
                .keys()
                .filter_map(|v| Some((v.clone(), self.card_value(id, v)?)))
                .collect(),
            tags: self
                .definition
                .tags
                .keys()
                .filter(|t| self.has_tag(id, t))
                .cloned()
                .collect(),
            marks: card.marks.clone(),
        }
    }

    // ------------------------------------------------------------ 条件

    /// `you` の側から見た、プレイヤーの一覧。全員なら、ターンのプレイヤーから順に並べる。
    pub(super) fn side(&self, side: Side, you: PlayerId) -> Vec<PlayerId> {
        match side {
            Side::You => vec![you],
            Side::Opponent => vec![self.opponent(you)],
            Side::All => vec![self.active, self.opponent(self.active)],
        }
    }

    /// 条件に合うカード。
    pub(super) fn filtered(
        &self,
        filter: &Filter,
        you: PlayerId,
        source: Option<CardId>,
    ) -> Vec<CardId> {
        self.side(filter.of, you)
            .into_iter()
            .flat_map(|p| &self.players[p.0].zones[&filter.zone])
            .copied()
            .filter(|&c| self.fits(filter, c, you, source))
            .collect()
    }

    pub(super) fn fits(
        &self,
        filter: &Filter,
        card: CardId,
        you: PlayerId,
        source: Option<CardId>,
    ) -> bool {
        self.fits_printed(filter, card, you, source)
            && filter.tag.as_ref().is_none_or(|t| self.has_tag(card, t))
    }

    /// タグのほかの条件。
    fn fits_printed(
        &self,
        filter: &Filter,
        id: CardId,
        you: PlayerId,
        source: Option<CardId>,
    ) -> bool {
        let card = self.card(id);
        card.zone == filter.zone
            && !card.in_use
            && self.side(filter.of, you).contains(&card.owner)
            && self.is_type(id, filter.card_type.as_ref())
            && !(filter.other && source == Some(id))
    }

    fn is_type(&self, id: CardId, card_type: Option<&String>) -> bool {
        let definition = &self.definition.cards[&self.card(id).definition];
        card_type.is_none_or(|t| *t == definition.card_type)
    }

    fn is_printed_tag(&self, id: CardId, tag: &String) -> bool {
        let definition = &self.definition.cards[&self.card(id).definition];
        definition.tags.contains(tag)
    }

    pub(super) fn has_tag(&self, id: CardId, tag: &String) -> bool {
        self.is_printed_tag(id, tag)
            || self.card(id).tags.iter().any(|(t, _)| t == tag)
            || self
                .continuous(id)
                .any(|(_, gives)| matches!(gives, Gives::Tag(t) if t == tag))
    }

    pub(super) fn condition(&self, c: &Condition, own: SelfEffect) -> bool {
        let compare = |a, b| self.amount(a, own).cmp(&self.amount(b, own));
        match c {
            Condition::AtLeast(a, b) => compare(a, b).is_ge(),
            Condition::AtMost(a, b) => compare(a, b).is_le(),
            Condition::Equal(a, b) => compare(a, b).is_eq(),
            Condition::All(list) => list.iter().all(|c| self.condition(c, own)),
            Condition::Any(list) => list.iter().any(|c| self.condition(c, own)),
            Condition::Not(c) => !self.condition(c, own),
        }
    }

    // ------------------------------------------------------------ 続く効果

    /// 場（`play_zones`）にあるカード。
    fn in_play(&self) -> impl Iterator<Item = CardId> + '_ {
        let zones = &self.definition.play_zones;
        self.players
            .iter()
            .flat_map(move |p| zones.iter().flat_map(|z| &p.zones[z]))
            .copied()
    }

    /// `id` に働いている、ほかのカードが場にある間の効果と、そのカードが場に出た順番。
    fn continuous(&self, id: CardId) -> impl Iterator<Item = (u64, &Gives)> + '_ {
        self.in_play().flat_map(move |source| {
            let card = self.card(source);
            self.definition.cards[&card.definition]
                .while_in_play
                .iter()
                .filter(move |c| self.is_affected(c, source, id))
                .map(|c| (card.order, &c.gives))
        })
    }

    fn is_affected(&self, effect: &Continuous, source: CardId, id: CardId) -> bool {
        match &effect.cards {
            Who::Zone(filter) => {
                self.fits_printed(filter, id, self.card(source).owner, Some(source))
                    // 与えられたタグまで見ると、効果どうしが互いを条件にして決まらなくなる
                    && filter.tag.as_ref().is_none_or(|t| self.is_printed_tag(id, t))
            }
            _ => source == id,
        }
    }

    /// 能力の今の値。カードがその能力を持たなければ `None`。
    ///
    /// 定義の値、置き換える効果、増減する効果の順に、同じ種類の中では先に始まったものから計算する（spec 4.9）。
    pub(super) fn card_value(&self, id: CardId, value: &str) -> Option<i64> {
        let card = self.card(id);
        let mut result = *self.definition.cards[&card.definition].values.get(value)?;
        let mut changes: Vec<(u64, Change)> = card
            .changes
            .iter()
            .filter(|c| c.value == value)
            .map(|c| (c.order, c.change))
            .collect();
        changes.extend(
            self.continuous(id)
                .filter_map(|(order, gives)| match gives {
                    Gives::Value(v, change) if v == value => Some((order, *change)),
                    _ => None,
                }),
        );
        changes.sort_by_key(|(order, change)| (matches!(change, Change::Add(_)), *order));
        for (_, change) in changes {
            result = match change {
                Change::Set(n) => n,
                Change::Add(n) => clamp(result + n),
            };
        }
        let is_health = self.definition.health.as_deref() == Some(value);
        Some(clamp(if is_health {
            result - card.damage
        } else {
            result
        }))
    }

    /// ターンの終わりまでの効果を終える。
    pub(super) fn expire(&mut self, events: &mut Vec<Event>) {
        for i in 0..self.cards.len() {
            let id = card_id(i);
            let ends = |until: Until| until == Until::EndOfTurn;
            self.card_mut(id).tags.retain(|(_, until)| !ends(*until));
            let mut values: Vec<String> = Vec::new();
            for c in self.card(id).changes.iter().filter(|c| ends(c.until)) {
                if !values.contains(&c.value) {
                    values.push(c.value.clone());
                }
            }
            let before: Vec<_> = values.iter().map(|v| self.card_value(id, v)).collect();
            self.card_mut(id).changes.retain(|c| !ends(c.until));
            for (value, before) in values.iter().zip(before) {
                self.value_changed(id, value, before, None, events);
            }
        }
    }

    /// 能力の値が `before` から変わっていれば、出来事にする。
    pub(super) fn value_changed(
        &self,
        id: CardId,
        value: &str,
        before: Option<i64>,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        if let (Some(before), Some(after)) = (before, self.card_value(id, value))
            && before != after
        {
            events.push(Event::ValueChanged {
                target: Target::Card(self.card_ref(id)),
                value: value.to_owned(),
                before,
                after,
                cause: cause.cloned(),
            });
        }
    }

    /// 場のカードの能力の値。`id` に、場にある間だけ値を変える効果があるときだけ調べる。
    fn values_around(&self, id: CardId) -> Vec<(CardAt, String, Option<i64>)> {
        let mut values: Vec<&String> = Vec::new();
        for c in &self.definition.cards[&self.card(id).definition].while_in_play {
            if let Gives::Value(value, _) = &c.gives
                && !values.contains(&value)
            {
                values.push(value);
            }
        }
        let others = self.in_play().filter(|&c| c != id);
        others
            .flat_map(|c| {
                let values = values.iter();
                values.map(move |v| (self.at(c), (*v).clone(), self.card_value(c, v)))
            })
            .collect()
    }

    // ------------------------------------------------------------ 値の変化

    pub(super) fn damage_card(
        &mut self,
        id: CardId,
        amount: i64,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        let definition = Arc::clone(&self.definition);
        let Some(health) = &definition.health else {
            return;
        };
        let before = self.card_value(id, health);
        if amount <= 0 || before.is_none() {
            return;
        }
        let card = self.card_mut(id);
        card.damage = clamp(card.damage + amount);
        self.value_changed(id, health, before, cause, events);
        self.happened(Happened::Damaged, id);
    }

    pub(super) fn heal_card(
        &mut self,
        id: CardId,
        amount: i64,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        let definition = Arc::clone(&self.definition);
        let Some(health) = &definition.health else {
            return;
        };
        let before = self.card_value(id, health);
        let card = self.card_mut(id);
        card.damage = (card.damage - amount).max(0);
        self.value_changed(id, health, before, cause, events);
    }

    /// プレイヤーの値を変える。範囲を超えた分は、範囲の端の値にする（spec 4.20）。
    pub(super) fn set_value(
        &mut self,
        player: PlayerId,
        value: &str,
        after: i64,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        let limits = &self.definition.player_values[value];
        let after = after.clamp(limits.min, limits.max);
        let before = self.players[player.0]
            .values
            .insert(value.to_owned(), after)
            .unwrap_or(after);
        if after != before {
            events.push(Event::ValueChanged {
                target: Target::Player(player),
                value: value.to_owned(),
                before,
                after,
                cause: cause.cloned(),
            });
        }
    }

    // ------------------------------------------------------------ 移動

    /// 空きがあれば `zone`、なければ代わりの行き先。どちらにも空きがなければ `None`（spec 4.3）。
    pub(super) fn destination(&self, player: PlayerId, zone: &str) -> Option<String> {
        let has_space = |zone: &str| {
            let count = self.players[player.0].zones[zone].len();
            let capacity = self.definition.zones[zone].capacity;
            capacity.is_none_or(|capacity| count < capacity)
        };
        let overflow = self.definition.zones[zone].overflow.as_deref();
        [Some(zone), overflow]
            .into_iter()
            .flatten()
            .find(|z| has_space(z))
            .map(str::to_owned)
    }

    /// カードを持ち主のゾーンに移す。空きがなければ移さず、`false` を返す（spec 4.3）。
    pub(super) fn move_card(
        &mut self,
        id: CardId,
        to: &str,
        top: bool,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) -> bool {
        let card = Some(self.card_ref(id));
        let player = self.card(id).owner;
        let from = self.card(id).zone.clone();
        let stays = from == to && !self.card(id).in_use;
        let destination = if stays {
            Some(from.clone())
        } else {
            self.destination(player, to)
        };
        let Some(to) = destination else {
            events.push(Event::MoveFailed {
                player,
                card,
                from,
                to: to.to_owned(),
            });
            return false;
        };

        let around = self.values_around(id);
        let since = self.card(id).order;
        let was_in_play = !self.card(id).in_use && self.definition.play_zones.contains(&from);
        self.remove_from_zone(id);
        self.put(id, &to, top);
        // 自分の効果で移ったカードは、同じ効果の続きでも `self` で指せる
        let at = self.at(id);
        if let Some(source) = self.context.as_mut().and_then(|c| c.source.as_mut())
            && source.id == id
            && source.order == since
        {
            *source = at;
        }
        events.push(Event::CardMoved {
            player,
            card: card.clone(),
            from: from.clone(),
            to: to.clone(),
            cause: cause.cloned(),
        });
        self.report_around(around, card.as_ref(), events);
        if was_in_play {
            self.left.push((id, since));
        }
        let from = Some(from.as_str());
        self.happened(Happened::Moved { from, to: &to }, id);
        true
    }

    fn report_around(
        &self,
        around: Vec<(CardAt, String, Option<i64>)>,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) {
        for (card, value, before) in around {
            if self.is_current(card) {
                self.value_changed(card.id, &value, before, cause, events);
            }
        }
    }

    pub(super) fn remove_from_zone(&mut self, id: CardId) {
        let Card { owner, zone, .. } = self.card(id);
        let (owner, zone) = (owner.0, zone.clone());
        if let Some(cards) = self.players[owner].zones.get_mut(&zone) {
            cards.retain(|c| *c != id);
        }
    }

    /// ゾーンに入れる。前のゾーンでの状態は消える（spec 4.3）。
    fn put(&mut self, id: CardId, zone: &str, top: bool) {
        self.clock += 1;
        let card = &mut self.cards[id.0 as usize];
        let (definition, owner) = (card.definition.clone(), card.owner);
        *card = Card::new(definition, owner, zone, self.turn, self.clock);
        if let Some(cards) = self.players[owner.0].zones.get_mut(zone) {
            cards.insert(if top { 0 } else { cards.len() }, id);
        }
    }

    /// 新しいカードを作る。作れなければ `false`（spec 4.2）。
    pub(super) fn create(
        &mut self,
        player: PlayerId,
        definition: &str,
        to: &str,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) -> bool {
        let limit = usize::try_from(params::int("P-003")).unwrap_or_default();
        let destination = self.destination(player, to);
        let Some(to) = destination.filter(|_| self.cards.len() < limit) else {
            return false;
        };
        let id = card_id(self.cards.len());
        self.cards
            .push(Card::new(definition.to_owned(), player, &to, 0, 0));
        let around = self.values_around(id);
        self.put(id, &to, false);
        let card = Some(self.card_ref(id));
        events.push(Event::CardCreated {
            player,
            card: card.clone(),
            to: to.clone(),
            cause: cause.cloned(),
        });
        self.report_around(around, card.as_ref(), events);
        self.happened(
            Happened::Moved {
                from: None,
                to: &to,
            },
            id,
        );
        true
    }

    // ------------------------------------------------------------ 誘発

    /// カードに起きたことで誘発する効果を集める。
    pub(super) fn happened(&mut self, event: Happened, id: CardId) {
        let definition = Arc::clone(&self.definition);
        let mut sources: Vec<(CardId, u64)> =
            self.in_play().map(|c| (c, self.card(c).order)).collect();
        // 同時に場を離れたカードは、互いが離れたことでも誘発する
        if let Happened::Moved {
            from: Some(from), ..
        } = event
            && definition.play_zones.iter().any(|z| z == from)
        {
            let left = self.left.iter().filter(|(c, _)| {
                // 場の中で移ったカードは、すでに入っている
                !sources.iter().any(|(s, _)| s == c)
            });
            let left: Vec<_> = left.copied().collect();
            sources.extend(left);
        }
        for (source, since) in sources {
            let owner = self.card(source).owner;
            let triggers = &definition.cards[&self.card(source).definition].triggers;
            for (i, trigger) in triggers.iter().enumerate() {
                let When::Card {
                    event: wanted,
                    who,
                    of,
                    card_type,
                    tag,
                } = &trigger.when
                else {
                    continue;
                };
                let is_subject = match who {
                    Subject::SelfCard => source == id,
                    Subject::Others => source != id,
                    Subject::Any => true,
                };
                if is_subject
                    && event.matches(wanted)
                    && self.side(*of, owner).contains(&self.card(id).owner)
                    && self.is_type(id, card_type.as_ref())
                    && tag.as_ref().is_none_or(|t| self.has_tag(id, t))
                {
                    self.fire(source, since, i, Some(self.at(id)));
                }
            }
        }
    }

    pub(super) fn phase_happened(&mut self, phase: &str, is_start: bool) {
        let definition = Arc::clone(&self.definition);
        for source in self.in_play().collect::<Vec<_>>() {
            let card = self.card(source);
            let (owner, since) = (card.owner, card.order);
            let triggers = &definition.cards[&card.definition].triggers;
            for (i, trigger) in triggers.iter().enumerate() {
                if let When::Phase {
                    phase: p,
                    start,
                    of,
                } = &trigger.when
                    && p == phase
                    && *start == is_start
                    && self.side(*of, owner).contains(&self.active)
                {
                    self.fire(source, since, i, None);
                }
            }
        }
    }

    fn fire(&mut self, source: CardId, since: u64, trigger: usize, it: Option<CardAt>) {
        let card = self.card(source);
        let effect = EffectId {
            card: card.definition.clone(),
            trigger: Some(trigger),
        };
        let context = Context {
            source: Some(self.at(source)),
            it,
            effect: Some(effect),
            ..Context::new(card.owner)
        };
        self.fired.push(Fired { since, context });
    }

    // ------------------------------------------------------------ 使っている途中のカード

    /// 使ったカードを、処理が終わるまでゾーンの外に出す。
    pub(super) fn take_in_use(&mut self, id: CardId) {
        self.remove_from_zone(id);
        self.card_mut(id).in_use = true;
    }

    /// 処理が終わっても行き先のなかったカードを、元のゾーンに戻す。
    pub(super) fn end_context(&mut self) {
        let Some(source) = self.context.take().and_then(|c| c.source) else {
            return;
        };
        let card = self.card_mut(source.id);
        if card.in_use {
            card.in_use = false;
            let (owner, zone) = (card.owner, card.zone.clone());
            if let Some(cards) = self.players[owner.0].zones.get_mut(&zone) {
                cards.push(source.id);
            }
        }
    }
}

impl Card {
    pub(super) fn new(
        definition: String,
        owner: PlayerId,
        zone: &str,
        entered: u32,
        order: u64,
    ) -> Self {
        Self {
            definition,
            owner,
            zone: zone.to_owned(),
            entered,
            order,
            in_use: false,
            attacks: 0,
            damage: 0,
            changes: Vec::new(),
            tags: Vec::new(),
            marks: BTreeMap::new(),
        }
    }
}
