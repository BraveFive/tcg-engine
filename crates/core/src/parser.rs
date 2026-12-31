//! ルール定義とカード定義の JSON を、[`Definition`] に読み替える。書き方は `definition` と `effect` にある。

use crate::definition::{
    AttackRule, CardAction, CardDef, Check, Definition, Phase, PlayerValue, SetupPlayers,
    Visibility, Zone, amount_range, number_range,
};
use crate::effect::{
    Amount, BlockId, CardEvent, Change, Condition, Continuous, Effect, Filter, Gives, Mode, Op,
    Side, Subject, TargetRule, Trigger, Until, When, Who,
};
use crate::error::IssueKind;
use crate::params;
use crate::read::{Issues, Node, Object};
use std::collections::BTreeMap;

/// 定義を読む間に使う、名前の一覧と、読んだ処理。
pub(crate) struct Parser<'a> {
    issues: &'a Issues,
    blocks: Vec<Vec<Op>>,
    player_values: Vec<String>,
    card_values: Vec<String>,
    card_types: Vec<String>,
    zones: Vec<String>,
    phases: Vec<String>,
    tags: Vec<String>,
    marks: Vec<String>,
    cards: Vec<String>,
}

impl<'a> Parser<'a> {
    /// 効果で作るカードの検査に使うため、カードの ID を先に読んでおく。
    pub(crate) fn new(issues: &'a Issues, cards: &Node) -> Self {
        Self {
            issues,
            blocks: Vec::new(),
            player_values: Vec::new(),
            card_values: Vec::new(),
            card_types: Vec::new(),
            zones: Vec::new(),
            phases: Vec::new(),
            tags: Vec::new(),
            marks: Vec::new(),
            cards: cards.ids("cards"),
        }
    }

    pub(crate) fn definition(mut self, rules: &Node, cards: &Node) -> Definition {
        let mut d = self.rules(rules);
        d.cards = self.cards(cards, &d);
        d.blocks = self.blocks;
        d
    }

    fn rules(&mut self, root: &Node) -> Definition {
        let o = root.object();
        // 参照の検査に使うため、名前の一覧を先に読む
        self.card_types = o.req("card_types").strings();
        self.card_values = o.req("card_values").strings();
        self.player_values = o.req("player_values").keys();
        self.zones = o.req("zones").keys();
        self.phases = root.ids("phases");
        let names = |id| {
            o.opt(id)
                .map(|n: Node| n.entries(display_name))
                .unwrap_or_default()
        };
        let (tags, marks) = (names("tags"), names("marks"));
        self.tags = tags.keys().cloned().collect();
        self.marks = marks.keys().cloned().collect();
        let action_ids = o.opt("actions").map(|n| n.keys()).unwrap_or_default();

        let players = params::int("P-002");
        let health = o.opt("health").map(|n| n.one_of(&self.card_values));
        let attack = o.opt("attack").map(|n| self.attack(&n));
        if health.is_none() && attack.as_ref().is_some_and(|a| a.target_zone.is_some()) {
            self.issues.add("rules.health", IssueKind::Missing);
        }
        let phases: Vec<Phase> = o
            .req("phases")
            .list()
            .iter()
            .map(|n| self.phase(n, &action_ids, attack.is_some()))
            .collect();
        for (i, p) in phases.iter().enumerate() {
            if phases[..i].iter().any(|q| q.id == p.id) {
                let value = p.id.clone();
                self.issues.add(
                    &format!("rules.phases[{i}].id"),
                    IssueKind::Duplicate { value },
                );
            }
        }
        // 行動を選ぶフェーズが一つもないと、対戦が自動で進み続ける
        if !phases.iter().any(Phase::is_interactive) {
            self.issues.add("rules.phases", IssueKind::Empty);
        }
        let checks: Vec<Check> = o
            .req("checks")
            .list()
            .iter()
            .map(|n| self.check(n))
            .collect();
        if !checks.iter().any(|c| !matches!(c, Check::MoveCards { .. })) {
            self.issues.add("rules.checks", IssueKind::Empty);
        }

        let d = Definition {
            id: o.req("id").string(),
            name: o.req("name").string(),
            players: usize::try_from(o.req("players").int((players, players))).unwrap_or_default(),
            health,
            player_health: o
                .opt("player_health")
                .map(|n| n.one_of(&self.player_values)),
            tags,
            marks,
            player_values: o.req("player_values").entries(player_value),
            zones: o.req("zones").entries(|n| self.zone(n)),
            deck_zone: o.req("deck_zone").one_of(&self.zones),
            play_zones: o
                .opt("play_zones")
                .map(|n| n.list().iter().map(|n| n.one_of(&self.zones)).collect())
                .unwrap_or_default(),
            setup: o
                .opt("setup")
                .map(|n| n.list().iter().map(|n| self.setup(n)).collect())
                .unwrap_or_default(),
            phases,
            actions: o
                .opt("actions")
                .map(|n| n.entries(|n| self.action(n)))
                .unwrap_or_default(),
            attack,
            checks,
            cards: BTreeMap::new(),
            card_types: self.card_types.clone(),
            card_values: self.card_values.clone(),
            blocks: Vec::new(),
        };
        o.no_other_fields();
        d
    }

