//! カードの効果の受け入れテスト（spec 4.1〜4.7、4.8、4.11、4.12、4.20）。

use crate::common::{
    P0, P1, act, assert_card_choices, card_in, choices, choose, effect_rules, field_value,
    hand_card, has_card, player_value, spell, start_hands, start_with, unit, use_action, use_card,
    use_on, with, zone,
};
use serde_json::{Value, json};
use tcg_engine_core::{Action, CardId, Event, Match, PlayerId, Target, params};

/// 場のユニットを一体選び、ダメージを与える呪文。
fn bolt(id: &str, amount: &Value) -> Value {
    spell(
        id,
        &json!({
            "targets": [{"cards": {"zone": "field", "type": "unit"}}],
            "do": [{"op": "damage", "to": "targets", "amount": amount}]
        }),
    )
}

/// 手札のユニットを一体選び、場に移す呪文。
fn summon() -> Value {
    spell(
        "SUMMON",
        &json!({
            "targets": [{"cards": {"zone": "hand", "of": "you", "type": "unit"}}],
            "do": [{"op": "move", "cards": "targets", "to": "field"}]
        }),
    )
}

/// すべてのゾーンにあるカードの枚数。
fn total_cards(game: &Match) -> usize {
    game.state()
        .players
        .iter()
        .flat_map(|p| p.zones.values())
        .map(|z| z.count)
        .sum()
}

/// カードが、両者のすべてのゾーンの中に何枚あるか。
fn copies(game: &Match, card: CardId) -> usize {
    game.state()
        .players
        .iter()
        .flat_map(|p| p.zones.values())
        .flat_map(|z| z.cards.as_ref().expect("state はすべて見える"))
        .filter(|c| c.id == card)
        .count()
}

#[test]
fn ac_4_1_01_json_card_with_target_damage_draw_and_heal() {
    let cards = [
        unit("TROLL", 1, 5),
        spell(
            "STRIKE",
            &json!({
                "targets": [{"cards": {"zone": "field", "of": "opponent", "type": "unit"}}],
                "do": [
                    {"op": "damage", "to": "targets", "amount": 2},
                    {"op": "draw", "from": "deck", "to": "hand", "count": 2},
                    {"op": "heal", "to": "you", "amount": 3},
                    {"op": "damage", "to": "opponent", "amount": 1}
                ]
            }),
        ),
    ];
    let mut game = start_hands(&cards, &["STRIKE"], &["TROLL", "TROLL"]);
    act(&mut game, &Action::EndPhase);
    let (hit, _) = use_card(&mut game, "TROLL");
    let (spared, _) = use_card(&mut game, "TROLL");
    act(&mut game, &Action::EndPhase);
    let life = [P0, P1].map(|p| player_value(&game, p, "life"));
    let drawn: Vec<CardId> = zone(&game, P0, "deck")[..2].iter().map(|c| c.id).collect();

    use_on(&mut game, "STRIKE", hit);

    assert_eq!(field_value(&game, P1, hit, "health"), 3);
    assert_eq!(field_value(&game, P1, spared, "health"), 5);
    let hand: Vec<CardId> = zone(&game, P0, "hand").iter().map(|c| c.id).collect();
    assert_eq!(hand, drawn);
    assert_eq!(player_value(&game, P0, "life"), life[0] + 3);
    assert_eq!(player_value(&game, P1, "life"), life[1] - 1);
}

#[test]
fn ac_4_1_01_json_card_with_condition_repeat_and_computed_amount() {
    // 自分の場が 2 体以上なら、「場の枚数 × 2」のダメージを 2 回与える。そうでなければ 1 ダメージ。
    let cards = [
        unit("SOLDIER", 1, 1),
        spell(
            "VOLLEY",
            &json!({"do": [{
                "op": "if",
                "condition": {"at_least": [{"count": {"zone": "field", "of": "you"}}, 2]},
                "then": [{"op": "repeat", "count": 2, "do": [{
                    "op": "damage", "to": "opponent",
                    "amount": {"multiply": [{"cards_in": "field"}, 2]}
                }]}],
                "else": [{"op": "damage", "to": "opponent", "amount": 1}]
            }]}),
        ),
    ];
    let hand = ["SOLDIER", "VOLLEY", "SOLDIER", "VOLLEY"];
    let mut game = start_hands(&cards, &hand, &[]);
    let life = player_value(&game, P1, "life");
    use_card(&mut game, "SOLDIER");
    use_card(&mut game, "VOLLEY");
    assert_eq!(player_value(&game, P1, "life"), life - 1);
    use_card(&mut game, "SOLDIER");
    use_card(&mut game, "VOLLEY");
    assert_eq!(player_value(&game, P1, "life"), life - 1 - 2 * 4);
}

