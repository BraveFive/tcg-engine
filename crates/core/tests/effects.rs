//! 効果の部品の、受け入れ条件にない細かい振る舞いのテスト。

use serde_json::{Value, json};
use std::sync::Arc;
use tcg_engine_core::{
    Action, CardId, CardView, ChoiceView, Deck, Definition, EndReason, Error, Event, Match,
    MatchConfig, PlayerId, Reason, params,
};

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn rules() -> Value {
    json!({
        "id": "t", "name": "t", "players": 2,
        "card_types": ["unit", "spell"], "card_values": ["attack", "health"], "health": "health",
        "player_health": "life", "play_zones": ["field"],
        "tags": {"guard": {"name": "guard"}, "haste": {"name": "haste"}, "fire": {"name": "fire"}},
        "marks": {"m": {"name": "m"}},
        "player_values": {
            "life": {"name": "life", "initial": 20, "max": 25},
            "gem": {"name": "gem", "initial": 0}
        },
        "zones": {
            "deck": {"name": "deck", "visible_to": "none"},
            "hand": {"name": "hand", "visible_to": "owner"},
            "field": {"name": "field", "visible_to": "all", "capacity": 3, "overflow": "discard"},
            "discard": {"name": "discard", "visible_to": "all"},
            "side": {"name": "side", "visible_to": "all", "capacity": 1}
        },
        "deck_zone": "deck",
        "setup": [],
        "phases": [
            {"id": "start", "name": "start"},
            {"id": "main", "name": "main", "actions": ["play", "cast"], "attack": true},
            {"id": "end", "name": "end"}
        ],
        "actions": {
            "play": {"name": "play", "from": "hand", "card_type": "unit", "pay_cost": true,
                "do": [{"op": "move_self", "to": "field"}]},
            "cast": {"name": "cast", "from": "hand", "card_type": "spell", "pay_cost": true,
                "do": [{"op": "card_effect"}, {"op": "move_self", "to": "discard"}]}
        },
        "attack": {"zone": "field", "power": "attack", "target_zone": "field", "target_player": "life",
            "damage": "mutual", "per_turn": 1, "wait_a_turn": true, "guard": "guard", "haste": "haste"},
        "checks": [
            {"check": "move_cards", "zone": "field", "value": "health", "at_most": 0, "to": "discard"},
            {"check": "lose", "value": "life", "at_most": 0, "id": "life", "name": "life"}
        ]
    })
}

fn unit(id: &str, rest: &Value) -> Value {
    let mut card =
        json!({"id": id, "name": id, "type": "unit", "values": {"attack": 1, "health": 5}});
    let rest = rest.as_object().unwrap().clone();
    card.as_object_mut().unwrap().extend(rest);
    card
}

fn spell(id: &str, on_use: &Value) -> Value {
    json!({"id": id, "name": id, "type": "spell", "on_use": on_use})
}

/// 対象のない呪文 `S`。
fn simple(ops: &Value) -> Value {
    spell("S", &json!({ "do": ops }))
}

fn gem(amount: i64) -> Value {
    json!({"op": "add", "value": "gem", "amount": amount})
}

/// 両者の手札と、`U` だけの山札を決めて始める。
fn start_rules(mut rules: Value, cards: &[Value], hands: [&[&str]; 2]) -> Match {
    let draw = |n: usize| json!([{"op": "draw", "from": "deck", "to": "hand", "count": n}]);
    rules["setup"] = json!([
        {"players": "first", "do": draw(hands[0].len())},
        {"players": "second", "do": draw(hands[1].len())}
    ]);
    let mut cards = cards.to_vec();
    cards.push(unit("U", &json!({})));
    let decks = hands.map(|hand| Deck {
        name: "d".into(),
        cards: hand
            .iter()
            .chain(&["U"; 6])
            .map(ToString::to_string)
            .collect(),
    });
    let cards = json!({ "cards": cards }).to_string();
    let definition = Definition::from_json(&rules.to_string(), &cards).unwrap();
    let config = MatchConfig {
        seed: 1,
        first: Some(P0),
    };
    Match::new(Arc::new(definition), &decks, &config).unwrap().0
}

fn start(cards: &[Value], hands: [&[&str]; 2]) -> Match {
    start_rules(rules(), cards, hands)
}

fn act(game: &mut Match, action: &Action) -> Vec<Event> {
    let player = game.decision_player().unwrap();
    assert!(game.actions().contains(action), "{action:?}");
    game.apply(player, action).unwrap()
}

fn end(game: &mut Match) -> Vec<Event> {
    act(game, &Action::EndPhase)
}

fn choose(game: &mut Match, card: CardId) -> Vec<Event> {
    act(game, &Action::ChooseCard { card })
}

fn cards(game: &Match, player: PlayerId, zone: &str) -> Vec<CardView> {
    let zone = &game.state().players[player.0].zones[zone];
    zone.cards.clone().unwrap()
}

fn zone(game: &Match, player: PlayerId, id: &str) -> Vec<CardId> {
    cards(game, player, id).iter().map(|c| c.id).collect()
}

fn find(game: &Match, card: CardId) -> CardView {
    let zones = ["deck", "hand", "field", "discard", "side"];
    [P0, P1]
        .iter()
        .flat_map(|&p| zones.map(|z| cards(game, p, z)))
        .flatten()
        .find(|c| c.id == card)
        .unwrap()
}

fn use_action(game: &Match, card: &str) -> Action {
    let hand = cards(game, game.decision_player().unwrap(), "hand");
    let card = hand.iter().find(|c| c.card == card).unwrap().id;
    let kind = if find(game, card).values.is_empty() {
        "cast"
    } else {
        "play"
    };
    Action::UseCard {
        action: kind.into(),
        card,
    }
}

