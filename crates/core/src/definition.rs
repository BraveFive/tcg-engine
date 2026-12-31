//! ルール定義・カード定義・デッキの読み込み（spec 4.1）。
//!
//! # ルール定義の JSON
//! 全体の例は `rules/sample-a/rules.json`。
//!
//! | 項目 | 内容 |
//! |------|------|
//! | `id`・`name` | ルールの ID と表示名 |
//! | `players` | プレイヤーの数 |
//! | `card_types`・`card_values` | カードの種類と、数値の能力の ID の一覧 |
//! | `health` | 省略可。ダメージで減る能力の ID |
//! | `player_values` | `{ID: {name, initial, min?, max?}}`。体力やマナなど |
//! | `zones` | `{ID: {name, visible_to, capacity?}}`。`visible_to` は `all`・`owner`・`none` |
//! | `deck_zone` | 対戦の開始時に、デッキのカードを並べた順に置くゾーンの ID。先頭が一番上 |
//! | `setup` | 省略可。開始手順の一覧。`{players, do}`。`players` は `all`（先攻から順に）・`first`・`second`、`do` は処理の一覧 |
//! | `phases` | フェーズの一覧。`{id, name, end_name?, on_start?, on_end?, actions?, attack?}`。`actions` と `attack` がどちらもなければ、自動で次へ進む |
//! | `actions` | 省略可。`{ID: {name, from, card_type?, pay_cost?, do}}`。`from` のゾーンのカードを使う行動 |
//! | `attack` | 省略可。`{zone, power, target_zone?, target_player?, damage, per_turn, wait_a_turn}`。`target_player` は、攻撃で減るプレイヤーの値の ID。`damage` は `mutual`（互いに与える）か `attacker`（攻撃側だけが与える） |
//! | `checks` | 状態の確認の一覧。下の表 |
//!
//! 処理（`do`・`on_start`・`on_end` に書く）は、対象のプレイヤーに対して順に行う。
//!
//! | `op` | 項目 | 内容 |
//! |------|------|------|
//! | `add`・`set` | `value`, `amount` | プレイヤーの値を増やす（負の数で減らす）・決まった値にする |
//! | `draw` | `from`, `to`, `count` | `from` の上から移す |
//! | `shuffle` | `zone` | 混ぜる |
//! | `ready` | `zone` | ゾーンのカードの、攻撃した回数を 0 に戻す |
//! | `move_self` | `to` | 使ったカードを移す（`actions` の `do` だけ） |
//! | `choose_and_move` | `from`, `to`, `count` | 一枚ずつ選んで移す |
//!
//! `amount` と `count` は、整数か、`{"value": ID}`（プレイヤーの値）・`{"cards_in": ゾーン}`（枚数）・
//! `{"subtract": [a, b]}`（引き算）で書く。
//!
//! | `check` | 項目 | 内容 |
//! |---------|------|------|
//! | `move_cards` | `zone`, `value`, `at_most`, `to` | 能力が `at_most` 以下のカードを移す |
//! | `lose` | `value`, `at_most`, `id`, `name` | 値が `at_most` 以下のプレイヤーが負ける |
//! | `lose_on_failed_draw` | `id`, `name` | カードを引けなかったプレイヤーが負ける |
//!
//! # カード定義の JSON
//! `{"cards": [{id, name, type, text?, cost?, values?}]}`。`cost` は `{プレイヤーの値の ID: 量}`、`values` は `{能力の ID: 値}`。
//!
//! # デッキの JSON
//! `{"name": 名前, "cards": [{"card": カードの ID, "count": 枚数}]}`。

use crate::error::{Error, Issue, IssueKind};
use crate::params;
use crate::read::{Issues, Node};
use serde_json::Value;
use std::collections::BTreeMap;

/// 検査を終えた、ルール定義とカード定義。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    pub id: String,
    pub name: String,
    pub players: usize,
    pub card_types: Vec<String>,
    pub card_values: Vec<String>,
    /// ダメージで減る能力。
    pub health: Option<String>,
    pub player_values: BTreeMap<String, PlayerValue>,
    pub zones: BTreeMap<String, Zone>,
    pub deck_zone: String,
    pub phases: Vec<Phase>,
    pub actions: BTreeMap<String, CardAction>,
    pub attack: Option<AttackRule>,
    pub cards: BTreeMap<String, CardDef>,
    pub(crate) setup: Vec<(SetupPlayers, BlockId)>,
    pub(crate) checks: Vec<Check>,
    /// 処理の一覧。途中で選択待ちになっても続きから行えるよう、番号で指す。
    pub(crate) blocks: Vec<Vec<Op>>,
}

