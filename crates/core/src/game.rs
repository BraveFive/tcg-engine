//! 対戦の進行。

use crate::action::Action;
use crate::definition::{Check, Deck, Definition, SetupPlayers, Visibility};
use crate::effect::{Amount, BlockId, Op};
use crate::error::{Error, Reason};
use crate::event::{CardRef, Event, Target};
use crate::ids::{CardId, PlayerId};
use crate::params;
use crate::rng::Rng;
use crate::view::{CardView, ChoiceView, EndReason, MatchResult, MatchView, PlayerView, ZoneView};
use std::collections::BTreeMap;
use std::sync::Arc;

/// 対戦の設定（spec 4.2）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatchConfig {
    /// 乱数の種。
    pub seed: u64,
    /// 先攻。空なら乱数で決める。
    pub first: Option<PlayerId>,
}

/// 一つの対戦。`clone` で写しを作れる（spec 4.13）。`==` は、乱数の状態まで含めて比べる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    definition: Arc<Definition>,
    rng: Rng,
    /// 添え字は [`CardId`]。
    cards: Vec<Card>,
    players: Vec<Player>,
    /// 始まる前は 0。
    turn: u32,
    active: PlayerId,
    phase: usize,
    /// これから行う処理。末尾から行う。空で選択待ちでもなければ、行動を待っている。
    tasks: Vec<Task>,
    choice: Option<Choice>,
    result: Option<MatchResult>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Card {
    definition: String,
    owner: PlayerId,
    zone: String,
    /// 今のゾーンに入ったターン。
    entered: u32,
    attacks: u32,
    damage: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Player {
    values: BTreeMap<String, i64>,
    zones: BTreeMap<String, Vec<CardId>>,
    failed_draw: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Task {
    /// 処理の一覧の `at` 番目から行う。
    Block {
        block: BlockId,
        at: usize,
        player: PlayerId,
        card: Option<CardId>,
    },
    /// 状態の確認（spec 4.11）。
    Check,
    StartTurn(PlayerId),
    StartPhase(usize),
    /// 開始時の処理の後。行動を選ばないフェーズなら、終える。
    EnterPhase,
    EndPhase,
    NextPhase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    Attack {
        attacker: CardId,
    },
    Move {
        player: PlayerId,
        from: String,
        to: String,
        remaining: u32,
    },
}

impl Match {
    /// 対戦を作り、最初に判断する場面まで進める。そこまでの出来事も返す。
    ///
    /// # Errors
    /// デッキの数・カード・設定に誤りがあるとき。
    pub fn new(
        definition: Arc<Definition>,
        decks: &[Deck],
        config: &MatchConfig,
    ) -> Result<(Self, Vec<Event>), Error> {
        check_settings(&definition, decks, config)?;
        let mut rng = Rng::new(config.seed);
        let first = config
            .first
            .unwrap_or_else(|| PlayerId(rng.below(definition.players)));

        let mut game = Self {
            rng,
            cards: Vec::new(),
            players: Vec::new(),
            turn: 0,
            active: first,
            phase: 0,
            tasks: Vec::new(),
            choice: None,
            result: None,
            definition,
        };
        for (i, deck) in decks.iter().enumerate() {
            game.add_player(PlayerId(i), deck);
        }

        // 末尾から行うため、逆の順に積む
        let second = game.opponent(first);
        let mut tasks = vec![Task::StartTurn(first), Task::Check];
        for (who, block) in game.definition.setup.iter().rev() {
            let players: &[PlayerId] = match who {
                SetupPlayers::All => &[second, first],
                SetupPlayers::First => &[first],
                SetupPlayers::Second => &[second],
            };
            tasks.extend(players.iter().map(|&p| block_task(*block, p, None)));
        }
        game.tasks = tasks;

        let mut events = vec![Event::MatchStarted { first }];
        game.run(&mut events);
        Ok((game, events))
    }

    fn add_player(&mut self, id: PlayerId, deck: &Deck) {
        let d = &self.definition;
        let start = self.cards.len();
        self.cards.extend(deck.cards.iter().map(|card| Card {
            definition: card.clone(),
            owner: id,
            zone: d.deck_zone.clone(),
            entered: 0,
            attacks: 0,
            damage: 0,
        }));
        let mut zones: BTreeMap<String, Vec<CardId>> =
            d.zones.keys().map(|z| (z.clone(), Vec::new())).collect();
        zones.insert(
            d.deck_zone.clone(),
            (start..self.cards.len()).map(card_id).collect(),
        );
        self.players.push(Player {
            values: d
                .player_values
                .iter()
                .map(|(id, v)| (id.clone(), v.initial))
                .collect(),
            zones,
            failed_draw: false,
        });
    }

    /// この対戦の定義。
    #[must_use]
    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    /// 今のターン。両者のターンを合わせて 1 から数える。
    #[must_use]
    pub fn turn(&self) -> u32 {
        self.turn
    }

    /// いま判断するプレイヤー。対戦が終わっていれば `None`。
    #[must_use]
    pub fn decision_player(&self) -> Option<PlayerId> {
        if self.result.is_some() {
            return None;
        }
        Some(match &self.choice {
            Some(Choice::Move { player, .. }) => *player,
            _ => self.active,
        })
    }

    /// いま判断するプレイヤーが選べる行動のすべて。対戦が終わっていれば空。
    #[must_use]
    pub fn actions(&self) -> Vec<Action> {
        if self.result.is_some() {
            return Vec::new();
        }
        let mut actions = match &self.choice {
            Some(choice) => self.options(choice),
            None => {
                let mut all = self.use_card_candidates();
                all.extend(self.attack_candidates());
                all.retain(|a| self.check_action(a).is_ok());
                all.push(Action::EndPhase);
                all
            }
        };
        actions.push(Action::Concede);
        actions
    }

    fn use_card_candidates(&self) -> Vec<Action> {
        let d = &self.definition;
        let mut all = Vec::new();
        for id in &d.phases[self.phase].actions {
            for &card in &self.players[self.active.0].zones[&d.actions[id].from] {
                let action = id.clone();
                all.push(Action::UseCard { action, card });
            }
        }
        all
    }

    fn attack_candidates(&self) -> Vec<Action> {
        let cards = self.definition.attack.iter();
        cards
            .flat_map(|rule| &self.players[self.active.0].zones[&rule.zone])
            .map(|&card| Action::Attack { card })
            .collect()
    }

    /// 選択待ちの選択肢。
    fn options(&self, choice: &Choice) -> Vec<Action> {
        match choice {
            Choice::Attack { .. } => {
                let mut options = self.attack_targets();
                options.push(Action::Cancel);
                options
            }
            Choice::Move { player, from, .. } => self.players[player.0].zones[from]
                .iter()
                .map(|&card| Action::ChooseCard { card })
                .collect(),
        }
    }

    fn attack_targets(&self) -> Vec<Action> {
        let Some(rule) = &self.definition.attack else {
            return Vec::new();
        };
        let player = self.opponent(self.active);
        let mut targets = Vec::new();
        if rule.target_player.is_some() {
            targets.push(Action::ChoosePlayer { player });
        }
        if let Some(zone) = &rule.target_zone {
            let cards = &self.players[player.0].zones[zone];
            targets.extend(cards.iter().map(|&card| Action::ChooseCard { card }));
        }
        targets
    }

    /// 選べない行動なら、その理由を返す。
    fn check_action(&self, action: &Action) -> Result<(), Reason> {
        if let Some(choice) = &self.choice {
            return match action {
                Action::Concede => Ok(()),
                _ if self.options(choice).contains(action) => Ok(()),
                Action::UseCard { .. } | Action::Attack { .. } | Action::EndPhase => {
                    Err(Reason::ChoicePending)
                }
                _ => Err(Reason::NotAnOption),
            };
        }
        match action {
            Action::Concede | Action::EndPhase => Ok(()),
            Action::UseCard { action, card } => self.check_use_card(action, *card),
            Action::Attack { card } => self.check_attack(*card),
            Action::ChooseCard { .. }
            | Action::ChoosePlayer { .. }
            | Action::Cancel
            | Action::Done
            | Action::ChooseMode { .. } => Err(Reason::NoChoicePending),
        }
    }

    fn check_use_card(&self, id: &str, card: CardId) -> Result<(), Reason> {
        let d = &self.definition;
        if !d.phases[self.phase].actions.iter().any(|a| a == id) {
            return Err(Reason::WrongPhase);
        }
        let action = &d.actions[id];
        let player = &self.players[self.active.0];
        if !player.zones[&action.from].contains(&card) {
            return Err(Reason::WrongCard);
        }
        let definition = &d.cards[&self.card(card).definition];
        if action
            .card_type
            .as_ref()
            .is_some_and(|t| *t != definition.card_type)
        {
            return Err(Reason::WrongCard);
        }
        if action.pay_cost {
            for (value, &required) in &definition.cost {
                let available = player.values[value];
                if available < required {
                    return Err(Reason::NotEnough {
                        value: value.clone(),
                        required,
                        available,
                    });
                }
            }
        }
        for op in &d.blocks[action.block] {
            if let Op::MoveSelf { to } = op
                && !self.has_space(self.active, to)
            {
                return Err(Reason::ZoneFull { zone: to.clone() });
            }
        }
        Ok(())
    }

    fn check_attack(&self, card: CardId) -> Result<(), Reason> {
        let d = &self.definition;
        let rule = match &d.attack {
            Some(rule) if d.phases[self.phase].attack => rule,
            _ => return Err(Reason::WrongPhase),
        };
        if !self.players[self.active.0].zones[&rule.zone].contains(&card) {
            return Err(Reason::WrongCard);
        }
        let attacker = self.card(card);
        if rule.wait_a_turn && attacker.entered == self.turn {
            return Err(Reason::JustEntered);
        }
        if attacker.attacks >= rule.per_turn {
            return Err(Reason::AlreadyAttacked);
        }
        if self.attack_targets().is_empty() {
            return Err(Reason::NoTarget);
        }
        Ok(())
    }

    /// 行動を行い、起きた出来事を起きた順に返す。
    ///
    /// # Errors
    /// 選べない行動のとき。状態と乱数は変わらない。
    pub fn apply(&mut self, player: PlayerId, action: &Action) -> Result<Vec<Event>, Error> {
        let Some(decision_player) = self.decision_player() else {
            return Err(Error::MatchOver { player });
        };
        if player != decision_player {
            return Err(Error::NotYourDecision {
                player,
                decision_player,
            });
        }
        if let Err(reason) = self.check_action(action) {
            let card = match action {
                Action::UseCard { card, .. }
                | Action::Attack { card }
                | Action::ChooseCard { card } => Some(*card),
                _ => None,
            };
            return Err(Error::ActionNotAvailable {
                player,
                card,
                reason,
            });
        }

        let mut events = Vec::new();
        match action {
            Action::Concede => {
                let winner = Some(self.opponent(player));
                self.finish(winner, EndReason::Concede { player }, &mut events);
            }
            Action::EndPhase => self.tasks.push(Task::EndPhase),
            Action::Attack { card } => self.choice = Some(Choice::Attack { attacker: *card }),
            Action::Cancel => self.choice = None,
            Action::UseCard { action, card } => self.use_card(player, action, *card, &mut events),
            Action::ChooseCard { .. }
            | Action::ChoosePlayer { .. }
            | Action::Done
            | Action::ChooseMode { .. } => {
                self.choose(action, &mut events);
            }
        }
        self.run(&mut events);
        Ok(events)
    }

    fn use_card(&mut self, player: PlayerId, id: &str, card: CardId, events: &mut Vec<Event>) {
        let definition = Arc::clone(&self.definition);
        let action = &definition.actions[id];
        let card_ref = self.card_ref(card);
        events.push(Event::CardUsed {
            player,
            action: id.to_owned(),
            card: card_ref.clone(),
        });
        if action.pay_cost {
            for (value, amount) in &definition.cards[&card_ref.card].cost {
                let after = self.players[player.0].values[value] - amount;
                self.set_value(player, value, after, Some(&card_ref), events);
            }
        }
        self.tasks.push(Task::Check);
        self.tasks
            .push(block_task(action.block, player, Some(card)));
    }

    /// 選択待ちに答える。`action` は選択肢にあることを確かめてある。
    fn choose(&mut self, action: &Action, events: &mut Vec<Event>) {
        match self.choice.take() {
            Some(Choice::Attack { attacker }) => self.attack(attacker, action, events),
            Some(Choice::Move {
                player,
                from,
                to,
                remaining,
            }) => {
                if let Action::ChooseCard { card } = action {
                    self.move_card(*card, &to, None, events);
                }
                self.ask_move(player, from, to, remaining - 1);
            }
            None => {}
        }
    }

    /// 一枚ずつ選んで移す。選ぶものが残っていなければ何もしない。
    fn ask_move(&mut self, player: PlayerId, from: String, to: String, remaining: u32) {
        if remaining > 0 && !self.players[player.0].zones[&from].is_empty() {
            self.choice = Some(Choice::Move {
                player,
                from,
                to,
                remaining,
            });
        }
    }

    /// 攻撃と戦闘（spec 4.10）。
    fn attack(&mut self, attacker: CardId, target: &Action, events: &mut Vec<Event>) {
        let definition = Arc::clone(&self.definition);
        let Some(rule) = &definition.attack else {
            return;
        };
        self.cards[attacker.0 as usize].attacks += 1;
        let player = self.active;
        let attacker_ref = self.card_ref(attacker);
        let power = self.card_value(attacker, &rule.power).unwrap_or(0);
        let attacked = |target| Event::Attacked {
            player,
            attacker: attacker_ref.clone(),
            target,
        };
        match target {
            Action::ChooseCard { card } => {
                let target_ref = self.card_ref(*card);
                // 互いに同時に与えるため、減らす前の攻撃力を読んでおく
                let counter = self.card_value(*card, &rule.power).unwrap_or(0);
                events.push(attacked(Target::Card(target_ref.clone())));
                self.damage_card(*card, power, &attacker_ref, events);
                if rule.mutual {
                    self.damage_card(attacker, counter, &target_ref, events);
                }
            }
            Action::ChoosePlayer { player: target } => {
                events.push(attacked(Target::Player(*target)));
                if let Some(value) = &rule.target_player {
                    let after = self.players[target.0].values[value] - power.max(0);
                    self.set_value(*target, value, after, Some(&attacker_ref), events);
                }
            }
            _ => {}
        }
        self.tasks.push(Task::Check);
    }

    /// 対戦の結果。終わっていなければ `None`。
    #[must_use]
    pub fn result(&self) -> Option<&MatchResult> {
        self.result.as_ref()
    }

    /// 状態のすべて（非公開のゾーンの中身を含む）。
    #[must_use]
    pub fn state(&self) -> MatchView {
        self.make_view(None)
    }

    /// そのプレイヤーに見える状態。
    #[must_use]
    pub fn view(&self, player: PlayerId) -> MatchView {
        self.make_view(Some(player))
    }

    fn make_view(&self, viewer: Option<PlayerId>) -> MatchView {
        let zone_view = |owner: PlayerId, zone: &str, cards: &[CardId]| ZoneView {
            count: cards.len(),
            cards: viewer
                .is_none_or(|v| self.can_see(v, owner, zone))
                .then(|| cards.iter().map(|&c| self.card_view(c)).collect()),
        };
        MatchView {
            turn: self.turn,
            active_player: self.active,
            phase: self.definition.phases[self.phase].id.clone(),
            decision_player: self.decision_player(),
            choice: self.choice.as_ref().map(|c| match c {
                Choice::Attack { attacker } => ChoiceView::AttackTarget {
                    attacker: *attacker,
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
            }),
            effects: Vec::new(),
            players: (0..self.players.len())
                .map(PlayerId)
                .map(|id| PlayerView {
                    id,
                    values: self.players[id.0].values.clone(),
                    zones: self.players[id.0]
                        .zones
                        .iter()
                        .map(|(zone, cards)| (zone.clone(), zone_view(id, zone, cards)))
                        .collect(),
                })
                .collect(),
            result: self.result.clone(),
        }
    }

    /// 出来事を、そのプレイヤーに見える内容に絞る（spec 4.12）。
    #[must_use]
    pub fn visible_events(&self, events: &[Event], player: PlayerId) -> Vec<Event> {
        let mut events = events.to_vec();
        for event in &mut events {
            if let Event::CardMoved {
                player: owner,
                card,
                from,
                to,
                ..
            }
            | Event::MoveFailed {
                player: owner,
                card,
                from,
                to,
            } = event
                && !self.can_see(player, *owner, from)
                && !self.can_see(player, *owner, to)
            {
                *card = None;
            }
        }
        events
    }

    fn can_see(&self, viewer: PlayerId, owner: PlayerId, zone: &str) -> bool {
        match self.definition.zones[zone].visible_to {
            Visibility::All => true,
            Visibility::Owner => viewer == owner,
            Visibility::None => false,
        }
    }

    // ------------------------------------------------------------ 進行

    /// 判断が必要になるか、対戦が終わるまで、処理を進める。
    fn run(&mut self, events: &mut Vec<Event>) {
        while self.choice.is_none()
            && let Some(task) = self.tasks.pop()
        {
            match task {
                Task::Block {
                    block,
                    at,
                    player,
                    card,
                } => self.run_block(block, at, player, card, events),
                Task::Check => self.run_checks(events),
                Task::StartTurn(player) => {
                    self.turn += 1;
                    self.active = player;
                    let turn = self.turn;
                    events.push(Event::TurnStarted { turn, player });
                    self.tasks.push(Task::StartPhase(0));
                }
                Task::StartPhase(phase) => {
                    self.phase = phase;
                    let player = self.active;
                    let definition = &self.definition.phases[phase];
                    let on_start = definition.on_start;
                    let phase = definition.id.clone();
                    events.push(Event::PhaseStarted { player, phase });
                    self.tasks.push(Task::EnterPhase);
                    self.tasks.push(Task::Check);
                    self.tasks.push(block_task(on_start, player, None));
                }
                Task::EnterPhase => {
                    if !self.definition.phases[self.phase].is_interactive() {
                        self.tasks.push(Task::EndPhase);
                    }
                }
                Task::EndPhase => {
                    let on_end = self.definition.phases[self.phase].on_end;
                    self.tasks.push(Task::NextPhase);
                    self.tasks.push(Task::Check);
                    self.tasks.push(block_task(on_end, self.active, None));
                }
                Task::NextPhase => {
                    let next = self.phase + 1;
                    self.tasks.push(if next < self.definition.phases.len() {
                        Task::StartPhase(next)
                    } else {
                        Task::StartTurn(self.opponent(self.active))
                    });
                }
            }
        }
    }

    fn run_block(
        &mut self,
        block: BlockId,
        at: usize,
        player: PlayerId,
        card: Option<CardId>,
        events: &mut Vec<Event>,
    ) {
        let definition = Arc::clone(&self.definition);
        let Some(op) = definition.blocks[block].get(at) else {
            return;
        };
        self.tasks.push(Task::Block {
            block,
            at: at + 1,
            player,
            card,
        });
        let cause = card.map(|c| self.card_ref(c));
        match op {
            Op::Add { value, amount, .. } => {
                let before = self.players[player.0].values[value];
                let after = before.saturating_add(self.amount(amount, player));
                self.set_value(player, value, after, cause.as_ref(), events);
            }
            Op::Set { value, amount, .. } => {
                let after = self.amount(amount, player);
                self.set_value(player, value, after, cause.as_ref(), events);
            }
            Op::Draw {
                from, to, count, ..
            } => {
                let count = self.count(count, player);
                self.draw(player, from, to, count, cause.as_ref(), events);
            }
            Op::Shuffle { zone, .. } => {
                if let Some(cards) = self.players[player.0].zones.get_mut(zone) {
                    self.rng.shuffle(cards);
                }
                let zone = zone.clone();
                events.push(Event::ZoneShuffled { player, zone });
            }
            Op::Ready { zone, .. } => {
                for card in &self.players[player.0].zones[zone] {
                    self.cards[card.0 as usize].attacks = 0;
                }
            }
            Op::MoveSelf { to } => {
                if let Some(card) = card {
                    self.move_card(card, to, cause.as_ref(), events);
                }
            }
            Op::ChooseAndMove {
                from, to, count, ..
            } => {
                let count = self.count(count, player);
                self.ask_move(player, from.clone(), to.clone(), count);
            }
            _ => {}
        }
    }

    /// 山札が足りなければ、引ける分だけ引く（spec 4.7）。
    fn draw(
        &mut self,
        player: PlayerId,
        from: &str,
        to: &str,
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
            if !self.move_card(card, to, cause, events) {
                return;
            }
        }
    }

    /// 状態の確認。当てはまるものがなくなるまで繰り返す（spec 4.11）。
    fn run_checks(&mut self, events: &mut Vec<Event>) {
        let definition = Arc::clone(&self.definition);
        loop {
            // 当てはまるものを先にすべて集めてから、同時に処理する
            let mut moves = Vec::new();
            let mut losers: Vec<PlayerId> = Vec::new();
            let mut reason = None;
            for check in &definition.checks {
                let mut lose = |player: usize, id: &String, name: &String| {
                    let player = PlayerId(player);
                    if !losers.contains(&player) {
                        losers.push(player);
                    }
                    reason.get_or_insert_with(|| EndReason::Rule {
                        id: id.clone(),
                        name: name.clone(),
                    });
                };
                match check {
                    Check::MoveCards {
                        zone,
                        value,
                        at_most,
                        to,
                    } => moves.extend(
                        self.players
                            .iter()
                            .flat_map(|p| &p.zones[zone])
                            .filter(|&&c| self.card_value(c, value).is_some_and(|v| v <= *at_most))
                            .map(|&c| (c, to)),
                    ),
                    Check::Lose {
                        value,
                        at_most,
                        id,
                        name,
                    } => {
                        for (i, p) in self.players.iter().enumerate() {
                            if p.values[value] <= *at_most {
                                lose(i, id, name);
                            }
                        }
                    }
                    Check::LoseOnFailedDraw { id, name } => {
                        for (i, p) in self.players.iter().enumerate() {
                            if p.failed_draw {
                                lose(i, id, name);
                            }
                        }
                    }
                }
            }
            let mut moved = false;
            for (card, to) in moves {
                moved |= self.move_card(card, to, None, events);
            }
            if let Some(reason) = reason {
                let winner = match losers.as_slice() {
                    [loser] => Some(self.opponent(*loser)),
                    _ => None,
                };
                self.finish(winner, reason, events);
                return;
            }
            if !moved {
                return;
            }
        }
    }

    fn finish(&mut self, winner: Option<PlayerId>, reason: EndReason, events: &mut Vec<Event>) {
        let result = MatchResult {
            winner,
            reason,
            turns: self.turn,
        };
        self.tasks.clear();
        self.choice = None;
        self.result = Some(result.clone());
        events.push(Event::MatchEnded { result });
    }

    // ------------------------------------------------------------ 値とカード

    /// 二人の対戦だけを受け付けるため、相手は一人に決まる（spec 4.2）。
    fn opponent(&self, player: PlayerId) -> PlayerId {
        PlayerId((player.0 + 1) % self.definition.players)
    }

    fn card(&self, id: CardId) -> &Card {
        &self.cards[id.0 as usize]
    }

    fn card_ref(&self, id: CardId) -> CardRef {
        CardRef {
            id,
            card: self.card(id).definition.clone(),
        }
    }

    fn card_view(&self, id: CardId) -> CardView {
        let card = self.card(id);
        CardView {
            id,
            card: card.definition.clone(),
            owner: card.owner,
            tags: Default::default(),
            marks: Default::default(),
            values: self.definition.cards[&card.definition]
                .values
                .keys()
                .filter_map(|v| Some((v.clone(), self.card_value(id, v)?)))
                .collect(),
        }
    }

    /// 能力の今の値。カードがその能力を持たなければ `None`。
    fn card_value(&self, id: CardId, value: &str) -> Option<i64> {
        let card = self.card(id);
        let base = *self.definition.cards[&card.definition].values.get(value)?;
        let is_health = self.definition.health.as_deref() == Some(value);
        Some(clamp(if is_health { base - card.damage } else { base }))
    }

    fn damage_card(&mut self, id: CardId, amount: i64, cause: &CardRef, events: &mut Vec<Event>) {
        let definition = Arc::clone(&self.definition);
        let Some(health) = &definition.health else {
            return;
        };
        let Some(before) = self.card_value(id, health) else {
            return;
        };
        let card = &mut self.cards[id.0 as usize];
        card.damage = clamp(card.damage + amount.max(0));
        let after = self.card_value(id, health).unwrap_or(before);
        if after != before {
            events.push(Event::ValueChanged {
                target: Target::Card(self.card_ref(id)),
                value: health.clone(),
                before,
                after,
                cause: Some(cause.clone()),
            });
        }
    }

    /// プレイヤーの値を変える。範囲を超えた分は、範囲の端の値にする（spec 4.20）。
    fn set_value(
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

    fn amount(&self, amount: &Amount, player: PlayerId) -> i64 {
        let p = &self.players[player.0];
        clamp(match amount {
            Amount::Int(n) => *n,
            Amount::Value(value, _) => p.values[value],
            Amount::CardsIn(zone, _) => i64::try_from(p.zones[zone].len()).unwrap_or(i64::MAX),
            Amount::Subtract(ab) => self.amount(&ab.0, player) - self.amount(&ab.1, player),
            _ => 0,
        })
    }

    /// 枚数。0 より小さければ 0 として扱う（spec 4.20）。
    fn count(&self, amount: &Amount, player: PlayerId) -> u32 {
        u32::try_from(self.amount(amount, player)).unwrap_or(0)
    }

    fn has_space(&self, player: PlayerId, zone: &str) -> bool {
        let count = self.players[player.0].zones[zone].len();
        self.definition.zones[zone]
            .capacity
            .is_none_or(|capacity| count < capacity)
    }

    /// カードを持ち主のゾーンに移す。空きがなければ移さず、`false` を返す（spec 4.3）。
    fn move_card(
        &mut self,
        id: CardId,
        to: &str,
        cause: Option<&CardRef>,
        events: &mut Vec<Event>,
    ) -> bool {
        let card = Some(self.card_ref(id));
        let player = self.card(id).owner;
        let from = self.card(id).zone.clone();
        let to = to.to_owned();
        if !self.has_space(player, &to) {
            events.push(Event::MoveFailed {
                player,
                card,
                from,
                to,
            });
            return false;
        }
        let zones = &mut self.players[player.0].zones;
        if let Some(cards) = zones.get_mut(&from) {
            cards.retain(|c| *c != id);
        }
        if let Some(cards) = zones.get_mut(&to) {
            cards.push(id);
        }
        let state = &mut self.cards[id.0 as usize];
        state.zone.clone_from(&to);
        state.entered = self.turn;
        state.attacks = 0;
        state.damage = 0;
        events.push(Event::CardMoved {
            player,
            card,
            from,
            to,
            cause: cause.cloned(),
        });
        true
    }
}

fn check_settings(d: &Definition, decks: &[Deck], config: &MatchConfig) -> Result<(), Error> {
    if decks.len() != d.players {
        return Err(Error::PlayerCountMismatch {
            expected: d.players,
            actual: decks.len(),
        });
    }
    let in_range = |item: &str, value: u64, max: i64| {
        let value = i64::try_from(value).unwrap_or(i64::MAX);
        if value <= max {
            return Ok(());
        }
        Err(Error::OutOfRange {
            item: item.to_owned(),
            value,
            min: 0,
            max,
        })
    };
    in_range("seed", config.seed, params::int("P-052"))?;
    if let Some(first) = config.first {
        let last = i64::try_from(d.players - 1).unwrap_or(i64::MAX);
        in_range("first", first.0 as u64, last)?;
    }
    for (i, deck) in decks.iter().enumerate() {
        if let Some(card) = deck.cards.iter().find(|c| !d.cards.contains_key(*c)) {
            return Err(Error::UnknownCard {
                player: PlayerId(i),
                card: card.clone(),
            });
        }
    }
    let actual = decks.iter().map(|deck| deck.cards.len()).sum();
    let limit = usize::try_from(params::int("P-003")).unwrap_or_default();
    if actual > limit {
        return Err(Error::TooManyCards { limit, actual });
    }
    Ok(())
}

fn block_task(block: BlockId, player: PlayerId, card: Option<CardId>) -> Task {
    Task::Block {
        block,
        at: 0,
        player,
        card,
    }
}

fn card_id(index: usize) -> CardId {
    // カードの枚数は P-003 までなので、必ず収まる
    CardId(u32::try_from(index).unwrap_or(u32::MAX))
}

fn clamp(value: i64) -> i64 {
    value.clamp(params::int("P-040"), params::int("P-041"))
}