    fn setup(&mut self, n: &Node) -> (SetupPlayers, BlockId) {
        let o = n.object();
        let players = match o.req("players").choice(&["all", "first", "second"]) {
            "first" => SetupPlayers::First,
            "second" => SetupPlayers::Second,
            _ => SetupPlayers::All,
        };
        let block = self.block(Some(o.req("do")), Scope::default());
        o.no_other_fields();
        (players, block)
    }

    fn phase(&mut self, n: &Node, action_ids: &[String], has_attack: bool) -> Phase {
        let o = n.object();
        let attack = o.opt("attack").is_some_and(|n| n.bool());
        if attack && !has_attack {
            self.issues.add("rules.attack", IssueKind::Missing);
        }
        let p = Phase {
            id: o.req("id").string(),
            name: o.req("name").string(),
            end_name: o.opt("end_name").map(|n| n.string()),
            actions: o
                .opt("actions")
                .map(|n| n.list().iter().map(|n| n.one_of(action_ids)).collect())
                .unwrap_or_default(),
            attack,
            on_start: self.block(o.opt("on_start"), Scope::default()),
            on_end: self.block(o.opt("on_end"), Scope::default()),
        };
        o.no_other_fields();
        p
    }

    fn action(&mut self, n: &Node) -> CardAction {
        let o = n.object();
        let scope = Scope {
            card: true,
            action: true,
            ..Scope::default()
        };
        let block = self.block(Some(o.req("do")), scope);
        let ops = &self.blocks[block];
        let a = CardAction {
            name: o.req("name").string(),
            from: o.req("from").one_of(&self.zones),
            card_type: o.opt("card_type").map(|n| n.one_of(&self.card_types)),
            pay_cost: o.opt("pay_cost").is_some_and(|n| n.bool()),
            card_effect: ops.contains(&Op::CardEffect),
            moves_to: ops.iter().find_map(|op| match op {
                Op::MoveSelf { to } => Some(to.clone()),
                _ => None,
            }),
            block,
        };
        o.no_other_fields();
        a
    }

    fn attack(&self, n: &Node) -> AttackRule {
        let o = n.object();
        let (_, max) = amount_range();
        let a = AttackRule {
            zone: o.req("zone").one_of(&self.zones),
            power: o.req("power").one_of(&self.card_values),
            target_zone: o.opt("target_zone").map(|n| n.one_of(&self.zones)),
            target_player: o
                .opt("target_player")
                .map(|n| n.one_of(&self.player_values)),
            mutual: o.req("damage").choice(&["mutual", "attacker"]) == "mutual",
            per_turn: u32::try_from(o.req("per_turn").int((1, max))).unwrap_or_default(),
            wait_a_turn: o.req("wait_a_turn").bool(),
            guard: o.opt("guard").map(|n| n.one_of(&self.tags)),
            haste: o.opt("haste").map(|n| n.one_of(&self.tags)),
        };
        o.no_other_fields();
        a
    }