/// プレイヤーの値（体力やマナなど）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerValue {
    pub name: String,
    pub initial: i64,
    pub min: i64,
    pub max: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    pub name: String,
    pub visible_to: Visibility,
    pub capacity: Option<usize>,
}

/// ゾーンの中身が見える相手。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    All,
    Owner,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase {
    pub id: String,
    pub name: String,
    /// フェーズを終える行動の表示名。
    pub end_name: Option<String>,
    pub actions: Vec<String>,
    pub attack: bool,
    pub(crate) on_start: BlockId,
    pub(crate) on_end: BlockId,
}

impl Phase {
    /// プレイヤーが行動を選ぶフェーズか。
    pub(crate) fn is_interactive(&self) -> bool {
        self.attack || !self.actions.is_empty()
    }
}

/// カードを使う行動。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardAction {
    pub name: String,
    pub from: String,
    pub card_type: Option<String>,
    pub pay_cost: bool,
    pub(crate) block: BlockId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackRule {
    pub zone: String,
    pub power: String,
    pub target_zone: Option<String>,
    pub target_player: Option<String>,
    pub mutual: bool,
    pub per_turn: u32,
    pub wait_a_turn: bool,
}

/// カード定義。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardDef {
    pub id: String,
    pub name: String,
    pub card_type: String,
    pub text: String,
    pub cost: BTreeMap<String, i64>,
    pub values: BTreeMap<String, i64>,
}