/// 二人のデッキの合計を `total` 枚にした対戦。プレイヤー 0 の手札は、カードを一枚作る呪文が 2 枚。
fn crowded_match(total: usize) -> Match {
    let cards = [
        unit("TOKEN", 1, 1),
        spell(
            "CREATE",
            &json!({"do": [{"op": "create", "card": "TOKEN", "to": "field"}]}),
        ),
    ];
    let half = total / 2;
    let rest0 = vec!["TOKEN"; half - 2];
    let rest1 = vec!["TOKEN"; total - half];
    let hand: &[&str] = &["CREATE", "CREATE"];
    let game = start_with(effect_rules(), &cards, [hand, &[]], [&rest0, &rest1]);
    assert_eq!(total_cards(&game), total);
    game
}

fn assert_create_fails(game: &mut Match) {
    let before = total_cards(game);
    let field = zone(game, P0, "field");
    let (_, events) = use_card(game, "CREATE");
    assert_eq!(total_cards(game), before);
    assert_eq!(zone(game, P0, "field"), field);
    assert!(
        events.contains(&Event::CreateFailed {
            player: P0,
            card: "TOKEN".to_string(),
            count: 1,
        }),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::CardCreated { .. }))
    );
}

#[test]
fn ac_4_2_05_no_card_is_created_at_the_limit() {
    let limit = usize::try_from(params::int("P-003")).unwrap();
    assert_create_fails(&mut crowded_match(limit));
}

/// 途中で作ったカードも、上限に数える。
#[test]
fn ac_4_2_05_created_cards_count_toward_the_limit() {
    let limit = usize::try_from(params::int("P-003")).unwrap();
    let mut game = crowded_match(limit - 1);
    use_card(&mut game, "CREATE");
    assert_eq!(total_cards(&game), limit);
    assert_create_fails(&mut game);
}

#[test]
fn ac_4_3_01_moved_card_exists_only_in_the_new_zone() {
    let cards = [unit("SOLDIER", 1, 1), summon()];
    let mut game = start_hands(&cards, &["SUMMON", "SOLDIER", "SOLDIER"], &[]);
    let soldier = hand_card(&game, "SOLDIER");
    use_on(&mut game, "SUMMON", soldier);
    assert!(!has_card(&game, P0, "hand", soldier));
    assert!(has_card(&game, P0, "field", soldier));
    assert_eq!(copies(&game, soldier), 1);
}

#[test]
fn ac_4_3_02_card_stays_when_the_zone_is_full() {
    let cards = [unit("SOLDIER", 1, 1), summon(), unit("FILLER", 1, 1)];
    let mut rules = effect_rules();
    rules["zones"]["field"]["capacity"] = json!(2);
    let hand: &[&str] = &["SOLDIER", "SOLDIER", "SOLDIER", "SOLDIER", "SUMMON"];
    let mut game = start_with(rules, &cards, [hand, &[]], [&["FILLER"], &["FILLER"]]);
    use_card(&mut game, "SOLDIER");
    use_card(&mut game, "SOLDIER");
    let field = zone(&game, P0, "field");
    assert_eq!(field.len(), 2);
    let left = hand_card(&game, "SOLDIER");

    let events = use_on(&mut game, "SUMMON", left);

    assert!(has_card(&game, P0, "hand", left));
    assert_eq!(copies(&game, left), 1);
    assert_eq!(zone(&game, P0, "field"), field);
    let failed = events.iter().any(|e| {
        matches!(e, Event::MoveFailed { player, card: Some(card), from, to }
            if *player == P0 && card.id == left && from == "hand" && to == "field")
    });
    assert!(failed, "{events:?}");
}