fn play(game: &mut Match, card: &str) -> (CardId, Vec<Event>) {
    let action = use_action(game, card);
    let events = act(game, &action);
    let Action::UseCard { card, .. } = action else {
        unreachable!()
    };
    (card, events)
}

fn value(game: &Match, player: PlayerId, value: &str) -> i64 {
    game.state().players[player.0].values[value]
}

/// 呪文を 1 枚使った後の対戦と出来事。先に、`units` を場に出しておく。
fn cast(ops: &Value, more: &[Value], units: &[&str]) -> (Match, Vec<CardId>, Vec<Event>) {
    let mut all = more.to_vec();
    all.push(simple(ops));
    let hand: Vec<&str> = units.iter().chain(&["S"]).copied().collect();
    let mut game = start(&all, [&hand, &[]]);
    let units = units.iter().map(|u| play(&mut game, u).0).collect();
    let events = play(&mut game, "S").1;
    (game, units, events)
}

// ---------------------------------------------------------------- 処理

#[test]
fn cards_are_processed_one_by_one() {
    // 手札から場に出したカードも、続けて `it` で指せる
    let ops = json!([
        {"op": "for_each", "cards": {"zone": "deck", "of": "you"}, "do": [
            {"op": "if", "condition": {"at_most": [{"cards_in": "field"}, 1]}, "then": [
                {"op": "move", "cards": "it", "to": "field"},
                {"op": "mark", "cards": "it", "mark": "m", "amount": 2}
            ], "else": [gem(1)]}
        ]}
    ]);
    let (game, _, _) = cast(&ops, &[], &[]);
    let field = cards(&game, P0, "field");
    assert_eq!(field.len(), 2);
    assert!(field.iter().all(|c| c.marks["m"] == 2));
    assert_eq!(value(&game, P0, "gem"), 4);
    assert_eq!(cards(&game, P1, "deck").len(), 6);
}

#[test]
fn a_card_that_moved_away_is_not_affected() {
    // 二回目は、場を離れた後なので何も起きない。`self` は自分の処理で移っても指せる
    let own = json!([{"when": "moved", "to": "field", "do": [
        {"op": "move", "cards": "self", "to": "side"},
        {"op": "mark", "cards": "self", "mark": "m", "amount": 1}
    ]}]);
    let mut game = start(&[unit("A", &json!({"triggers": own}))], [&["A"], &[]]);
    let (a, _) = play(&mut game, "A");
    assert_eq!(zone(&game, P0, "side"), [a]);
    assert_eq!(find(&game, a).marks["m"], 1);
}

#[test]
fn repeat_count_is_limited() {
    let limit = params::int("P-046");
    for (count, expected) in [(3, 3), (0, 0), (-2, 0), (limit + 1, limit)] {
        // 整数の上限は定義の読み込みで調べるので、計算した値で渡す
        let count = json!({"add": [count - 1, 1]});
        let ops = json!([{"op": "repeat", "count": count, "do": [gem(1)]}]);
        assert_eq!(value(&cast(&ops, &[], &[]).0, P0, "gem"), expected);
    }
}

#[test]
fn numbers_and_conditions() {
    let two = json!({"cards_in": "field"});
    for (amount, expected) in [
        (json!({"cards_in": "deck", "of": "all"}), 12),
        (json!({"cards_in": "deck", "of": "opponent"}), 6),
        (json!({"value": "life", "of": "all"}), 40),
        (json!({"count": {"zone": "field", "type": "unit"}}), 2),
        (json!({"count": {"zone": "field", "tag": "fire"}}), 1),
        (json!({"count": {"zone": "field", "of": "opponent"}}), 0),
        (
            json!({"card_value": "health", "cards": {"zone": "field"}}),
            10,
        ),
        (json!("turn"), 1),
        (json!({"subtract": [7, two]}), 5),
        (json!({"multiply": [3, two]}), 6),
        (json!({"add": [3, two, 1]}), 6),
        (json!({"max": [1, two]}), 2),
        (json!({"min": [1, two]}), 1),
    ] {
        let ops = json!([{"op": "set", "value": "gem", "amount": amount}]);
        let fire = unit("F", &json!({"tags": ["fire"]}));
        let (game, ..) = cast(&ops, &[fire], &["U", "F"]);
        assert_eq!(value(&game, P0, "gem"), expected, "{amount}");
    }
    let (yes, no) = (json!({"equal": [1, 1]}), json!({"equal": [1, 2]}));
    for (condition, expected) in [
        (json!({"at_least": [2, 2]}), 1),
        (json!({"at_least": [1, 2]}), 0),
        (json!({"at_most": [2, 2]}), 1),
        (json!({"at_most": [2, 1]}), 0),
        (json!({"all": [yes, no]}), 0),
        (json!({"all": [yes, yes]}), 1),
        (json!({"any": [yes, no]}), 1),
        (json!({"any": [no, no]}), 0),
        (json!({"not": no}), 1),
    ] {
        let ops = json!([{"op": "if", "condition": condition, "then": [gem(1)]}]);
        let (game, ..) = cast(&ops, &[], &[]);
        assert_eq!(value(&game, P0, "gem"), expected, "{condition}");
    }
}

#[test]
fn damage_and_healing() {
    let field = json!({"zone": "field"});
    let ops = json!([
        {"op": "damage", "to": field, "amount": 3},
        {"op": "heal", "to": field, "amount": 2},
        {"op": "damage", "to": "all_players", "amount": 4},
        {"op": "heal", "to": "opponent", "amount": 99}
    ]);
    let (game, units, _) = cast(&ops, &[], &["U"]);
    assert_eq!(find(&game, units[0]).values["health"], 4);
    assert_eq!(value(&game, P0, "life"), 16);
    assert_eq!(value(&game, P1, "life"), 25);

    // 受けたダメージより多くは回復しない
    let ops = json!([
        {"op": "damage", "to": field, "amount": 1},
        {"op": "heal", "to": field, "amount": 9}
    ]);
    let (game, units, _) = cast(&ops, &[], &["U"]);
    assert_eq!(find(&game, units[0]).values["health"], 5);
}