pub(crate) type BlockId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetupPlayers {
    All,
    First,
    Second,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Op {
    Add {
        value: String,
        amount: Amount,
    },
    Set {
        value: String,
        amount: Amount,
    },
    Draw {
        from: String,
        to: String,
        count: Amount,
    },
    Shuffle {
        zone: String,
    },
    Ready {
        zone: String,
    },
    MoveSelf {
        to: String,
    },
    ChooseAndMove {
        from: String,
        to: String,
        count: Amount,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Amount {
    Int(i64),
    Value(String),
    CardsIn(String),
    Subtract(Box<(Amount, Amount)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Check {
    MoveCards {
        zone: String,
        value: String,
        at_most: i64,
        to: String,
    },
    Lose {
        value: String,
        at_most: i64,
        id: String,
        name: String,
    },
    LoseOnFailedDraw {
        id: String,
        name: String,
    },
}

impl Definition {
    /// ルール定義とカード定義を読み、検査する。
    ///
    /// # Errors
    /// 誤りがあれば、そのすべてを [`Error::InvalidDefinition`] で返す。
    pub fn from_json(rules: &str, cards: &str) -> Result<Self, Error> {
        let issues = Issues::default();
        let rules = parse(rules, "rules", &issues);
        let cards = parse(cards, "cards", &issues);
        finish(issues, |issues| {
            let (rules, cards) = (rules?, cards?);
            let mut d = Parser::new(issues).rules(&Node::new(&rules, "rules", issues));
            d.cards = read_cards(&Node::new(&cards, "cards", issues), &d);
            Some(d)
        })
    }
}

/// JSON を読む。書式の誤りは `issues` に加える。
fn parse(text: &str, root: &str, issues: &Issues) -> Option<Value> {
    serde_json::from_str(text)
        .map_err(|e| {
            issues.add(
                root,
                IssueKind::Syntax {
                    line: e.line(),
                    column: e.column(),
                },
            );
        })
        .ok()
}

/// 誤りが一つもなければ、読んだ結果を返す。
fn finish<T>(issues: Issues, read: impl FnOnce(&Issues) -> Option<T>) -> Result<T, Error> {
    let read = read(&issues);
    let issues: Vec<Issue> = issues.into_vec();
    match read {
        Some(value) if issues.is_empty() => Ok(value),
        _ => Err(Error::InvalidDefinition { issues }),
    }
}

/// 数値の範囲（spec 4.20）。
fn number_range() -> (i64, i64) {
    (params::int("P-040"), params::int("P-041"))
}

fn amount_range() -> (i64, i64) {
    (0, params::int("P-041"))
}

struct Parser<'a> {
    issues: &'a Issues,
    blocks: Vec<Vec<Op>>,
    player_values: Vec<String>,
    card_values: Vec<String>,
    card_types: Vec<String>,
    zones: Vec<String>,
}

impl<'a> Parser<'a> {
    fn new(issues: &'a Issues) -> Self {
        Self {
            issues,
            blocks: Vec::new(),
            player_values: Vec::new(),
            card_values: Vec::new(),
            card_types: Vec::new(),
            zones: Vec::new(),
        }
    }

    fn rules(mut self, root: &Node) -> Definition {
        let o = root.object();
        // 参照の検査に使うため、名前の一覧を先に読む
        self.card_types = o.req("card_types").strings();
        self.card_values = o.req("card_values").strings();
        self.player_values = o.req("player_values").keys();
        self.zones = o.req("zones").keys();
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
            player_values: o.req("player_values").entries(player_value),
            zones: o.req("zones").entries(zone),
            deck_zone: o.req("deck_zone").one_of(&self.zones),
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
            card_types: self.card_types,
            card_values: self.card_values,
            blocks: self.blocks,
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
        let block = self.block(Some(o.req("do")), false);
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
            on_start: self.block(o.opt("on_start"), false),
            on_end: self.block(o.opt("on_end"), false),
        };
        o.no_other_fields();
        p
    }

    fn action(&mut self, n: &Node) -> CardAction {
        let o = n.object();
        let a = CardAction {
            name: o.req("name").string(),
            from: o.req("from").one_of(&self.zones),
            card_type: o.opt("card_type").map(|n| n.one_of(&self.card_types)),
            pay_cost: o.opt("pay_cost").is_some_and(|n| n.bool()),
            block: self.block(Some(o.req("do")), true),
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

    /// 処理の一覧を読み、番号を返す。省略されていれば空の一覧にする。
    fn block(&mut self, n: Option<Node>, has_card: bool) -> BlockId {
        let ops = n
            .map(|n| n.list().iter().map(|n| self.op(n, has_card)).collect())
            .unwrap_or_default();
        self.blocks.push(ops);
        self.blocks.len() - 1
    }

    fn op(&self, n: &Node, has_card: bool) -> Op {
        let o = n.object();
        let zone = |name| o.req(name).one_of(&self.zones);
        let mut names = vec!["add", "set", "draw", "shuffle", "ready", "choose_and_move"];
        if has_card {
            names.push("move_self");
        }
        let op = match o.req("op").choice(&names) {
            "add" => Op::Add {
                value: o.req("value").one_of(&self.player_values),
                amount: self.amount(&o.req("amount")),
            },
            "set" => Op::Set {
                value: o.req("value").one_of(&self.player_values),
                amount: self.amount(&o.req("amount")),
            },
            "draw" => Op::Draw {
                from: zone("from"),
                to: zone("to"),
                count: self.amount(&o.req("count")),
            },
            "shuffle" => Op::Shuffle { zone: zone("zone") },
            "ready" => Op::Ready { zone: zone("zone") },
            "move_self" => Op::MoveSelf { to: zone("to") },
            _ => Op::ChooseAndMove {
                from: zone("from"),
                to: zone("to"),
                count: self.amount(&o.req("count")),
            },
        };
        o.no_other_fields();
        op
    }

    fn amount(&self, n: &Node) -> Amount {
        if !n.is_object() {
            return Amount::Int(n.int(number_range()));
        }
        let o = n.object();
        let amount = if let Some(n) = o.opt("value") {
            Amount::Value(n.one_of(&self.player_values))
        } else if let Some(n) = o.opt("cards_in") {
            Amount::CardsIn(n.one_of(&self.zones))
        } else {
            match o.req("subtract").list().as_slice() {
                [a, b] => Amount::Subtract(Box::new((self.amount(a), self.amount(b)))),
                items => {
                    n.issue(IssueKind::OutOfRange {
                        value: i64::try_from(items.len()).unwrap_or(i64::MAX),
                        min: 2,
                        max: 2,
                    });
                    Amount::Int(0)
                }
            }
        };
        o.no_other_fields();
        amount
    }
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

fn zone(n: &Node) -> Zone {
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
    };
    o.no_other_fields();
    z
}

fn read_cards(root: &Node, d: &Definition) -> BTreeMap<String, CardDef> {
    let o = root.object();
    let costs: Vec<String> = d.player_values.keys().cloned().collect();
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
        let card = CardDef {
            id: id.string(),
            name: c.req("name").string(),
            card_type: c.req("type").one_of(&d.card_types),
            text: c.opt("text").map(|n| n.string()).unwrap_or_default(),
            cost: numbers("cost", &costs, amount_range()),
            values: numbers("values", &d.card_values, number_range()),
        };
        c.no_other_fields();
        if let Some(old) = cards.insert(card.id.clone(), card) {
            id.issue(IssueKind::Duplicate { value: old.id });
        }
    }
    o.no_other_fields();
    cards
}

/// デッキ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deck {
    pub name: String,
    /// カード定義の ID。同じカードは枚数の分だけ並べる。
    pub cards: Vec<String>,
}

impl Deck {
    /// デッキのデータを読む。
    ///
    /// # Errors
    /// 誤りがあれば、そのすべてを [`Error::InvalidDefinition`] で返す。
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let issues = Issues::default();
        let value = parse(json, "deck", &issues);
        finish(issues, |issues| {
            let value = value?;
            let o = Node::new(&value, "deck", issues).object();
            let name = o.req("name").string();
            let mut cards = Vec::new();
            for n in o.req("cards").list() {
                let c = n.object();
                let card = c.req("card").string();
                let count = c.req("count").int((0, params::int("P-003")));
                c.no_other_fields();
                cards.extend((0..count).map(|_| card.clone()));
            }
            o.no_other_fields();
            Some(Self { name, cards })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = include_str!("../../../rules/sample-a/rules.json");
    const CARDS: &str = include_str!("../../../rules/sample-a/cards.json");

    fn issues(rules: &str, cards: &str) -> Vec<(String, IssueKind)> {
        match Definition::from_json(rules, cards) {
            Err(Error::InvalidDefinition { issues }) => {
                issues.into_iter().map(|i| (i.path, i.kind)).collect()
            }
            other => panic!("{other:?}"),
        }
    }

    fn replaced(from: &str, to: &str) -> String {
        assert!(RULES.contains(from), "{from}");
        RULES.replacen(from, to, 1)
    }

    /// 見本の定義の数値が、仕様書のパラメータと同じ（spec 6.1）。
    #[test]
    fn sample_a_uses_the_parameters() {
        let d = Definition::from_json(RULES, CARDS).unwrap();
        assert_eq!(d.player_values["life"].initial, params::int("P-010"));
        assert_eq!(d.player_values["mana"].max, params::int("P-015"));
        assert_eq!(d.player_values["max_mana"].max, params::int("P-015"));
        let capacity = i64::try_from(d.zones["field"].capacity.unwrap()).unwrap();
        assert_eq!(capacity, params::int("P-017"));
        let draw = |setup: usize| match &d.blocks[d.setup[setup].1][0] {
            Op::Draw { count, .. } => count.clone(),
            op => panic!("{op:?}"),
        };
        assert_eq!(draw(1), Amount::Int(params::int("P-013")));
        assert_eq!(draw(2), Amount::Int(params::int("P-014")));
        let end = d.phases.iter().find(|p| p.id == "end").unwrap();
        let Op::ChooseAndMove { count, .. } = &d.blocks[end.on_start][0] else {
            panic!("手札の上限の処理がない");
        };
        let hand_limit = Amount::Int(params::int("P-016"));
        let over = Amount::Subtract(Box::new((Amount::CardsIn("hand".into()), hand_limit)));
        assert_eq!(*count, over);
        for deck in [
            include_str!("../../../rules/sample-a/decks/attack.json"),
            include_str!("../../../rules/sample-a/decks/defense.json"),
        ] {
            let deck = Deck::from_json(deck).unwrap();
            assert_eq!(i64::try_from(deck.cards.len()), Ok(params::int("P-011")));
        }
    }

    #[test]
    fn every_issue_is_reported_with_its_place() {
        let rules = replaced(
            "\"value\": \"max_mana\", \"amount\": 1",
            "\"value\": \"max_mana\"",
        );
        let rules = rules.replacen("\"deck_zone\": \"deck\"", "\"deck_zone\": \"dekc\"", 1);
        let found = issues(&rules, CARDS);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.contains(&(
            "rules.phases[0].on_start[0].amount".into(),
            IssueKind::Missing
        )));
        assert!(found.contains(&(
            "rules.deck_zone".into(),
            IssueKind::UnknownReference {
                value: "dekc".into()
            }
        )));
    }

    #[test]
    fn wrong_values_are_reported() {
        let one = |rules: &str| {
            let mut found = issues(rules, CARDS);
            assert_eq!(found.len(), 1, "{found:?}");
            found.remove(0)
        };
        let (path, kind) = one(&replaced("\"players\": 2", "\"players\": 3"));
        assert_eq!(path, "rules.players");
        assert_eq!(
            kind,
            IssueKind::OutOfRange {
                value: 3,
                min: 2,
                max: 2
            }
        );
        let (path, kind) = one(&replaced("\"initial\": 20", "\"initial\": 2.5"));
        assert_eq!(path, "rules.player_values.life.initial");
        assert_eq!(
            kind,
            IssueKind::WrongType {
                expected: "integer"
            }
        );
        let (path, kind) = one(&replaced("\"capacity\"", "\"capasity\""));
        assert_eq!(path, "rules.zones.field.capasity");
        assert_eq!(kind, IssueKind::UnknownField);
        let (path, kind) = one(&replaced("\"mutual\"", "\"both\""));
        assert_eq!(path, "rules.attack.damage");
        assert!(matches!(kind, IssueKind::InvalidChoice { .. }));
        let (path, kind) = one(&replaced("  \"health\": \"health\",\n", ""));
        assert_eq!((path.as_str(), kind), ("rules.health", IssueKind::Missing));
        let (path, kind) = one(&replaced("\"id\": \"end\"", "\"id\": \"main\""));
        assert_eq!(path, "rules.phases[2].id");
        assert!(matches!(kind, IssueKind::Duplicate { .. }));
        let (path, kind) = one(&replaced("[{ \"cards_in\": \"hand\" }, 8]", "[8]"));
        assert_eq!(path, "rules.phases[2].on_start[0].count");
        assert!(matches!(kind, IssueKind::OutOfRange { value: 1, .. }));
    }

    /// 行動のないルールと勝敗の決まらないルールは、進み続けてしまうため受け付けない。
    #[test]
    fn rules_that_cannot_stop_are_rejected() {
        let rules = replaced(
            "\"actions\": [\"play_unit\"],\n      \"attack\": true",
            "\"attack\": false",
        );
        assert_eq!(
            issues(&rules, CARDS),
            [("rules.phases".into(), IssueKind::Empty)]
        );
        let mut value: Value = serde_json::from_str(RULES).unwrap();
        value["checks"].as_array_mut().unwrap().truncate(1);
        assert_eq!(
            issues(&value.to_string(), CARDS),
            [("rules.checks".into(), IssueKind::Empty)]
        );
        let mut value: Value = serde_json::from_str(RULES).unwrap();
        value.as_object_mut().unwrap().remove("attack");
        let found = issues(&value.to_string(), CARDS);
        assert_eq!(found, [("rules.attack".into(), IssueKind::Missing)]);
    }

    /// 使ったカードを指す処理は、カードを使う行動の中だけで書ける。
    #[test]
    fn move_self_needs_a_card() {
        let rules = replaced(
            "\"op\": \"ready\", \"zone\"",
            "\"op\": \"move_self\", \"to\"",
        );
        let found = issues(&rules, CARDS);
        assert_eq!(found[0].0, "rules.phases[0].on_start[2].op");
    }

    #[test]
    fn broken_json_and_card_issues() {
        let found = issues("{", "[");
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .all(|(_, k)| matches!(k, IssueKind::Syntax { .. }))
        );
        let cards = r#"{"cards":[{"id":"X","name":"x","type":"unit","cost":{"gold":1}},
            {"id":"X","name":"x","type":"unit","values":{"attack":-1}}]}"#;
        let found = issues(RULES, cards);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, "cards.cards[0].cost.gold");
        assert_eq!(found[1].0, "cards.cards[1].id");
        assert!(Deck::from_json(r#"{"name":"x","cards":[{"card":"X","count":-1}]}"#).is_err());
    }
}