    fn check(&self, n: &Node) -> Check {
        let o = n.object();
        let c = match o
            .req("check")
            .choice(&["move_cards", "lose", "lose_on_failed_draw"])
        {
            "move_cards" => Check::MoveCards {
                zone: o.req("zone").one_of(&self.zones),
                value: o.req("value").one_of(&self.card_values),
                at_most: o.req("at_most").int(number_range()),
                to: o.req("to").one_of(&self.zones),
            },
            "lose" => Check::Lose {
                value: o.req("value").one_of(&self.player_values),
                at_most: o.req("at_most").int(number_range()),
                id: o.req("id").string(),
                name: o.req("name").string(),
            },
            _ => Check::LoseOnFailedDraw {
                id: o.req("id").string(),
                name: o.req("name").string(),
            },
        };
        o.no_other_fields();
        c
    }

    fn zone(&self, n: &Node) -> Zone {
        let o = n.object();
        let z = Zone {
            name: o.req("name").string(),
            visible_to: match o.req("visible_to").choice(&["all", "owner", "none"]) {
                "all" => Visibility::All,
                "owner" => Visibility::Owner,
                _ => Visibility::None,
            },
            capacity: o
                .opt("capacity")
                .and_then(|n| usize::try_from(n.int((1, params::int("P-003")))).ok()),
            overflow: o.opt("overflow").map(|n| n.one_of(&self.zones)),
        };
        o.no_other_fields();
        z
    }

    // ------------------------------------------------------------ カード

    fn cards(&mut self, root: &Node, d: &Definition) -> BTreeMap<String, CardDef> {
        let o = root.object();
        let mut cards = BTreeMap::new();
        for n in o.req("cards").list() {
            let c = n.object();
            let id = c.req("id");
            let numbers = |name, known: &[String], range| {
                c.opt(name)
                    .map(|n| {
                        n.check_keys(known);
                        n.entries(|n| n.int(range))
                    })
                    .unwrap_or_default()
            };
            let list = |name| c.opt(name).map(|n| n.list()).unwrap_or_default();
            let card = CardDef {
                id: id.string(),
                name: c.req("name").string(),
                card_type: c.req("type").one_of(&self.card_types),
                text: c.opt("text").map(|n| n.string()).unwrap_or_default(),
                cost: numbers("cost", &self.player_values, amount_range()),
                values: numbers("values", &self.card_values, number_range()),
                tags: list("tags").iter().map(|n| n.one_of(&self.tags)).collect(),
                on_use: c.opt("on_use").map(|n| self.on_use(&n)),
                triggers: list("triggers").iter().map(|n| self.trigger(n)).collect(),
                while_in_play: list("while_in_play")
                    .iter()
                    .map(|n| self.continuous(n))
                    .collect(),
            };
            c.no_other_fields();
            // 書いても働かない効果は、書き忘れとして報告する
            if d.play_zones.is_empty()
                && !(card.triggers.is_empty() && card.while_in_play.is_empty())
            {
                self.issues.add("rules.play_zones", IssueKind::Missing);
            }
            if card.on_use.is_some() && !d.actions.values().any(|a| a.card_effect) {
                self.issues.add("rules.actions", IssueKind::Missing);
            }
            if let Some(old) = cards.insert(card.id.clone(), card) {
                id.issue(IssueKind::Duplicate { value: old.id });
            }
        }
        o.no_other_fields();
        cards
    }

    fn on_use(&mut self, n: &Node) -> Effect {
        let o = n.object();
        let effect = self.effect(&o, false);
        o.no_other_fields();
        effect
    }

    /// `modes` か、`targets` と `do`。
    fn effect(&mut self, o: &Object, it: bool) -> Effect {
        let Some(modes) = o.opt("modes") else {
            return Effect {
                modes: vec![self.mode(o, String::new(), it)],
                choose_mode: false,
            };
        };
        let list = modes.list();
        if list.is_empty() {
            modes.issue(IssueKind::Empty);
        }
        let modes = list
            .iter()
            .map(|n| {
                let o = n.object();
                let mode = self.mode(&o, o.req("name").string(), it);
                o.no_other_fields();
                mode
            })
            .collect();
        Effect {
            modes,
            choose_mode: true,
        }
    }