#[test]
fn marks_never_go_below_zero() {
    let field = json!({"zone": "field"});
    let mark = |n: i64| json!({"op": "mark", "cards": field, "mark": "m", "amount": n});
    let (game, units, events) = cast(&json!([mark(3), mark(-1), mark(-5), mark(-1)]), &[], &["U"]);
    assert!(find(&game, units[0]).marks.is_empty());
    let changes: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::MarksChanged { before, after, .. } => Some((*before, *after)),
            _ => None,
        })
        .collect();
    assert_eq!(changes, [(0, 3), (3, 2), (2, 0)]);
    let count = json!({"marks": "m", "cards": field});
    let ops = json!([mark(3), {"op": "set", "value": "gem", "amount": count}]);
    assert_eq!(value(&cast(&ops, &[], &["U", "U"]).0, P0, "gem"), 6);
}

#[test]
fn granted_tags_end_as_written() {
    for (until, stays) in [("end_of_turn", false), ("leaves", true)] {
        let field = json!({"zone": "field"});
        let ops = json!([
            {"op": "grant", "cards": field, "tag": "haste", "until": until},
            {"op": "modify", "cards": field, "value": "attack", "add": 2, "until": until}
        ]);
        let (mut game, units, events) = cast(&ops, &[], &["U"]);
        assert!(events.iter().any(|e| matches!(e, Event::TagGranted { .. })));
        assert!(game.actions().contains(&Action::Attack { card: units[0] }));
        assert!(find(&game, units[0]).tags.contains("haste"));
        let events = end(&mut game);
        assert_eq!(find(&game, units[0]).tags.contains("haste"), stays);
        assert_eq!(find(&game, units[0]).values["attack"] == 3, stays);
        let changed = |e: &Event| {
            matches!(
                e,
                Event::ValueChanged {
                    before: 3,
                    after: 1,
                    ..
                }
            )
        };
        assert_eq!(events.iter().any(changed), !stays);
    }
}

/// 置き換える効果は後のものが残り、増減はその後に足す。
#[test]
fn later_replacements_win() {
    let field = json!({"zone": "field"});
    let modify = |kind: &str, n: i64| json!({"op": "modify", "cards": field, "value": "attack", kind: n, "until": "leaves"});
    let ops = json!([modify("add", 2), modify("set", 7), modify("set", 4)]);
    let (game, units, _) = cast(&ops, &[], &["U"]);
    assert_eq!(find(&game, units[0]).values["attack"], 6);
}

/// 後から始まった置き換えが、場にある間の置き換えより優先される。
#[test]
fn replacements_are_ordered_with_continuous_ones() {
    let field = json!({"zone": "field"});
    let gives = json!([{"cards": field, "value": "attack", "set": 7}]);
    let l = unit("L", &json!({"while_in_play": gives}));
    let modify =
        json!([{"op": "modify", "cards": field, "value": "attack", "set": 4, "until": "leaves"}]);
    let (game, units, _) = cast(&modify, &[l], &["U", "L"]);
    assert_eq!(find(&game, units[0]).values["attack"], 4);
    let other = find(&game, units[1]).values["attack"];
    assert_eq!(other, 4);
}

#[test]
fn moving_to_the_top_and_revealing() {
    let field = json!({"zone": "field"});
    let ops = json!([
        {"op": "reveal", "cards": field},
        {"op": "move", "cards": field, "to": "deck", "position": "top"},
        {"op": "draw", "from": "deck", "to": "hand", "count": 1}
    ]);
    let (game, units, events) = cast(&ops, &[], &["U"]);
    assert_eq!(zone(&game, P0, "hand"), units);
    let revealed =
        |e: &Event| matches!(e, Event::CardRevealed { card, player: P0 } if card.id == units[0]);
    assert!(events.iter().any(revealed));

    let ops = json!([{"op": "move", "cards": field, "to": "deck"}]);
    let (game, units, _) = cast(&ops, &[], &["U"]);
    assert_eq!(zone(&game, P0, "deck").last(), Some(&units[0]));
}

#[test]
fn full_zones_send_cards_elsewhere() {
    // 場は 3 枚まで。あふれたカードは捨て札へ
    let make = |to: &str, n: i64| json!([{"op": "create", "card": "U", "to": to, "count": n}]);
    let (game, _, events) = cast(&make("field", 4), &[], &["U"]);
    let missing = |e: &Event| matches!(e, Event::CreateFailed { .. });
    assert!(!events.iter().any(missing));
    assert_eq!(cards(&game, P0, "field").len(), 3);
    assert_eq!(cards(&game, P0, "discard").len(), 3, "作った 2 枚と呪文");

    // 代わりの行き先がなければ、作れない分を知らせる
    let (game, _, events) = cast(&make("side", 3), &[], &[]);
    assert_eq!(cards(&game, P0, "side").len(), 1);
    let failed: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::CreateFailed { count, .. } => Some(*count),
            _ => None,
        })
        .collect();
    assert_eq!(failed, [2]);
}

#[test]
fn created_cards_are_hidden_like_moved_cards() {
    let ops = json!([
        {"op": "create", "card": "U", "to": "hand"},
        {"op": "create", "card": "U", "to": "side"}
    ]);
    let (game, _, events) = cast(&ops, &[], &[]);
    for (player, expected) in [(P0, [true, true]), (P1, [false, true])] {
        let seen: Vec<bool> = game
            .visible_events(&events, player)
            .iter()
            .filter_map(|e| match e {
                Event::CardCreated { card, .. } => Some(card.is_some()),
                _ => None,
            })
            .collect();
        assert_eq!(seen, expected);
    }
}

// ---------------------------------------------------------------- ターン