#[test]
fn ac_4_3_04_changes_and_marks_are_lost_when_moving() {
    let targets = json!([{"cards": {"zone": "field", "of": "you", "type": "unit"}}]);
    let cards = [
        unit("SOLDIER", 2, 3),
        spell(
            "BLESS",
            &json!({"targets": targets, "do": [
                {"op": "modify", "cards": "targets", "value": "attack", "add": 4, "until": "leaves"},
                {"op": "modify", "cards": "targets", "value": "health", "add": 1, "until": "end_of_turn"},
                {"op": "mark", "cards": "targets", "mark": "charm", "amount": 2}
            ]}),
        ),
        spell(
            "RETURN",
            &json!({"targets": targets, "do": [
                {"op": "move", "cards": "targets", "to": "hand"}
            ]}),
        ),
    ];
    let mut game = start_hands(&cards, &["SOLDIER", "BLESS", "RETURN"], &[]);
    let (soldier, _) = use_card(&mut game, "SOLDIER");
    use_on(&mut game, "BLESS", soldier);
    let blessed = card_in(&game, P0, "field", soldier);
    assert_eq!(blessed.values["attack"], 6);
    assert_eq!(blessed.values["health"], 4);
    assert_eq!(blessed.marks["charm"], 2);

    use_on(&mut game, "RETURN", soldier);
    assert!(has_card(&game, P0, "hand", soldier));
    use_card(&mut game, "SOLDIER");

    let again = card_in(&game, P0, "field", soldier);
    assert_eq!(again.values["attack"], 2);
    assert_eq!(again.values["health"], 3);
    assert!(again.marks.is_empty(), "{:?}", again.marks);
}

#[test]
fn ac_4_4_03_extra_turn_comes_before_the_opponent() {
    let cards = [spell("HASTEN", &json!({"do": [{"op": "extra_turn"}]}))];
    let mut game = start_hands(&cards, &["HASTEN"], &[]);
    use_card(&mut game, "HASTEN");
    let mut turns: Vec<(u32, PlayerId)> = Vec::new();
    for _ in 0..3 {
        let state = game.state();
        turns.push((state.turn, state.active_player));
        act(&mut game, &Action::EndPhase);
    }
    assert_eq!(turns, [(1, P0), (2, P0), (3, P1)]);
}

#[test]
fn ac_4_5_03_choices_are_all_matching_units_of_the_opponent() {
    let statue = json!({"id": "STATUE", "name": "像", "type": "item",
        "values": {"attack": 0, "health": 1}});
    let cards = [
        unit("SOLDIER", 1, 3),
        statue,
        spell(
            "SNIPE",
            &json!({
                "targets": [{"cards": {"zone": "field", "of": "opponent", "type": "unit"}}],
                "do": [{"op": "damage", "to": "targets", "amount": 1}]
            }),
        ),
    ];
    let mut game = start_hands(
        &cards,
        &["SOLDIER", "SNIPE"],
        &["SOLDIER", "SOLDIER", "SOLDIER", "STATUE"],
    );
    use_card(&mut game, "SOLDIER");
    act(&mut game, &Action::EndPhase);
    // 三体目のユニットは手札に残し、場のユニットだけが選べることを確かめる。
    let (first, _) = use_card(&mut game, "SOLDIER");
    use_card(&mut game, "STATUE");
    let (second, _) = use_card(&mut game, "SOLDIER");
    act(&mut game, &Action::EndPhase);

    use_card(&mut game, "SNIPE");

    assert_eq!(game.decision_player(), Some(P0));
    assert_card_choices(&game, &[first, second]);
}

#[test]
fn ac_4_5_04_card_without_enough_targets_is_not_listed() {
    let targets = |count: u32| {
        json!({
            "targets": [{"cards": {"zone": "field", "of": "opponent", "type": "unit"}, "count": count}],
            "do": [{"op": "damage", "to": "targets", "amount": 1}]
        })
    };
    let cards = [
        unit("SOLDIER", 1, 3),
        spell("ONE", &targets(1)),
        spell("TWO", &targets(2)),
    ];
    let mut game = start_hands(&cards, &["SOLDIER", "ONE", "TWO"], &["SOLDIER", "SOLDIER"]);
    use_card(&mut game, "SOLDIER");
    let one = hand_card(&game, "ONE");
    let two = hand_card(&game, "TWO");
    let usable = |game: &Match| [one, two].map(|card| use_action(game, card).is_some());

    // 相手の場のユニットが 0 体・1 体・2 体のとき。
    assert_eq!(usable(&game), [false, false]);
    for expected in [[true, false], [true, true]] {
        act(&mut game, &Action::EndPhase);
        use_card(&mut game, "SOLDIER");
        act(&mut game, &Action::EndPhase);
        assert_eq!(usable(&game), expected);
    }
}