    fn mode(&mut self, o: &Object, name: String, it: bool) -> Mode {
        let targets: Vec<TargetRule> = o
            .opt("targets")
            .map(|n| n.list().iter().map(|n| self.target_rule(n)).collect())
            .unwrap_or_default();
        let scope = Scope {
            card: true,
            targets: targets.len(),
            it,
            action: false,
        };
        Mode {
            name,
            targets,
            block: self.block(Some(o.req("do")), scope),
        }
    }

    fn target_rule(&self, n: &Node) -> TargetRule {
        let o = n.object();
        let count = o
            .opt("count")
            .map_or(1, |n| n.int((0, params::int("P-045"))));
        let rule = TargetRule {
            cards: o.opt("cards").map(|n| self.filter(&n, true)),
            players: o
                .opt("players")
                .map(|n| side(n.choice(&["you", "opponent", "all"]))),
            count: usize::try_from(count).unwrap_or_default(),
            up_to: o.opt("up_to").is_some_and(|n| n.bool()),
        };
        if rule.cards.is_none() && rule.players.is_none() {
            n.issue(IssueKind::Empty);
        }
        o.no_other_fields();
        rule
    }

    fn trigger(&mut self, n: &Node) -> Trigger {
        let o = n.object();
        let when = o.req("when").choice(&[
            "moved",
            "attacks",
            "damaged",
            "used",
            "phase_start",
            "phase_end",
        ]);
        let of = |default| {
            o.opt("of")
                .map_or(default, |n| side(n.choice(&["you", "opponent", "all"])))
        };
        let zone = |name| o.opt(name).map(|n| n.one_of(&self.zones));
        let is_phase = matches!(when, "phase_start" | "phase_end");
        let when = if is_phase {
            When::Phase {
                phase: o.req("phase").one_of(&self.phases),
                start: when == "phase_start",
                of: of(Side::You),
            }
        } else {
            When::Card {
                event: match when {
                    "attacks" => CardEvent::Attacks,
                    "damaged" => CardEvent::Damaged,
                    "used" => CardEvent::Used,
                    _ => CardEvent::Moved {
                        from: zone("from"),
                        to: zone("to"),
                    },
                },
                who: match o
                    .opt("who")
                    .map_or("self", |n| n.choice(&["self", "others", "any"]))
                {
                    "others" => Subject::Others,
                    "any" => Subject::Any,
                    _ => Subject::SelfCard,
                },
                of: of(Side::All),
                card_type: o.opt("type").map(|n| n.one_of(&self.card_types)),
                tag: o.opt("tag").map(|n| n.one_of(&self.tags)),
            }
        };
        let effect = self.effect(&o, !is_phase);
        o.no_other_fields();
        Trigger { when, effect }
    }

    fn continuous(&self, n: &Node) -> Continuous {
        let o = n.object();
        let scope = Scope {
            card: true,
            ..Scope::default()
        };
        let c = Continuous {
            cards: self.who(&o.req("cards"), scope, Kind::Cards),
            gives: if let Some(n) = o.opt("tag") {
                Gives::Tag(n.one_of(&self.tags))
            } else {
                Gives::Value(
                    o.req("value").one_of(&self.card_values),
                    match o.opt("set") {
                        Some(n) => Change::Set(n.int(number_range())),
                        None => Change::Add(o.req("add").int(number_range())),
                    },
                )
            },
        };
        o.no_other_fields();
        c
    }

    // ------------------------------------------------------------ 処理

    /// 処理の一覧を読み、番号を返す。省略されていれば空の一覧にする。
    fn block(&mut self, n: Option<Node>, scope: Scope) -> BlockId {
        let ops = n
            .map(|n| n.list().iter().map(|n| self.op(n, scope)).collect())
            .unwrap_or_default();
        self.blocks.push(ops);
        self.blocks.len() - 1
    }