#[test]
fn a_phase_is_skipped_once() {
    let ops = json!([{"op": "skip_phase", "player": "opponent", "phase": "main"}]);
    let (mut game, _, _) = cast(&ops, &[], &[]);
    let events = end(&mut game);
    let skipped =
        |e: &Event| matches!(e, Event::PhaseSkipped { player: P1, phase } if phase == "main");
    assert!(events.iter().any(skipped));
    assert_eq!((game.state().turn, game.decision_player()), (3, Some(P0)));
    end(&mut game);
    assert_eq!((game.state().turn, game.decision_player()), (4, Some(P1)));
}

#[test]
fn a_turn_can_end_early() {
    let (game, _, events) = cast(&json!([{"op": "end_turn"}, gem(1)]), &[], &[]);
    assert_eq!((game.state().turn, game.decision_player()), (2, Some(P1)));
    assert_eq!(value(&game, P0, "gem"), 1, "残りの処理は行う");
    assert_eq!(cards(&game, P0, "discard").len(), 1);
    let ended = |e: &Event| matches!(e, Event::PhaseStarted { phase, .. } if phase == "end");
    assert!(!events.iter().any(ended));

    // 開始時の処理で終えると、残りのフェーズは始まらない。次のターンには残らない
    let mut r = rules();
    let first = json!({"equal": ["turn", 1]});
    r["phases"][0]["on_start"] =
        json!([{"op": "if", "condition": first, "then": [{"op": "end_turn"}]}]);
    let game = start_rules(r, &[], [&[], &[]]);
    let state = game.state();
    assert_eq!((state.turn, state.phase.as_str()), (2, "main"));
}