#[test]
fn ac_4_5_05_cancel_returns_to_before_using_the_card() {
    let cards = [
        unit("SOLDIER", 1, 3),
        with(bolt("BOLT", &json!(1)), "cost", json!({"mana": 2})),
    ];
    let mut game = start_hands(&cards, &["SOLDIER", "SOLDIER", "BOLT"], &[]);
    let (soldier, _) = use_card(&mut game, "SOLDIER");
    use_card(&mut game, "SOLDIER");
    let state = game.state();
    let actions = game.actions();
    let mana = player_value(&game, P0, "mana");

    for _ in 0..3 {
        let (bolt, _) = use_card(&mut game, "BOLT");
        assert_ne!(game.state().choice, None);
        act(&mut game, &Action::Cancel);
        assert!(has_card(&game, P0, "hand", bolt));
        assert_eq!(player_value(&game, P0, "mana"), mana);
        assert_eq!(game.state(), state);
        assert_eq!(game.actions(), actions);
    }

    // やめた後に使い直せる。
    use_on(&mut game, "BOLT", soldier);
    assert_eq!(player_value(&game, P0, "mana"), mana - 2);
}

#[test]
fn ac_4_6_02_card_is_not_listed_when_one_of_two_costs_is_short() {
    let priced = |id: &str, mana: i64, gem: i64| {
        with(unit(id, 1, 1), "cost", json!({"mana": mana, "gem": gem}))
    };
    // マナは 9、宝石は 1 ある。
    let cards = [
        priced("PAYABLE", 9, 1),
        priced("SHORT_OF_GEM", 9, 2),
        priced("SHORT_OF_MANA", 10, 1),
    ];
    let game = start_hands(&cards, &["PAYABLE", "SHORT_OF_GEM", "SHORT_OF_MANA"], &[]);
    let listed = |card: &str| use_action(&game, hand_card(&game, card)).is_some();
    assert!(listed("PAYABLE"));
    assert!(!listed("SHORT_OF_GEM"));
    assert!(!listed("SHORT_OF_MANA"));
    assert_eq!(player_value(&game, P0, "mana"), 9);
    assert_eq!(player_value(&game, P0, "gem"), 1);
}

#[test]
fn ac_4_7_01_drawn_card_can_be_discarded_by_the_same_effect() {
    let cards = [spell(
        "SIFT",
        &json!({"do": [
            {"op": "draw", "from": "deck", "to": "hand", "count": 1},
            {"op": "choose_and_move", "from": "hand", "to": "discard", "count": 1}
        ]}),
    )];
    let mut game = start_hands(&cards, &["SIFT"], &[]);
    let drawn = zone(&game, P0, "deck")[0].id;
    use_card(&mut game, "SIFT");
    assert_card_choices(&game, &[drawn]);
    choose(&mut game, drawn);
    assert!(has_card(&game, P0, "discard", drawn));
}

#[test]
fn ac_4_7_04_only_the_chosen_effect_happens() {
    let cards = [spell(
        "EITHER",
        &json!({"modes": [
            {"name": "回復", "do": [{"op": "heal", "to": "you", "amount": 2}]},
            {"name": "引く", "do": [{"op": "draw", "from": "deck", "to": "hand", "count": 1}]}
        ]}),
    )];
    for (mode, healed, drawn) in [(0, 2, 0), (1, 0, 1)] {
        let mut game = start_hands(&cards, &["EITHER"], &[]);
        let life = player_value(&game, P0, "life");
        use_card(&mut game, "EITHER");
        assert_eq!(choices(&game).len(), 2);
        act(&mut game, &Action::ChooseMode { mode });
        assert_eq!(player_value(&game, P0, "life"), life + healed);
        assert_eq!(zone(&game, P0, "hand").len(), drawn);
    }
}

#[test]
fn ac_4_7_05_draws_what_is_left_and_reports_the_shortage() {
    let cards = [
        unit("LAST", 1, 1),
        spell(
            "STUDY",
            &json!({"do": [{"op": "draw", "from": "deck", "to": "hand", "count": 5}]}),
        ),
    ];
    let hand: &[&str] = &["STUDY"];
    let mut game = start_with(
        effect_rules(),
        &cards,
        [hand, &[]],
        [&["LAST", "LAST"], &["LAST"]],
    );
    let deck = zone(&game, P0, "deck");
    assert_eq!(deck.len(), 2);
    let (_, events) = use_card(&mut game, "STUDY");
    assert!(zone(&game, P0, "deck").is_empty());
    for card in deck {
        assert!(has_card(&game, P0, "hand", card.id));
    }
    assert!(
        events.contains(&Event::DrawFailed {
            player: P0,
            count: 3
        }),
        "{events:?}"
    );
}

