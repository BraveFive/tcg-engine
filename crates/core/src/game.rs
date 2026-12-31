//! 対戦の進行。
//!
//! 行うことを `tasks` に積み、末尾から一つずつ行う。判断が必要になると止まり、行動を渡されると続きを行う。

mod choose;
mod ops;
mod state;

use self::choose::{Choice, Selecting};
use self::state::Happened;
use crate::action::Action;
use crate::definition::{Check, Deck, Definition, SetupPlayers, Visibility};
use crate::effect::{BlockId, Change, Until};
use crate::error::{Error, Reason};
use crate::event::{CardRef, Event, Target};
use crate::ids::{CardId, PlayerId};
use crate::params;
use crate::rng::Rng;
use crate::view::{EffectView, EndReason, MatchResult, MatchView, PlayerView, ZoneView};
use std::collections::{BTreeMap, VecDeque};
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
    /// 追加のターンを除いて、最後にターンを行ったプレイヤー。
    regular: PlayerId,
    /// これから行う追加のターン。末尾から行う。
    extra_turns: Vec<PlayerId>,
    /// 飛ばすフェーズ。
    skips: Vec<(PlayerId, String)>,
    /// 残りのフェーズを飛ばして、ターンを終える。
    ending: bool,
    phase: usize,
    /// これから行う処理。末尾から行う。空で選択待ちでもなければ、行動を待っている。
    tasks: Vec<Task>,
    choice: Option<Choice>,
    /// いま行っている処理。
    context: Option<Context>,
    /// 誘発したが、まだ対象を選んでいない効果。
    fired: Vec<Fired>,
    /// 対象を選び終えて、行うのを待っている誘発。先頭から行う。
    waiting: VecDeque<Context>,
    /// いまの処理で場を離れたカードと、場に出た順番。
    left: Vec<(CardId, u64)>,
    /// カードがゾーンに入るか、効果が始まるたびに増える番号。
    clock: u64,
    result: Option<MatchResult>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Card {
    definition: String,
    owner: PlayerId,
    zone: String,
    /// 今のゾーンに入ったターン。
    entered: u32,
    /// 今のゾーンに入った順番。移ると変わるため、同じカードがまだそこにあるかの確認にも使う。
    order: u64,
    /// 使っている途中で、どのゾーンにもない。`zone` は元のゾーン。
    in_use: bool,
    attacks: u32,
    damage: i64,
    changes: Vec<Applied>,
    tags: Vec<(String, Until)>,
    marks: BTreeMap<String, i64>,
}

/// カードにかかっている、期間のある効果。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Applied {
    order: u64,
    value: String,
    change: Change,
    until: Until,
}

/// あるゾーンにある間のカード。一度移ると、同じゾーンに戻っても別のものとして扱う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CardAt {
    id: CardId,
    order: u64,
}

/// 選んだ対象。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    Player(PlayerId),
    Card(CardAt),
}

/// カード定義の中の効果。
#[derive(Debug, Clone, PartialEq, Eq)]
struct EffectId {
    card: String,
    /// `triggers` の何番目か。空なら `on_use`。
    trigger: Option<usize>,
}

/// 処理を行うときの、指定の基準になるもの。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Context {
    /// 処理の `you`。
    player: PlayerId,
    /// 処理の `self`。
    source: Option<CardAt>,
    /// 使ったカードで、処理の中で移るもの。
    moves_source: bool,
    /// 誘発のきっかけになったカード。
    it: Option<CardAt>,
    effect: Option<EffectId>,
    mode: Option<usize>,
    /// 効果の `targets` の項目ごとの、選んだ対象。
    targets: Vec<Vec<Chosen>>,
}

impl Context {
    fn new(player: PlayerId) -> Self {
        Self {
            player,
            source: None,
            moves_source: false,
            it: None,
            effect: None,
            mode: None,
            targets: Vec::new(),
        }
    }
}

/// 処理の中の指定を読むときの基準。
#[derive(Clone, Copy)]
struct SelfEffect<'a> {
    context: &'a Context,
    it: Option<CardAt>,
}