#[test]
fn extra_turns_return_to_the_usual_order() {
    let turns = |player: &str| {
        let ops = json!([{"op": "extra_turn", "player": player}]);
        let (mut game, _, _) = cast(&ops, &[], &[]);
        (0..4)
            .map(|_| {
                end(&mut game);
                game.decision_player().unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(turns("you"), [P0, P1, P0, P1]);
    assert_eq!(turns("opponent"), [P1, P1, P0, P1]);
}

#[test]
fn effects_can_end_the_match() {
    for (winner, expected) in [("you", Some(P0)), ("opponent", Some(P1)), ("none", None)] {
        let ops = json!([{"op": "end_match", "winner": winner, "id": "x", "name": "X"}, gem(1)]);
        let (game, _, _) = cast(&ops, &[], &[]);
        let result = game.result().unwrap();
        assert_eq!(result.winner, expected);
        assert!(matches!(&result.reason, EndReason::Rule { id, .. } if id == "x"));
        assert_eq!(value(&game, P0, "gem"), 0);
        assert!(game.state().effects.is_empty());
        assert_eq!(cards(&game, P0, "hand").len(), 1, "使う途中のカードは戻る");
    }
}

/// 勝敗の確認は、処理の途中では行わない。
#[test]
fn checks_wait_for_the_end_of_an_effect() {
    let damage = |op: &str| json!({"op": op, "to": "opponent", "amount": 20});
    let (game, ..) = cast(&json!([damage("damage"), damage("heal")]), &[], &[]);
    assert_eq!(game.result(), None);
}

// ---------------------------------------------------------------- 選択

#[test]
fn looking_at_the_top_cards() {
    for (rest, expected) in [("top", [0, 2, 3, 4, 5]), ("bottom", [3, 4, 5, 0, 2])] {
        let ops = json!([{"op": "look_and_move", "from": "deck", "look": 3, "to": "hand",
            "count": 2, "up_to": true, "rest": rest}]);
        let mut game = start(&[simple(&ops)], [&["S"], &[]]);
        let deck = zone(&game, P0, "deck");
        let (spell, _) = play(&mut game, "S");
        let Some(ChoiceView::LookedCard {
            cards, remaining, ..
        }) = game.state().choice
        else {
            panic!("見ていない");
        };
        assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), deck[..3]);
        assert_eq!(remaining, 2);
        assert!(game.view(P0).choice.is_some());
        assert_eq!(game.view(P1).choice, None, "相手には見えない");
        assert_eq!(game.state().effects[0].card.id, spell);
        choose(&mut game, deck[1]);
        act(&mut game, &Action::Done);
        assert_eq!(zone(&game, P0, "hand"), [deck[1]]);
        assert_eq!(zone(&game, P0, "deck"), expected.map(|i| deck[i]));
    }
}

#[test]
fn looking_without_up_to_must_take_all() {
    let ops = json!([{"op": "look_and_move", "from": "deck", "look": 2, "to": "hand", "count": 9}]);
    let mut game = start(&[simple(&ops)], [&["S"], &[]]);
    let deck = zone(&game, P0, "deck");
    play(&mut game, "S");
    assert!(!game.actions().contains(&Action::Done));
    assert!(!game.actions().contains(&Action::Cancel));
    choose(&mut game, deck[1]);
    choose(&mut game, deck[0]);
    assert_eq!(game.state().choice, None);
    assert_eq!(zone(&game, P0, "hand"), [deck[1], deck[0]]);
}

#[test]
fn looking_ends_at_the_count() {
    let ops = json!([{"op": "look_and_move", "from": "deck", "look": 3, "to": "hand", "count": 1}]);
    let mut game = start(&[simple(&ops)], [&["S"], &[]]);
    let deck = zone(&game, P0, "deck");
    play(&mut game, "S");
    choose(&mut game, deck[2]);
    assert_eq!(game.state().choice, None);
    assert_eq!(zone(&game, P0, "hand"), [deck[2]]);
}

#[test]
fn choosing_in_the_middle_of_an_effect() {
    let ops = json!([
        {"op": "choose", "player": "opponent", "cards": {"zone": "field"}, "count": 2,
            "do": [{"op": "mark", "cards": "it", "mark": "m", "amount": 1}, gem(1)]},
        gem(10)
    ]);
    let (mut game, units, _) = cast(&ops, &[], &["U", "U", "U"]);
    assert_eq!(game.decision_player(), Some(P1));
    let choice = game.view(P0).choice;
    assert!(matches!(
        choice,
        Some(ChoiceView::Card {
            card: Some(_),
            remaining: 2
        })
    ));
    choose(&mut game, units[2]);
    assert!(
        !game
            .actions()
            .contains(&Action::ChooseCard { card: units[2] })
    );
    assert_eq!(value(&game, P0, "gem"), 0);
    choose(&mut game, units[0]);
    let marked = units.iter().map(|&u| !find(&game, u).marks.is_empty());
    assert_eq!(marked.collect::<Vec<_>>(), [true, false, true]);
    assert_eq!(value(&game, P0, "gem"), 12);
    assert_eq!(game.decision_player(), Some(P0));
}

#[test]
fn random_picks_different_cards() {
    let ops = json!([{"op": "random", "cards": {"zone": "field"}, "count": 2,
        "do": [{"op": "mark", "cards": "it", "mark": "m", "amount": 1}]}]);
    let (game, units, _) = cast(&ops, &[], &["U", "U", "U"]);
    let marked = units
        .iter()
        .filter(|&&u| find(&game, u).marks.get("m") == Some(&1));
    assert_eq!(marked.count(), 2);
}

#[test]
fn targets_are_chosen_group_by_group() {
    let units = json!({"zone": "field", "type": "unit"});
    let on_use = json!({
        "targets": [
            {"cards": units, "players": "opponent", "count": 2, "up_to": true},
            {"cards": units}
        ],
        "do": [
            {"op": "damage", "to": {"targets": 0}, "amount": 2},
            {"op": "mark", "cards": {"targets": 1}, "mark": "m", "amount": 1}
        ]
    });
    let mut game = start(&[spell("S", &on_use)], [&["U", "U", "S"], &[]]);
    let a = play(&mut game, "U").0;
    let b = play(&mut game, "U").0;
    let before = game.clone();
    let (s, events) = play(&mut game, "S");
    assert!(events.is_empty());
    let target = |remaining| Some(ChoiceView::Target { card: s, remaining });
    assert_eq!(game.state().choice, target(2));
    assert_eq!(game.view(P0).choice, target(2));
    assert_eq!(game.view(P1).choice, None, "使う途中のカードは見えない");
    choose(&mut game, a);
    assert_eq!(game.state().choice, target(1));
    assert!(!game.actions().contains(&Action::ChooseCard { card: a }));
    assert!(
        game.actions()
            .contains(&Action::ChoosePlayer { player: P1 })
    );
    act(&mut game, &Action::Done);
    // 別の項目では、同じカードも選べる
    assert_eq!(game.state().choice, target(1));
    assert!(!game.actions().contains(&Action::Done));
    assert!(game.actions().contains(&Action::ChooseCard { card: a }));
    let mut cancelled = game.clone();
    act(&mut cancelled, &Action::Cancel);
    assert_eq!(cancelled, before);
    choose(&mut game, b);
    assert_eq!(find(&game, a).values["health"], 3);
    assert!(find(&game, a).marks.is_empty());
    assert_eq!(find(&game, b).values["health"], 5);
    assert_eq!(find(&game, b).marks["m"], 1);
    assert_eq!(value(&game, P1, "life"), 20);
}

/// 一度場を離れたカードは、戻ってきても対象ではない（spec 4.3）。
#[test]
fn a_card_that_came_back_is_no_longer_a_target() {
    let on_use = json!({"targets": [{"cards": {"zone": "field"}, "count": 2}], "do": [
        {"op": "choose", "cards": "targets", "count": 1, "do": [
            {"op": "move", "cards": "it", "to": "hand"},
            {"op": "move", "cards": "it", "to": "field"}
        ]},
        {"op": "damage", "to": "targets", "amount": 1}
    ]});
    let mut game = start(&[spell("S", &on_use)], [&["U", "U", "S"], &[]]);
    let a = play(&mut game, "U").0;
    let b = play(&mut game, "U").0;
    play(&mut game, "S");
    choose(&mut game, a);
    choose(&mut game, b);
    choose(&mut game, a);
    assert_eq!(find(&game, a).values["health"], 5);
    assert_eq!(find(&game, b).values["health"], 4);
}

#[test]
fn players_can_be_targets() {
    let on_use = json!({"targets": [{"players": "all"}], "do": [
        {"op": "add", "player": "targets", "value": "gem", "amount": 3},
        {"op": "damage", "to": "targets", "amount": 1}
    ]});
    let mut game = start(&[spell("S", &on_use)], [&["S"], &[]]);
    play(&mut game, "S");
    act(&mut game, &Action::ChoosePlayer { player: P1 });
    assert_eq!(value(&game, P0, "gem"), 0);
    assert_eq!(value(&game, P1, "gem"), 3);
    assert_eq!(value(&game, P1, "life"), 19);
}

#[test]
fn only_possible_modes_are_offered() {
    let needs = |n: usize| json!({"name": "n", "targets": [{"cards": {"zone": "field"}, "count": n}], "do": []});
    let free = json!({"name": "free", "do": [gem(1)]});
    let on_use = json!({"modes": [needs(1), free, needs(2)]});
    let mut game = start(&[spell("S", &on_use)], [&["S"], &[]]);
    play(&mut game, "S");
    let modes = ["n", "free", "n"].map(String::from).to_vec();
    assert!(matches!(game.state().choice, Some(ChoiceView::Mode { modes: m, .. }) if m == modes));
    let expected = [
        Action::ChooseMode { mode: 1 },
        Action::Cancel,
        Action::Concede,
    ];
    assert_eq!(game.actions(), expected);
    act(&mut game, &Action::ChooseMode { mode: 1 });
    assert_eq!(value(&game, P0, "gem"), 1);

    let mut game = start(&[spell("S", &json!({"modes": [needs(1)]}))], [&["S"], &[]]);
    let action = use_action(&game, "S");
    let Err(Error::ActionNotAvailable { reason, .. }) = game.apply(P0, &action) else {
        panic!("使えた");
    };
    assert_eq!(reason, Reason::NoTarget);
}

#[test]
fn a_used_card_cannot_target_itself() {
    let on_use = json!({"targets": [{"cards": {"zone": "hand", "of": "you"}}],
        "do": [{"op": "move", "cards": "targets", "to": "side"}]});
    let mut game = start(&[spell("S", &on_use)], [&["S", "S"], &[]]);
    let hand = zone(&game, P0, "hand");
    play(&mut game, "S");
    assert!(
        !game
            .actions()
            .contains(&Action::ChooseCard { card: hand[0] })
    );
    choose(&mut game, hand[1]);
    assert_eq!(zone(&game, P0, "side"), [hand[1]]);
}

// ---------------------------------------------------------------- 誘発

/// 自分の宝石を増やす誘発だけを持つユニット。
fn watcher(id: &str, when: &Value, amount: i64) -> Value {
    let mut trigger = when.clone();
    trigger["do"] = json!([gem(amount)]);
    unit(id, &json!({"triggers": [trigger]}))
}

#[test]
fn units_that_leave_together_see_each_other() {
    let leaves = json!({"when": "moved", "from": "field", "who": "others"});
    let w = watcher("W", &leaves, 1);
    let all = json!({"zone": "field"});
    let together = json!([{"op": "move", "cards": all, "to": "discard"}]);
    let (game, ..) = cast(&together, std::slice::from_ref(&w), &["W", "W"]);
    assert_eq!(value(&game, P0, "gem"), 2);

    // 別々の処理で離れたなら、先に離れたほうは後のほうを見ていない
    let one = json!({"op": "random", "cards": all, "count": 1,
        "do": [{"op": "move", "cards": "it", "to": "discard"}]});
    let (game, ..) = cast(&json!([one, one]), &[w], &["W", "W"]);
    assert_eq!(value(&game, P0, "gem"), 1);
}

#[test]
fn triggers_check_who_and_what() {
    for (when, expected) in [
        (json!({"when": "moved", "to": "field"}), 1),
        (json!({"when": "moved", "to": "field", "who": "others"}), 2),
        (json!({"when": "moved", "to": "field", "who": "any"}), 3),
        (
            json!({"when": "moved", "to": "field", "who": "any", "of": "opponent"}),
            1,
        ),
        (
            json!({"when": "moved", "to": "field", "who": "any", "tag": "fire"}),
            1,
        ),
        (
            json!({"when": "moved", "to": "field", "who": "any", "type": "spell"}),
            0,
        ),
        (
            json!({"when": "moved", "from": "deck", "to": "field", "who": "any"}),
            0,
        ),
        (json!({"when": "moved", "to": "hand", "who": "any"}), 0),
        (json!({"when": "used", "who": "any", "type": "spell"}), 0),
        (json!({"when": "used", "who": "others"}), 2),
        (json!({"when": "damaged", "who": "any"}), 0),
        (json!({"when": "attacks", "who": "any"}), 0),
        (json!({"when": "phase_start", "phase": "main"}), 0),
        (json!({"when": "phase_end", "phase": "main"}), 1),
        (json!({"when": "phase_end", "phase": "end"}), 1),
        (
            json!({"when": "phase_start", "phase": "main", "of": "opponent"}),
            1,
        ),
        (
            json!({"when": "phase_start", "phase": "end", "of": "all"}),
            1,
        ),
    ] {
        let fire = unit("F", &json!({"tags": ["fire"]}));
        let mut game = start(&[watcher("W", &when, 1), fire], [&["W", "F"], &["U"]]);
        play(&mut game, "W");
        play(&mut game, "F");
        end(&mut game);
        play(&mut game, "U");
        assert_eq!(value(&game, P0, "gem"), expected, "{when}");
    }
}

#[test]
fn using_and_moving_are_different() {
    let draw = simple(&json!([{"op": "draw", "from": "deck", "to": "hand", "count": 2}]));
    for (when, expected) in [("used", 1), ("moved", 3)] {
        let w = watcher("W", &json!({"when": when, "who": "others"}), 1);
        let mut game = start(&[w, draw.clone()], [&["W", "S"], &[]]);
        play(&mut game, "W");
        play(&mut game, "S");
        assert_eq!(value(&game, P0, "gem"), expected, "{when}");
    }
}

#[test]
fn fighting_triggers() {
    // 攻撃した側の `attacks` と、双方の `damaged`。`it` は相手のカードも指せる
    let mark = json!([{"op": "mark", "cards": "it", "mark": "m", "amount": 1}]);
    let attacks = json!([{"when": "attacks", "do": [gem(1)]}]);
    let damaged = json!([{"when": "damaged", "who": "any", "do": mark}]);
    let a = unit("A", &json!({"triggers": attacks, "tags": ["haste"]}));
    let d = unit("D", &json!({"triggers": damaged}));
    let mut game = start(&[a, d], [&["D"], &["A"]]);
    let d = play(&mut game, "D").0;
    end(&mut game);
    let a = play(&mut game, "A").0;
    act(&mut game, &Action::Attack { card: a });
    choose(&mut game, d);
    assert_eq!(value(&game, P1, "gem"), 1);
    assert_eq!(
        (find(&game, a).marks["m"], find(&game, d).marks["m"]),
        (1, 1)
    );
}

#[test]
fn triggers_choose_first_and_resolve_in_order() {
    // 両方の対象を選んでから、先に場に出たものから行う
    let trigger = |amount: i64| {
        json!([{"when": "phase_end", "phase": "main",
            "targets": [{"cards": {"zone": "field", "of": "opponent"}}],
            "do": [{"op": "damage", "to": "targets", "amount": amount}, gem(1)]}])
    };
    let a = unit("A", &json!({"triggers": trigger(5)}));
    let b = unit("B", &json!({"triggers": trigger(1)}));
    let mut game = start(&[a, b], [&["B", "A"], &["U", "U"]]);
    end(&mut game);
    let u = play(&mut game, "U").0;
    play(&mut game, "U");
    end(&mut game);
    let a = play(&mut game, "A").0;
    let b = play(&mut game, "B").0;
    end(&mut game);
    let target = |card| Some(ChoiceView::Target { card, remaining: 1 });
    assert_eq!(game.state().choice, target(a));
    assert_eq!(game.view(P1).choice, target(a), "誘発は公開されている");
    assert!(!game.actions().contains(&Action::Cancel));
    choose(&mut game, u);
    assert_eq!(game.state().choice, target(b));
    let waiting = game.state().effects;
    assert_eq!(waiting.len(), 1);
    assert_eq!((waiting[0].card.id, waiting[0].player), (a, P0));
    let events = choose(&mut game, u);
    let order: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Triggered { card, .. } => Some(("triggered", card.id)),
            Event::TargetsLost { card, .. } => Some(("lost", card.id)),
            _ => None,
        })
        .collect();
    assert_eq!(order, [("triggered", a), ("lost", b)]);
    assert_eq!(value(&game, P0, "gem"), 1);
}

