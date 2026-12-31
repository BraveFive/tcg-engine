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
//! | `health` | 省略可。ダメージで減る、カードの能力の ID |
//! | `player_health` | 省略可。効果のダメージで減る、プレイヤーの値の ID |
//! | `tags`・`marks` | 省略可。カードの性質（タグ）と印。`{ID: {name}}` |
//! | `play_zones` | 省略可。誘発と、場にある間だけ続く効果が働くゾーンの ID の一覧 |
//! | `player_values` | `{ID: {name, initial, min?, max?}}`。体力やマナなど |
//! | `zones` | `{ID: {name, visible_to, capacity?, overflow?}}`。`visible_to` は `all`・`owner`・`none`。`overflow` は、空きがないときの代わりの行き先 |
//! | `deck_zone` | 対戦の開始時に、デッキのカードを並べた順に置くゾーンの ID。先頭が一番上 |
//! | `setup` | 省略可。開始手順の一覧。`{players, do}`。`players` は `all`（先攻から順に）・`first`・`second`、`do` は処理の一覧 |
//! | `phases` | フェーズの一覧。`{id, name, end_name?, on_start?, on_end?, actions?, attack?}`。`actions` と `attack` がどちらもなければ、自動で次へ進む |
//! | `actions` | 省略可。`{ID: {name, from, card_type?, pay_cost?, do}}`。`from` のゾーンのカードを使う行動 |
//! | `attack` | 省略可。`{zone, power, target_zone?, target_player?, damage, per_turn, wait_a_turn, guard?, haste?}`。`target_player` は、攻撃で減るプレイヤーの値の ID。`damage` は `mutual`（互いに与える）か `attacker`（攻撃側だけが与える）。`guard` のタグを持つ相手がいる間は、それ以外を攻撃できない。`haste` のタグを持つカードは、`wait_a_turn` でも出たターンから攻撃できる |
//! | `checks` | 状態の確認の一覧。下の表 |
//!
//! 処理（`do`・`on_start`・`on_end` に書く）は、そのプレイヤーを `you` として、上から順に行う。
//! 書き方は [`effect`](crate::effect) にある。
//!
//! | `check` | 項目 | 内容 |
//! |---------|------|------|
//! | `move_cards` | `zone`, `value`, `at_most`, `to` | 能力が `at_most` 以下のカードを移す |
//! | `lose` | `value`, `at_most`, `id`, `name` | 値が `at_most` 以下のプレイヤーが負ける |
//! | `lose_on_failed_draw` | `id`, `name` | カードを引けなかったプレイヤーが負ける |
//!
//! # カード定義の JSON
//! `{"cards": [{id, name, type, text?, cost?, values?, tags?, on_use?, triggers?, while_in_play?}]}`。
//! `tags` より後ろの書き方は [`effect`](crate::effect) にある。`cost` は `{プレイヤーの値の ID: 量}`、`values` は `{能力の ID: 値}`。
//!
//! # デッキの JSON
//! `{"name": 名前, "cards": [{"card": カードの ID, "count": 枚数}]}`。

use crate::effect::{BlockId, Continuous, Effect, Op, Trigger};
use crate::error::{Error, Issue, IssueKind};
use crate::params;
use crate::parser::Parser;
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
    /// 効果のダメージで減る、プレイヤーの値。
    pub player_health: Option<String>,
    /// 性質（タグ）の表示名。
    pub tags: BTreeMap<String, String>,
    /// 印の表示名。
    pub marks: BTreeMap<String, String>,
    pub player_values: BTreeMap<String, PlayerValue>,
    pub zones: BTreeMap<String, Zone>,
    pub deck_zone: String,
    pub play_zones: Vec<String>,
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
    /// 空きがないときの、代わりの行き先。
    pub overflow: Option<String>,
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
    /// カード定義の `on_use` を行うか。
    pub(crate) card_effect: bool,
    /// 使ったカードの行き先。
    pub(crate) moves_to: Option<String>,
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
    pub guard: Option<String>,
    pub haste: Option<String>,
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
    pub tags: Vec<String>,
    pub(crate) on_use: Option<Effect>,
    pub(crate) triggers: Vec<Trigger>,
    pub(crate) while_in_play: Vec<Continuous>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetupPlayers {
    All,
    First,
    Second,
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
            let rules = Node::new(&rules, "rules", issues);
            let cards = Node::new(&cards, "cards", issues);
            Some(Parser::new(issues, &cards).definition(&rules, &cards))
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
pub(crate) fn number_range() -> (i64, i64) {
    (params::int("P-040"), params::int("P-041"))
}

pub(crate) fn amount_range() -> (i64, i64) {
    (0, params::int("P-041"))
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
    use crate::effect::{Amount, Side};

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
        let over = Amount::Subtract(Box::new((
            Amount::CardsIn("hand".into(), Side::You),
            hand_limit,
        )));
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
            "\"actions\": [\"play_unit\", \"cast_spell\"],\n      \"attack\": true",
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