    #[allow(clippy::too_many_lines)] // 処理の種類ごとに一つずつ並べた、一覧のため
    fn op(&mut self, n: &Node, scope: Scope) -> Op {
        let o = n.object();
        let mut names = OPS.to_vec();
        if scope.action {
            names.extend(["move_self", "card_effect"]);
        }
        let name = o.req("op").choice(&names);
        // 内側の処理。使ったカードの移動などは、一番外側だけで書ける
        let inner = Scope {
            action: false,
            ..scope
        };
        let each = Scope { it: true, ..inner };
        let block = match name {
            "if" => Some(self.block(Some(o.req("then")), inner)),
            "repeat" => Some(self.block(Some(o.req("do")), inner)),
            "for_each" | "choose" | "random" => Some(self.block(Some(o.req("do")), each)),
            _ => None,
        }
        .unwrap_or_default();
        let otherwise = match name {
            "if" => self.block(o.opt("else"), inner),
            _ => 0,
        };

        let zone = |name| o.req(name).one_of(&self.zones);
        let amount = |name| self.amount(&o.req(name), scope);
        let cards = || self.who(&o.req("cards"), scope, Kind::Cards);
        let player = || {
            o.opt("player").map_or(Who::Player(Side::You), |n| {
                self.who(&n, scope, Kind::Players)
            })
        };
        let flag = |name| o.opt(name).is_some_and(|n| n.bool());
        let player_value = || o.req("value").one_of(&self.player_values);
        let until = || match o.req("until").choice(&["end_of_turn", "leaves"]) {
            "end_of_turn" => Until::EndOfTurn,
            _ => Until::Leaves,
        };
        let at_top = |name, default| {
            o.opt(name)
                .map_or(default, |n| n.choice(&["top", "bottom"]))
                == "top"
        };
        let op = match name {
            "add" => Op::Add {
                player: player(),
                value: player_value(),
                amount: amount("amount"),
            },
            "set" => Op::Set {
                player: player(),
                value: player_value(),
                amount: amount("amount"),
            },
            "draw" => Op::Draw {
                player: player(),
                from: zone("from"),
                to: zone("to"),
                count: amount("count"),
            },
            "shuffle" => Op::Shuffle {
                player: player(),
                zone: zone("zone"),
            },
            "ready" => Op::Ready {
                player: player(),
                zone: zone("zone"),
            },
            "choose_and_move" => Op::ChooseAndMove {
                player: player(),
                from: zone("from"),
                to: zone("to"),
                count: amount("count"),
            },
            "look_and_move" => Op::LookAndMove {
                player: player(),
                from: zone("from"),
                look: amount("look"),
                to: zone("to"),
                count: amount("count"),
                up_to: flag("up_to"),
                rest_to_bottom: !at_top("rest", "top"),
            },
            "move_self" => Op::MoveSelf { to: zone("to") },
            "card_effect" => Op::CardEffect,
            "move" => Op::Move {
                cards: cards(),
                to: zone("to"),
                top: at_top("position", "bottom"),
            },
            "reveal" => Op::Reveal { cards: cards() },
            "create" => Op::Create {
                player: player(),
                card: o.req("card").one_of(&self.cards),
                to: zone("to"),
                count: o
                    .opt("count")
                    .map_or(Amount::Int(1), |n| self.amount(&n, scope)),
            },
            "damage" | "heal" => {
                let to = self.who(&o.req("to"), scope, Kind::Both);
                let amount = amount("amount");
                if name == "heal" {
                    Op::Heal { to, amount }
                } else {
                    Op::Damage { to, amount }
                }
            }
            "modify" => Op::Modify {
                cards: cards(),
                value: o.req("value").one_of(&self.card_values),
                change: match o.opt("set") {
                    Some(n) => (Change::Set(()), self.amount(&n, scope)),
                    None => (Change::Add(()), amount("add")),
                },
                until: until(),
            },
            "grant" => Op::Grant {
                cards: cards(),
                tag: o.req("tag").one_of(&self.tags),
                until: until(),
            },
            "mark" => Op::Mark {
                cards: cards(),
                mark: o.req("mark").one_of(&self.marks),
                amount: amount("amount"),
            },
            "extra_turn" => Op::ExtraTurn { player: player() },
            "skip_phase" => Op::SkipPhase {
                player: player(),
                phase: o.req("phase").one_of(&self.phases),
            },
            "end_turn" => Op::EndTurn,
            "end_match" => Op::EndMatch {
                winner: match o.req("winner").choice(&["you", "opponent", "none"]) {
                    "you" => Some(Side::You),
                    "opponent" => Some(Side::Opponent),
                    _ => None,
                },
                id: o.req("id").string(),
                name: o.req("name").string(),
            },
            "if" => Op::If {
                condition: self.condition(&o.req("condition"), scope),
                then: block,
                otherwise,
            },
            "repeat" => Op::Repeat {
                count: amount("count"),
                block,
            },
            "for_each" => Op::ForEach {
                cards: cards(),
                block,
            },
            "choose" => Op::Choose {
                player: player(),
                cards: cards(),
                count: amount("count"),
                up_to: flag("up_to"),
                block,
            },
            "random" => Op::Random {
                cards: cards(),
                count: amount("count"),
                block,
            },
            // 知らない名前。誤りは報告してあり、ほかの項目は確かめようがない
            _ => return Op::EndTurn,
        };
        o.no_other_fields();
        op
    }