/// 誘発した効果と、そのカードが場に出た順番。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fired {
    since: u64,
    context: Context,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Player {
    values: BTreeMap<String, i64>,
    zones: BTreeMap<String, Vec<CardId>>,
    failed_draw: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Task {
    /// 処理を始める。終わったら `EndContext` に続く。
    Start(Context, BlockId),
    /// 処理の一覧の `at` 番目から行う。
    Block {
        block: BlockId,
        at: usize,
        it: Option<CardAt>,
    },
    EndContext,
    Ask(Choice),
    /// 誘発した効果の対象を、先頭から順に選ぶ。
    SelectTargets(VecDeque<Context>),
    /// 状態の確認（spec 4.11）をしてから、待っている誘発がなくなるまで行う（spec 4.8）。
    Settle,
    StartTurn(PlayerId),
    StartPhase(usize),
    /// 開始時の処理の後。行動を選ばないフェーズなら、終える。
    EnterPhase,
    EndPhase,
    NextPhase,
    EndTurn,
    NextTurn,
}

impl Match {
    /// 対戦を作り、最初に判断する場面まで進める。そこまでの出来事も返す。
    ///
    /// # Errors
    /// デッキの数・カード・設定に誤りがあるとき。開始手順が、処理の上限を超えたとき。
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
            regular: first,
            extra_turns: Vec::new(),
            skips: Vec::new(),
            ending: false,
            phase: 0,
            tasks: Vec::new(),
            choice: None,
            context: None,
            fired: Vec::new(),
            waiting: VecDeque::new(),
            left: Vec::new(),
            clock: 0,
            result: None,
            definition,
        };
        for (i, deck) in decks.iter().enumerate() {
            game.add_player(PlayerId(i), deck);
        }

        // 末尾から行うため、逆の順に積む
        let second = game.opponent(first);
        let mut tasks = vec![Task::StartTurn(first), Task::Settle];
        for (who, block) in game.definition.setup.iter().rev() {
            let players: &[PlayerId] = match who {
                SetupPlayers::All => &[second, first],
                SetupPlayers::First => &[first],
                SetupPlayers::Second => &[second],
            };
            tasks.extend(
                players
                    .iter()
                    .map(|&p| Task::Start(Context::new(p), *block)),
            );
        }
        game.tasks = tasks;

        let mut events = vec![Event::MatchStarted { first }];
        game.run(&mut events)?;
        Ok((game, events))
    }

    fn add_player(&mut self, id: PlayerId, deck: &Deck) {
        let d = &self.definition;
        let start = self.cards.len();
        self.cards.extend(
            deck.cards
                .iter()
                .map(|card| Card::new(card.clone(), id, &d.deck_zone, 0, 0)),
        );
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
            Some(choice) => self.choosing_player(choice),
            None => self.active,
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

    fn attack_targets(&self) -> Vec<Action> {
        let Some(rule) = &self.definition.attack else {
            return Vec::new();
        };
        let player = self.opponent(self.active);
        let zone = rule.target_zone.iter();
        let cards: Vec<CardId> = zone
            .flat_map(|zone| self.players[player.0].zones[zone].clone())
            .collect();
        let choose = |card| Action::ChooseCard { card };
        let guards = cards.iter().copied().filter(|&c| {
            let guard = rule.guard.as_ref();
            guard.is_some_and(|tag| self.has_tag(c, tag))
        });
        let mut targets: Vec<Action> = guards.map(choose).collect();
        if targets.is_empty() {
            if rule.target_player.is_some() {
                targets.push(Action::ChoosePlayer { player });
            }
            targets.extend(cards.into_iter().map(choose));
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
            | Action::ChooseMode { .. }
            | Action::Done
            | Action::Cancel => Err(Reason::NoChoicePending),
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
        if let Some(to) = &action.moves_to
            && self.destination(self.active, to).is_none()
        {
            return Err(Reason::ZoneFull { zone: to.clone() });
        }
        if !self.is_effect_available(&self.use_context(id, card)) {
            return Err(Reason::NoTarget);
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
        let has_haste = || rule.haste.as_ref().is_some_and(|t| self.has_tag(card, t));
        if rule.wait_a_turn && attacker.entered == self.turn && !has_haste() {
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
    /// 選べない行動のときと、処理の上限を超えたとき（spec 4.8）。状態と乱数は変わらない。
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

        let before = self.clone();
        let mut events = Vec::new();
        match action {
            Action::Concede => {
                let winner = Some(self.opponent(player));
                self.finish(winner, EndReason::Concede { player }, &mut events);
            }
            Action::EndPhase => self.tasks.push(Task::EndPhase),
            Action::Attack { card } => {
                let attacker = self.at(*card);
                self.choice = Some(Choice::Attack { attacker });
            }
            Action::Cancel => self.choice = None,
            Action::UseCard { action, card } => {
                let selecting = Selecting {
                    action: Some(action.clone()),
                    context: self.use_context(action, *card),
                    group: 0,
                };
                self.ask(Choice::Effect(selecting), &mut events);
            }
            Action::ChooseCard { .. }
            | Action::ChoosePlayer { .. }
            | Action::ChooseMode { .. }
            | Action::Done => self.choose(action, &mut events),
        }
        if let Err(error) = self.run(&mut events) {
            *self = before;
            return Err(error);
        }
        Ok(events)
    }

    /// カードを使うときの、まだ何も選んでいない状態。
    fn use_context(&self, action: &str, card: CardId) -> Context {
        let action = &self.definition.actions[action];
        let definition = &self.card(card).definition;
        Context {
            source: Some(self.at(card)),
            moves_source: action.moves_to.is_some(),
            effect: action.card_effect.then(|| EffectId {
                card: definition.clone(),
                trigger: None,
            }),
            ..Context::new(self.active)
        }
    }

    /// 対象などを選び終えたカードを使う。
    fn use_selected(&mut self, id: &str, context: Context, events: &mut Vec<Event>) {
        let definition = Arc::clone(&self.definition);
        let action = &definition.actions[id];
        let player = context.player;
        let Some(CardAt { id: card, .. }) = context.source else {
            return;
        };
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
        self.happened(Happened::Used, card);
        if context.moves_source {
            self.take_in_use(card);
        }
        self.tasks.push(Task::Settle);
        self.tasks.push(Task::Start(context, action.block));
    }

    /// 攻撃と戦闘（spec 4.10）。
    fn attack(&mut self, attacker: CardId, target: &Action, events: &mut Vec<Event>) {
        let definition = Arc::clone(&self.definition);
        let Some(rule) = &definition.attack else {
            return;
        };
        self.left.clear();
        self.card_mut(attacker).attacks += 1;
        let player = self.active;
        let attacker_ref = self.card_ref(attacker);
        let power = self.card_value(attacker, &rule.power).unwrap_or(0);
        let attacked = |target| Event::Attacked {
            player,
            attacker: attacker_ref.clone(),
            target,
        };
        self.happened(Happened::Attacks, attacker);
        match target {
            Action::ChooseCard { card } => {
                let target_ref = self.card_ref(*card);
                // 互いに同時に与えるため、減らす前の攻撃力を読んでおく
                let counter = self.card_value(*card, &rule.power).unwrap_or(0);
                events.push(attacked(Target::Card(target_ref.clone())));
                self.damage_card(*card, power, Some(&attacker_ref), events);
                if rule.mutual {
                    self.damage_card(attacker, counter, Some(&target_ref), events);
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
        self.tasks.push(Task::Settle);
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
            choice: self.choice_view(viewer),
            effects: self
                .context
                .iter()
                .chain(&self.waiting)
                .filter_map(|c| {
                    Some(EffectView {
                        player: c.player,
                        card: self.card_view(c.source?.id),
                    })
                })
                .collect(),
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
            if let Event::CardCreated {
                player: owner,
                card,
                to,
                ..
            } = event
                && !self.can_see(player, *owner, to)
            {
                *card = None;
            }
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
    fn run(&mut self, events: &mut Vec<Event>) -> Result<(), Error> {
        let limit = params::int("P-005");
        let mut steps = 0;
        // 処理の上限を超えたときに知らせる、最近の処理のカード
        let mut recent = VecDeque::new();
        while self.choice.is_none() && self.result.is_none() {
            let Some(task) = self.tasks.pop() else {
                if !self.ending {
                    break;
                }
                self.tasks.push(Task::EndTurn);
                continue;
            };
            if matches!(
                task,
                Task::Start(..) | Task::Block { .. } | Task::StartTurn(_)
            ) {
                steps += 1;
                if let Task::Start(
                    Context {
                        source: Some(c), ..
                    },
                    _,
                ) = &task
                {
                    recent.push_back(*c);
                    if recent.len() > RECENT_CARDS {
                        recent.pop_front();
                    }
                }
                if steps > limit {
                    return Err(self.processing_limit(limit, &recent));
                }
            }
            self.run_task(task, events);
        }
        Ok(())
    }

    fn processing_limit(&self, limit: i64, recent: &VecDeque<CardAt>) -> Error {
        let mut cards: Vec<CardRef> = Vec::new();
        for c in recent {
            if !cards.iter().any(|r| r.id == c.id) {
                cards.push(self.card_ref(c.id));
            }
        }
        Error::ProcessingLimit { limit, cards }
    }

    fn run_task(&mut self, task: Task, events: &mut Vec<Event>) {
        match task {
            Task::Start(context, block) => {
                self.tasks.push(Task::EndContext);
                self.tasks.push(block_task(block, context.it));
                self.context = Some(context);
            }
            Task::Block { block, at, it } => self.run_block(block, at, it, events),
            Task::EndContext => self.end_context(),
            Task::Ask(choice) => self.ask(choice, events),
            Task::SelectTargets(mut fired) => {
                if let Some(context) = fired.pop_front() {
                    self.tasks.push(Task::SelectTargets(fired));
                    if self.is_effect_available(&context) {
                        let selecting = Selecting {
                            action: None,
                            context,
                            group: 0,
                        };
                        self.ask(Choice::Effect(selecting), events);
                    }
                }
            }
            Task::Settle => self.settle(events),
            Task::StartTurn(player) => {
                self.turn += 1;
                self.active = player;
                let turn = self.turn;
                events.push(Event::TurnStarted { turn, player });
                self.tasks.push(Task::StartPhase(0));
            }
            Task::StartPhase(phase) => self.start_phase(phase, events),
            Task::EnterPhase => {
                if !self.definition.phases[self.phase].is_interactive() {
                    self.tasks.push(Task::EndPhase);
                }
            }
            Task::EndPhase => {
                let phase = &self.definition.phases[self.phase];
                let (id, on_end) = (phase.id.clone(), phase.on_end);
                self.left.clear();
                self.phase_happened(&id, false);
                self.tasks.push(Task::NextPhase);
                self.tasks.push(Task::Settle);
                self.tasks
                    .push(Task::Start(Context::new(self.active), on_end));
            }
            Task::NextPhase => {
                let next = self.phase + 1;
                let is_last = next >= self.definition.phases.len();
                self.tasks.push(if is_last || self.ending {
                    Task::EndTurn
                } else {
                    Task::StartPhase(next)
                });
            }
            Task::EndTurn => {
                self.tasks.clear();
                self.expire(events);
                self.tasks.push(Task::NextTurn);
                self.tasks.push(Task::Settle);
            }
            Task::NextTurn => {
                self.ending = false;
                let next = self.extra_turns.pop().unwrap_or_else(|| {
                    self.regular = self.opponent(self.regular);
                    self.regular
                });
                self.tasks.push(Task::StartTurn(next));
            }
        }
    }

    fn start_phase(&mut self, index: usize, events: &mut Vec<Event>) {
        self.phase = index;
        let player = self.active;
        let definition = &self.definition.phases[index];
        let (on_start, phase) = (definition.on_start, definition.id.clone());
        let skip = self
            .skips
            .iter()
            .position(|(p, id)| *p == player && *id == phase);
        if let Some(skip) = skip {
            self.skips.remove(skip);
            events.push(Event::PhaseSkipped { player, phase });
            self.tasks.push(Task::NextPhase);
            return;
        }
        self.left.clear();
        self.phase_happened(&phase, true);
        events.push(Event::PhaseStarted { player, phase });
        self.tasks.push(Task::EnterPhase);
        self.tasks.push(Task::Settle);
        self.tasks.push(Task::Start(Context::new(player), on_start));
    }

    fn settle(&mut self, events: &mut Vec<Event>) {
        self.run_checks(events);
        if self.result.is_some() {
            return;
        }
        if !self.fired.is_empty() {
            // ターンのプレイヤーのものを先に、その中では先に場に出たカードのものを先に行う
            let mut fired = std::mem::take(&mut self.fired);
            fired.sort_by_key(|f| (f.context.player != self.active, f.since));
            let fired = fired.into_iter().map(|f| f.context).collect();
            self.tasks.push(Task::Settle);
            self.tasks.push(Task::SelectTargets(fired));
        } else if let Some(context) = self.waiting.pop_front() {
            self.tasks.push(Task::Settle);
            if self.lost_all_targets(&context) {
                self.targets_lost(&context, events);
            } else if let (Some(mode), Some(source)) = (self.mode(&context), context.source) {
                events.push(Event::Triggered {
                    player: context.player,
                    card: self.card_ref(source.id),
                });
                self.tasks.push(Task::Start(context.clone(), mode.block));
            }
        }
    }

    fn targets_lost(&self, context: &Context, events: &mut Vec<Event>) {
        if let Some(source) = context.source {
            events.push(Event::TargetsLost {
                player: context.player,
                card: self.card_ref(source.id),
            });
        }
    }

    /// 状態の確認。当てはまるものがなくなるまで繰り返す（spec 4.11）。
    fn run_checks(&mut self, events: &mut Vec<Event>) {
        let definition = Arc::clone(&self.definition);
        loop {
            self.left.clear();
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
                moved |= self.move_card(card, to, false, None, events);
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
        self.waiting.clear();
        self.fired.clear();
        self.choice = None;
        self.end_context();
        self.result = Some(result.clone());
        events.push(Event::MatchEnded { result });
    }
}

/// 処理の上限を超えたときに、いくつ前までの処理のカードを知らせるか。
const RECENT_CARDS: usize = 100;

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

fn block_task(block: BlockId, it: Option<CardAt>) -> Task {
    Task::Block { block, at: 0, it }
}

fn card_id(index: usize) -> CardId {
    // カードの枚数は P-003 までなので、必ず収まる
    CardId(u32::try_from(index).unwrap_or(u32::MAX))
}

fn clamp(value: i64) -> i64 {
    value.clamp(params::int("P-040"), params::int("P-041"))
}
