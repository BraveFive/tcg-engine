//! 受け入れテストの準備に使う、小さな定義と操作。公開の入口だけを使う。

use serde_json::{Value, json};
use std::sync::Arc;
use tcg_engine_core::{
    Action, CardId, CardView, Deck, Definition, Event, Match, MatchConfig, PlayerId, params,
};

pub const P0: PlayerId = PlayerId(0);
pub const P1: PlayerId = PlayerId(1);

pub fn other(player: PlayerId) -> PlayerId {
    PlayerId(1 - player.0)
}

/// 一つのフェーズだけの、効果のないルール。各テストで必要な所だけを書き換える。
/// 手札を 3 枚配り、ターンの開始時には引かない。山札は混ぜない。
pub fn base_rules() -> Value {
    json!({
        "id": "test",
        "name": "テスト用",
        "players": params::int("P-002"),
        "card_types": ["unit"],
        "card_values": ["attack", "health"],
        "health": "health",
        "player_values": {
            "life": {"name": "体力", "initial": 9},
            "mana": {"name": "マナ", "initial": 3}
        },
        "zones": {
            "deck": {"name": "山札", "visible_to": "none"},
            "hand": {"name": "手札", "visible_to": "owner"},
            "field": {"name": "場", "visible_to": "all"},
            "discard": {"name": "捨て札", "visible_to": "all"}
        },
        "deck_zone": "deck",
        "setup": [
            {"players": "all", "do": [{"op": "draw", "from": "deck", "to": "hand", "count": 3}]}
        ],
        "phases": [
            {
                "id": "main",
                "name": "メイン",
                "on_start": [{"op": "ready", "zone": "field"}],
                "actions": ["play"],
                "attack": true
            }
        ],
        "actions": {
            "play": {
                "name": "場に出す",
                "from": "hand",
                "card_type": "unit",
                "pay_cost": true,
                "do": [{"op": "move_self", "to": "field"}]
            }
        },
        "attack": {
            "zone": "field",
            "power": "attack",
            "target_zone": "field",
            "target_player": "life",
            "damage": "mutual",
            "per_turn": 1,
            "wait_a_turn": false
        },
        "checks": [
            {"check": "move_cards", "zone": "field", "value": "health", "at_most": 0, "to": "discard"},
            {"check": "lose", "value": "life", "at_most": 0, "id": "no_life", "name": "体力なし"}
        ]
    })
}

/// ターンの開始時に山札を混ぜるルール。乱数の結果が、山札の並びに表れる。
pub fn shuffling_rules() -> Value {
    let mut rules = base_rules();
    rules["phases"][0]["on_start"] = json!([
        {"op": "ready", "zone": "field"},
        {"op": "shuffle", "zone": "deck"}
    ]);
    rules
}

/// 攻撃力と体力がすべて違う、テスト用のカード。
pub fn cards() -> Value {
    json!({"cards": [
        {"id": "SWORD", "name": "剣", "type": "unit", "values": {"attack": 2, "health": 7}},
        {"id": "WALL", "name": "壁", "type": "unit", "values": {"attack": 1, "health": 5}},
        {"id": "COSTLY", "name": "高い札", "type": "unit", "cost": {"mana": 3},
         "values": {"attack": 1, "health": 1}},
        {"id": "TOO_COSTLY", "name": "高すぎる札", "type": "unit", "cost": {"mana": 4},
         "values": {"attack": 1, "health": 1}}
    ]})
}

pub fn definition(rules: &Value, cards: &Value) -> Arc<Definition> {
    Arc::new(
        Definition::from_json(&rules.to_string(), &cards.to_string())
            .expect("テスト用の定義に誤りがある"),
    )
}

/// 同じカードだけを並べたデッキ。
pub fn deck_of(card: &str, count: usize) -> Deck {
    Deck {
        name: card.to_string(),
        cards: vec![card.to_string(); count],
    }
}

pub fn config(seed: u64, first: Option<PlayerId>) -> MatchConfig {
    MatchConfig { seed, first }
}

/// プレイヤー 0 が先攻の対戦を作る。
pub fn start(rules: &Value, deck0: &str, deck1: &str) -> Match {
    let decks = [deck_of(deck0, 20), deck_of(deck1, 20)];
    Match::new(definition(rules, &cards()), &decks, &config(1, Some(P0)))
        .expect("対戦を作れない")
        .0
}

/// 判断するプレイヤーとして、一覧にある行動を渡す。
pub fn act(game: &mut Match, action: &Action) -> Vec<Event> {
    let player = game.decision_player().expect("対戦が終わっている");
    assert!(
        game.actions().contains(action),
        "一覧にない行動: {action:?}"
    );
    game.apply(player, action)
        .unwrap_or_else(|e| panic!("一覧にある行動がエラーになった: {action:?} {e}"))
}

/// 状態のすべてから、ゾーンの中身を読む。
pub fn zone(game: &Match, player: PlayerId, zone: &str) -> Vec<CardView> {
    game.state().players[player.0].zones[zone]
        .cards
        .clone()
        .expect("state はすべてのゾーンの中身を含む")
}

pub fn card_in(game: &Match, player: PlayerId, zone_id: &str, card: CardId) -> CardView {
    zone(game, player, zone_id)
        .into_iter()
        .find(|c| c.id == card)
        .unwrap_or_else(|| panic!("{zone_id} に {card:?} がない"))
}

/// 判断するプレイヤーが、手札の先頭のカードを場に出す。
pub fn play_first(game: &mut Match) -> CardId {
    let player = game.decision_player().expect("対戦が終わっている");
    let card = zone(game, player, "hand")[0].id;
    act(
        game,
        &Action::UseCard {
            action: "play".to_string(),
            card,
        },
    );
    card_in(game, player, "field", card);
    card
}

/// テストの行動を選ぶための、種を固定した擬似乱数。
pub struct Picker(u64);

impl Picker {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// 投了を除いて、一覧から一つ選ぶ。
    pub fn pick(&mut self, game: &Match) -> Action {
        let actions: Vec<Action> = game
            .actions()
            .into_iter()
            .filter(|a| *a != Action::Concede)
            .collect();
        assert!(!actions.is_empty(), "対戦の途中なのに、選べる行動がない");
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let index = usize::try_from(self.0 >> 33).unwrap() % actions.len();
        actions[index].clone()
    }
}