    /// ゾーンの中のカードの条件。`other` は、比べるカードがあるところだけで書ける。
    fn filter(&self, n: &Node, has_card: bool) -> Filter {
        let o = n.object();
        let other = o.opt("other");
        if let Some(n) = other.as_ref().filter(|_| !has_card) {
            n.issue(IssueKind::UnknownField);
        }
        let f = Filter {
            zone: o.req("zone").one_of(&self.zones),
            of: o
                .opt("of")
                .map_or(Side::All, |n| side(n.choice(&["you", "opponent", "all"]))),
            card_type: o.opt("type").map(|n| n.one_of(&self.card_types)),
            tag: o.opt("tag").map(|n| n.one_of(&self.tags)),
            other: other.is_some_and(|n| n.bool()),
        };
        o.no_other_fields();
        f
    }

    fn who(&self, n: &Node, scope: Scope, kind: Kind) -> Who {
        if n.is_object() {
            let o = n.object();
            if let Some(target) = o.opt("targets") {
                let last = i64::try_from(scope.targets).unwrap_or(i64::MAX) - 1;
                if last < 0 {
                    target.issue(IssueKind::UnknownField);
                    return Who::Targets(None);
                }
                let index = target.int((0, last));
                o.no_other_fields();
                return Who::Targets(Some(usize::try_from(index).unwrap_or_default()));
            }
            if kind != Kind::Players {
                return Who::Zone(self.filter(n, scope.card));
            }
        }
        let mut choices = Vec::new();
        match kind {
            Kind::Cards => {}
            Kind::Players => choices.extend(["you", "opponent", "all"]),
            Kind::Both => choices.extend(["you", "opponent", "all_players"]),
        }
        if scope.card && kind != Kind::Players {
            choices.push("self");
        }
        if scope.it && kind != Kind::Players {
            choices.push("it");
        }
        if scope.targets > 0 {
            choices.push("targets");
        }
        match n.choice(&choices) {
            "self" => Who::SelfCard,
            "it" => Who::It,
            "targets" => Who::Targets(None),
            name => Who::Player(side(name)),
        }
    }

    fn amount(&self, n: &Node, scope: Scope) -> Amount {
        if n.is("turn") {
            return Amount::Turn;
        }
        if !n.is_object() {
            return Amount::Int(n.int(number_range()));
        }
        let o = n.object();
        let of = || {
            o.opt("of")
                .map_or(Side::You, |n| side(n.choice(&["you", "opponent", "all"])))
        };
        let cards = |name| self.who(&o.req(name), scope, Kind::Cards);
        let list = |n: &Node| {
            let list: Vec<Amount> = n.list().iter().map(|n| self.amount(n, scope)).collect();
            if list.is_empty() {
                n.issue(IssueKind::Empty);
            }
            list
        };
        let amount = if let Some(n) = o.opt("value") {
            Amount::Value(n.one_of(&self.player_values), of())
        } else if let Some(n) = o.opt("cards_in") {
            Amount::CardsIn(n.one_of(&self.zones), of())
        } else if o.opt("count").is_some() {
            Amount::Count(cards("count"))
        } else if let Some(n) = o.opt("card_value") {
            Amount::CardValue(n.one_of(&self.card_values), cards("cards"))
        } else if let Some(n) = o.opt("marks") {
            Amount::Marks(n.one_of(&self.marks), cards("cards"))
        } else if let Some(n) = o.opt("add") {
            Amount::Add(list(&n))
        } else if let Some(n) = o.opt("multiply") {
            Amount::Multiply(list(&n))
        } else if let Some(n) = o.opt("max") {
            Amount::Max(list(&n))
        } else if let Some(n) = o.opt("min") {
            Amount::Min(list(&n))
        } else {
            Amount::Subtract(Box::new(self.pair(&o.req("subtract"), n, scope)))
        };
        o.no_other_fields();
        amount
    }