#[test]
fn ac_4_8_03_card_resolves_without_a_chance_to_respond() {
    let cards = [
        unit("SOLDIER", 1, 3),
        spell(
            "BURN",
            &json!({"do": [{"op": "damage", "to": "opponent", "amount": 2}]}),
        ),
    ];
    // 相手も同じ呪文を持っているが、割り込めない。
    let mut game = start_hands(&cards, &["BURN", "SOLDIER"], &["BURN"]);
    let life = player_value(&game, P1, "life");
    use_card(&mut game, "BURN");
    assert_eq!(player_value(&game, P1, "life"), life - 2);
    assert_eq!(game.decision_player(), Some(P0));
    assert_eq!(game.state().choice, None);
    assert!(game.state().effects.is_empty());
}

#[test]
fn ac_4_11_02_both_players_losing_at_once_is_a_draw() {
    let life = effect_rules()["player_values"]["life"]["initial"].clone();
    let cards = [spell(
        "DOOM",
        &json!({"do": [{"op": "damage", "to": "all_players", "amount": life}]}),
    )];
    let mut game = start_hands(&cards, &["DOOM"], &[]);
    use_card(&mut game, "DOOM");
    let result = game.result().expect("対戦が終わっている");
    assert_eq!(result.winner, None);
}

#[test]
fn ac_4_12_01_cost_then_entering_then_drawing() {
    let scribe = with(
        with(unit("SCRIBE", 1, 2), "cost", json!({"mana": 2})),
        "triggers",
        json!([{"when": "moved", "to": "field",
            "do": [{"op": "draw", "from": "deck", "to": "hand", "count": 1}]}]),
    );
    let mut game = start_hands(&[scribe], &["SCRIBE"], &[]);
    let drawn = zone(&game, P0, "deck")[0].id;
    let (scribe, events) = use_card(&mut game, "SCRIBE");
    let position = |name: &str, test: &dyn Fn(&Event) -> bool| {
        events
            .iter()
            .position(test)
            .unwrap_or_else(|| panic!("{name}の出来事がない: {events:?}"))
    };
    let moved = |event: &Event, id: CardId, source: &str, goal: &str| {
        matches!(event, Event::CardMoved { card: Some(card), from, to, .. }
            if card.id == id && from == source && to == goal)
    };
    let paid = position("コストの支払い", &|e| {
        matches!(e, Event::ValueChanged { target: Target::Player(P0), value, before: 9, after: 7, .. }
            if value == "mana")
    });
    let entered = position("場に出た", &|e| moved(e, scribe, "hand", "field"));
    let drew = position("カードを引いた", &|e| {
        moved(e, drawn, "deck", "hand")
    });
    assert!(paid < entered && entered < drew, "{events:?}");
}

#[test]
fn ac_4_20_07_value_stays_at_the_upper_limit() {
    let max = params::int("P-041");
    for amount in [1, max] {
        let cards = [
            unit("TITAN", max, 1),
            spell(
                "GROW",
                &json!({
                    "targets": [{"cards": {"zone": "field", "type": "unit"}}],
                    "do": [{"op": "modify", "cards": "targets", "value": "attack",
                        "add": amount, "until": "leaves"}]
                }),
            ),
        ];
        let mut game = start_hands(&cards, &["TITAN", "GROW"], &[]);
        let (titan, _) = use_card(&mut game, "TITAN");
        assert_eq!(field_value(&game, P0, titan, "attack"), max);
        use_on(&mut game, "GROW", titan);
        assert_eq!(field_value(&game, P0, titan, "attack"), max);
        assert_eq!(game.result(), None);
        act(&mut game, &Action::EndPhase);
        assert_eq!(game.decision_player(), Some(P1));
    }
}

#[test]
fn ac_4_20_08_negative_damage_does_not_change_health() {
    let cards = [
        unit("SOLDIER", 1, 5),
        bolt("HIT", &json!(3)),
        bolt("MISS", &json!({"subtract": [1, 3]})),
    ];
    let mut game = start_hands(&cards, &["SOLDIER", "HIT", "MISS"], &[]);
    let (soldier, _) = use_card(&mut game, "SOLDIER");
    // 先に傷つけておき、負のダメージが回復にならないことも分かるようにする。
    use_on(&mut game, "HIT", soldier);
    assert_eq!(field_value(&game, P0, soldier, "health"), 2);
    use_on(&mut game, "MISS", soldier);
    assert_eq!(field_value(&game, P0, soldier, "health"), 2);
}