#[test]
fn a_trigger_without_enough_targets_does_nothing() {
    let trigger = json!([{"when": "moved", "to": "field",
        "targets": [{"cards": {"zone": "field", "other": true}}], "do": [gem(1)]}]);
    let a = unit("A", &json!({"triggers": trigger}));
    let mut game = start(&[a], [&["A", "A"], &[]]);
    let (first, events) = play(&mut game, "A");
    assert_eq!(game.state().choice, None);
    assert!(!events.iter().any(|e| matches!(e, Event::Triggered { .. })));
    play(&mut game, "A");
    choose(&mut game, first);
    assert_eq!(value(&game, P0, "gem"), 1);
}

#[test]
fn endless_effects_are_stopped() {
    // ダメージを受けるたびに、自分にダメージを与えて回復する
    let loops = json!([{"when": "damaged", "do": [
        {"op": "damage", "to": "self", "amount": 1},
        {"op": "heal", "to": "self", "amount": 1}
    ]}]);
    let a = unit("A", &json!({"triggers": loops}));
    let s = simple(&json!([{"op": "damage", "to": {"zone": "field"}, "amount": 1}]));
    let mut game = start(&[a, s], [&["A", "S"], &[]]);
    let a = play(&mut game, "A").0;
    let before = game.clone();
    let action = use_action(&game, "S");
    let Err(Error::ProcessingLimit { limit, cards }) = game.apply(P0, &action) else {
        panic!("止まらない");
    };
    assert_eq!(limit, params::int("P-005"));
    assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), [a]);
    assert_eq!(game, before);
    end(&mut game);
}