    /// 二つの数。数が違えば、`parent` の誤りとして報告する。
    fn pair(&self, n: &Node, parent: &Node, scope: Scope) -> (Amount, Amount) {
        match n.list().as_slice() {
            [a, b] => (self.amount(a, scope), self.amount(b, scope)),
            items => {
                if n.is_list() {
                    parent.issue(IssueKind::OutOfRange {
                        value: i64::try_from(items.len()).unwrap_or(i64::MAX),
                        min: 2,
                        max: 2,
                    });
                }
                (Amount::Int(0), Amount::Int(0))
            }
        }
    }

    fn condition(&self, n: &Node, scope: Scope) -> Condition {
        let o = n.object();
        let list = |m: &Node| m.list().iter().map(|m| self.condition(m, scope)).collect();
        let c = if let Some(m) = o.opt("at_least") {
            let (a, b) = self.pair(&m, n, scope);
            Condition::AtLeast(a, b)
        } else if let Some(m) = o.opt("at_most") {
            let (a, b) = self.pair(&m, n, scope);
            Condition::AtMost(a, b)
        } else if let Some(m) = o.opt("equal") {
            let (a, b) = self.pair(&m, n, scope);
            Condition::Equal(a, b)
        } else if let Some(m) = o.opt("all") {
            Condition::All(list(&m))
        } else if let Some(m) = o.opt("any") {
            Condition::Any(list(&m))
        } else if let Some(m) = o.opt("not") {
            Condition::Not(Box::new(self.condition(&m, scope)))
        } else {
            if n.is_object() {
                n.issue(IssueKind::Empty);
            }
            Condition::All(Vec::new())
        };
        o.no_other_fields();
        c
    }
}

/// どこにでも書ける処理。
const OPS: [&str; 24] = [
    "add",
    "set",
    "draw",
    "shuffle",
    "ready",
    "choose_and_move",
    "look_and_move",
    "move",
    "reveal",
    "create",
    "damage",
    "heal",
    "modify",
    "grant",
    "mark",
    "extra_turn",
    "skip_phase",
    "end_turn",
    "end_match",
    "if",
    "repeat",
    "for_each",
    "choose",
    "random",
];

/// 処理を書く場所で、指せるもの。
#[derive(Clone, Copy, Default)]
struct Scope {
    /// 効果を持つカードか、使ったカード（`self`）がある。
    card: bool,
    /// `targets` の項目の数。
    targets: usize,
    /// `it` がある。
    it: bool,
    /// 行動の処理の、一番外側。
    action: bool,
}

/// 指定できるもの。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Cards,
    Players,
    Both,
}

fn side(name: &str) -> Side {
    match name {
        "you" => Side::You,
        "opponent" => Side::Opponent,
        _ => Side::All,
    }
}

fn display_name(n: &Node) -> String {
    let o = n.object();
    let name = o.req("name").string();
    o.no_other_fields();
    name
}

fn player_value(n: &Node) -> PlayerValue {
    let o = n.object();
    let range = number_range();
    let min = o.opt("min").map_or(range.0, |n| n.int(range));
    let max = o.opt("max").map_or(range.1, |n| n.int(range));
    let v = PlayerValue {
        name: o.req("name").string(),
        initial: o.req("initial").int((min, max)),
        min,
        max,
    };
    o.no_other_fields();
    v
}