// ---------------------------------------------------------------- 場にある間の効果・攻撃

#[test]
fn continuous_effects_reach_only_matching_cards() {
    let gives = json!([
        {"cards": {"zone": "field", "of": "you", "other": true}, "value": "attack", "add": 1},
        {"cards": {"zone": "field", "tag": "fire"}, "value": "attack", "add": 10},
        {"cards": "self", "tag": "haste"}
    ]);
    let l = unit("L", &json!({"while_in_play": gives}));
    let f = unit("F", &json!({"tags": ["fire"]}));
    let mut game = start(&[l, f], [&["L", "U", "F"], &["U", "F"]]);
    let leader = play(&mut game, "L").0;
    let mut ids = vec![leader, play(&mut game, "U").0, play(&mut game, "F").0];
    assert!(game.actions().contains(&Action::Attack { card: leader }));
    assert!(!game.actions().contains(&Action::Attack { card: ids[1] }));
    end(&mut game);
    ids.extend([play(&mut game, "U").0, play(&mut game, "F").0]);
    let attacks = ids.iter().map(|&id| find(&game, id).values["attack"]);
    assert_eq!(attacks.collect::<Vec<_>>(), [1, 2, 12, 1, 11]);
    // 手札にある間は働かない
    let l = unit("L", &json!({"while_in_play": gives}));
    let mut game = start(&[l], [&["L", "U"], &[]]);
    let u = play(&mut game, "U").0;
    assert_eq!(find(&game, u).values["attack"], 1);
    let events = play(&mut game, "L").1;
    let raised = |e: &Event| {
        matches!(
            e,
            Event::ValueChanged {
                before: 1,
                after: 2,
                ..
            }
        )
    };
    assert_eq!(events.iter().filter(|e| raised(e)).count(), 1);
}

#[test]
fn guards_must_be_attacked_first() {
    let guard = unit("G", &json!({"tags": ["guard"]}));
    let haste = unit("H", &json!({"tags": ["haste"]}));
    let mut game = start(&[guard, haste], [&["G", "U"], &["H"]]);
    let g = play(&mut game, "G").0;
    let u = play(&mut game, "U").0;
    end(&mut game);
    let h = play(&mut game, "H").0;
    act(&mut game, &Action::Attack { card: h });
    let expected = [
        Action::ChooseCard { card: g },
        Action::Cancel,
        Action::Concede,
    ];
    assert_eq!(game.actions(), expected);
    act(&mut game, &Action::Cancel);
    end(&mut game);
    // 守護のいない相手には、どこにでも攻撃できる
    act(&mut game, &Action::Attack { card: u });
    assert!(
        game.actions()
            .contains(&Action::ChoosePlayer { player: P1 })
    );
    assert!(game.actions().contains(&Action::ChooseCard { card: h }));
}

/// 状態の確認で離れたカードによって、ほかのカードも倒れる。
#[test]
fn checks_repeat_until_nothing_changes() {
    let gives = json!([{"cards": {"zone": "field", "other": true}, "value": "health", "add": 5}]);
    let l = unit("L", &json!({"while_in_play": gives}));
    let ops = json!([{"op": "damage", "to": {"zone": "field"}, "amount": 6}]);
    let (game, units, _) = cast(&ops, &[l], &["U", "L"]);
    assert_eq!(zone(&game, P0, "field"), []);
    assert_eq!(zone(&game, P0, "discard")[1..], [units[1], units[0]]);
}

/// 行動に `move_self` がなければ、使ったカードは手札に残る。
#[test]
fn a_card_can_stay_where_it_is() {
    let mut r = rules();
    r["actions"]["cast"]["do"] = json!([{"op": "card_effect"}]);
    let count = json!([{"op": "set", "value": "gem", "amount": {"cards_in": "hand"}}]);
    let mut game = start_rules(r, &[simple(&count)], [&["S"], &[]]);
    let s = play(&mut game, "S").0;
    assert_eq!(zone(&game, P0, "hand"), [s]);
    assert_eq!(value(&game, P0, "gem"), 1);
    let (game, ..) = cast(&count, &[], &[]);
    assert_eq!(
        value(&game, P0, "gem"),
        0,
        "移るカードは、処理の間は手札にない"
    );
}

// ---------------------------------------------------------------- 定義の誤り

fn issues(rules: &Value, card: &Value) -> Vec<String> {
    let cards = json!({"cards": [card]}).to_string();
    match Definition::from_json(&rules.to_string(), &cards) {
        Ok(_) => Vec::new(),
        Err(Error::InvalidDefinition { issues }) => issues.into_iter().map(|i| i.path).collect(),
        Err(e) => panic!("{e}"),
    }
}

/// カードや対象の指定は、それがあるところだけで書ける。
#[test]
fn references_need_something_to_refer_to() {
    let mark = |cards: Value| json!({"op": "mark", "cards": cards, "mark": "m", "amount": 1});
    let add = |player: &str| json!({"op": "add", "player": player, "value": "gem", "amount": 1});
    let target = json!([{"cards": {"zone": "field"}}]);
    let used = |targets: &Value, op: Value| spell("S", &json!({"targets": targets, "do": [op]}));
    let trigger = |op: Value| unit("A", &json!({"triggers": [{"when": "used", "do": [op]}]}));
    let none = json!([]);
    for (card, ok) in [
        (used(&none, mark(json!("self"))), true),
        (used(&none, mark(json!("it"))), false),
        (used(&none, mark(json!("targets"))), false),
        (used(&none, mark(json!({"targets": 0}))), false),
        (used(&target, mark(json!("targets"))), true),
        (used(&target, mark(json!({"targets": 0}))), true),
        (used(&target, mark(json!({"targets": 1}))), false),
        (used(&none, add("self")), false),
        (trigger(mark(json!("it"))), true),
        (trigger(add("it")), false),
    ] {
        assert_eq!(issues(&rules(), &card).is_empty(), ok, "{card}");
    }

    let plain = unit("A", &json!({}));
    let all = json!({"zone": "field", "other": true});
    let nested =
        json!({"op": "if", "condition": {"equal": [1, 1]}, "then": [{"op": "card_effect"}]});
    for (op, in_phase, in_action) in [
        (mark(json!("self")), false, true),
        (mark(all), false, true),
        (nested, false, false),
        (json!({"op": "card_effect"}), false, true),
        (gem(1), true, true),
    ] {
        let mut r = rules();
        r["phases"][0]["on_start"] = json!([op]);
        assert_eq!(issues(&r, &plain).is_empty(), in_phase, "{op}");
        let mut r = rules();
        r["actions"]["play"]["do"]
            .as_array_mut()
            .unwrap()
            .push(op.clone());
        assert_eq!(issues(&r, &plain).is_empty(), in_action, "{op}");
    }
}

/// 書いても働かない効果は、誤りとして報告する。
#[test]
fn effects_that_never_work_are_reported() {
    let mut r = rules();
    r.as_object_mut().unwrap().remove("play_zones");
    let used = simple(&json!([gem(1)]));
    assert!(issues(&r, &used).is_empty());
    let triggers = json!({"triggers": [{"when": "attacks", "do": [gem(1)]}]});
    let gives = json!({"while_in_play": [{"cards": "self", "tag": "fire"}]});
    for rest in [triggers, gives] {
        assert_eq!(issues(&r, &unit("A", &rest)), ["rules.play_zones"]);
    }
    let mut r = rules();
    r["actions"]["cast"]["do"] = json!([{"op": "move_self", "to": "discard"}]);
    assert_eq!(issues(&r, &used), ["rules.actions"]);
}

#[test]
fn zero_damage_is_not_damage() {
    let w = watcher("W", &json!({"when": "damaged"}), 1);
    for (amount, expected) in [(0, 0), (1, 1)] {
        let ops = json!([{"op": "damage", "to": {"zone": "field"}, "amount": amount}]);
        let (game, ..) = cast(&ops, std::slice::from_ref(&w), &["W"]);
        assert_eq!(value(&game, P0, "gem"), expected);
    }
}

/// 空きのないゾーンの中でも、並べ替えはできる。
#[test]
fn cards_can_be_reordered_in_a_full_zone() {
    let ops = json!([{"op": "move", "cards": {"zone": "field", "tag": "fire"}, "to": "field", "position": "top"}]);
    let fire = unit("F", &json!({"tags": ["fire"]}));
    let (game, units, _) = cast(&ops, &[fire], &["U", "U", "F"]);
    assert_eq!(zone(&game, P0, "field"), [units[2], units[0], units[1]]);
}
