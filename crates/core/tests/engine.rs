//! 受け入れ条件にない、細かい振る舞いのテスト。

use serde_json::{Value, json};
use std::sync::Arc;
use tcg_engine_core::{
    Action, CardId, ChoiceView, Deck, Definition, EndReason, Error, Event, Match, MatchConfig,
    PlayerId, RandomAi, Reason, params,
};

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// 山札 → 手札 1 枚。メインだけのターンで、すぐに攻撃できる。
fn rules() -> Value {
    json!({
        "id": "t", "name": "t", "players": 2,
        "card_types": ["unit"], "card_values": ["attack", "health"], "health": "health",
        "player_values": {
            "life": {"name": "life", "initial": 5},
            "mana": {"name": "mana", "initial": 3, "min": 0, "max": 4}
        },
        "zones": {
            "deck": {"name": "deck", "visible_to": "none"},
            "hand": {"name": "hand", "visible_to": "owner"},
            "field": {"name": "field", "visible_to": "all", "capacity": 2},
            "discard": {"name": "discard", "visible_to": "all"}
        },
        "deck_zone": "deck",
        "setup": [{"players": "all", "do": [{"op": "draw", "from": "deck", "to": "hand", "count": 4}]}],
        "phases": [{"id": "main", "name": "main", "actions": ["play"], "attack": true}],
        "actions": {"play": {"name": "play", "from": "hand", "card_type": "unit", "pay_cost": true,
            "do": [{"op": "move_self", "to": "field"}]}},
        "attack": {"zone": "field", "power": "attack", "target_zone": "field", "target_player": "life",
            "damage": "mutual", "per_turn": 1, "wait_a_turn": false},
        "checks": [
            {"check": "move_cards", "zone": "field", "value": "health", "at_most": 0, "to": "discard"},
            {"check": "lose", "value": "life", "at_most": 0, "id": "life", "name": "life"},
            {"check": "lose_on_failed_draw", "id": "deck", "name": "deck"}
        ]
    })
}

fn cards() -> String {
    json!({"cards": [
        {"id": "A", "name": "a", "type": "unit", "cost": {"mana": 1}, "values": {"attack": 2, "health": 3}},
        {"id": "B", "name": "b", "type": "unit", "values": {"attack": 3, "health": 2}}
    ]})
    .to_string()
}

fn deck(card: &str, count: usize) -> Deck {
    Deck {
        name: card.into(),
        cards: vec![card.into(); count],
    }
}

fn try_new(rules: &Value, decks: &[Deck], config: &MatchConfig) -> Result<Match, Error> {
    let definition = Definition::from_json(&rules.to_string(), &cards()).unwrap();
    Match::new(Arc::new(definition), decks, config).map(|(game, _)| game)
}

fn start(rules: &Value, a: Deck, b: Deck) -> Match {
    let config = MatchConfig {
        seed: 1,
        first: Some(P0),
    };
    try_new(rules, &[a, b], &config).unwrap()
}

fn act(game: &mut Match, action: &Action) -> Vec<Event> {
    let player = game.decision_player().unwrap();
    game.apply(player, action).unwrap()
}

fn zone(game: &Match, player: PlayerId, zone: &str) -> Vec<CardId> {
    let cards = game.state().players[player.0].zones[zone].cards.clone();
    cards.unwrap().iter().map(|c| c.id).collect()
}

fn play(card: CardId) -> Action {
    Action::UseCard {
        action: "play".into(),
        card,
    }
}

fn play_first(game: &mut Match) -> CardId {
    let card = zone(game, game.decision_player().unwrap(), "hand")[0];
    act(game, &play(card));
    card
}

fn reason(game: &mut Match, action: &Action) -> Reason {
    let before = game.clone();
    let player = game.decision_player().unwrap();
    let Err(Error::ActionNotAvailable { reason, .. }) = game.apply(player, action) else {
        panic!("{action:?} が受け付けられた");
    };
    assert_eq!(*game, before);
    reason
}

#[test]
fn unavailable_actions_tell_why() {
    let mut game = start(&rules(), deck("A", 10), deck("B", 10));
    let first = play_first(&mut game);
    play_first(&mut game);
    let hand = zone(&game, P0, "hand")[0];
    let full = Reason::ZoneFull {
        zone: "field".into(),
    };
    assert_eq!(reason(&mut game, &play(hand)), full);
    assert!(!game.actions().contains(&play(hand)));
    assert_eq!(reason(&mut game, &play(first)), Reason::WrongCard);
    assert_eq!(reason(&mut game, &Action::Cancel), Reason::NoChoicePending);
    assert_eq!(
        reason(&mut game, &Action::Attack { card: hand }),
        Reason::WrongCard
    );

    act(&mut game, &Action::Attack { card: first });
    assert_eq!(reason(&mut game, &Action::EndPhase), Reason::ChoicePending);
    let wrong = Action::ChoosePlayer { player: P0 };
    assert_eq!(reason(&mut game, &wrong), Reason::NotAnOption);
    act(&mut game, &Action::ChoosePlayer { player: P1 });
    let again = Action::Attack { card: first };
    assert_eq!(reason(&mut game, &again), Reason::AlreadyAttacked);
}

#[test]
fn attack_needs_a_target_and_a_phase() {
    let mut r = rules();
    r["attack"].as_object_mut().unwrap().remove("target_player");
    let mut game = start(&r, deck("A", 10), deck("B", 10));
    let card = play_first(&mut game);
    assert_eq!(
        reason(&mut game, &Action::Attack { card }),
        Reason::NoTarget
    );

    let mut r = rules();
    r["phases"][0]["attack"] = false.into();
    let mut game = start(&r, deck("A", 10), deck("B", 10));
    let card = play_first(&mut game);
    assert_eq!(
        reason(&mut game, &Action::Attack { card }),
        Reason::WrongPhase
    );
    assert!(!game.actions().contains(&Action::Attack { card }));

    let mut r = rules();
    r["phases"][0].as_object_mut().unwrap().remove("actions");
    let mut game = start(&r, deck("A", 10), deck("B", 10));
    let card = zone(&game, P0, "hand")[0];
    assert_eq!(reason(&mut game, &play(card)), Reason::WrongPhase);
}

#[test]
fn units_wait_a_turn_when_the_rule_says_so() {
    let mut r = rules();
    r["attack"]["wait_a_turn"] = true.into();
    let mut game = start(&r, deck("A", 10), deck("B", 10));
    let card = play_first(&mut game);
    assert_eq!(
        reason(&mut game, &Action::Attack { card }),
        Reason::JustEntered
    );
    act(&mut game, &Action::EndPhase);
    act(&mut game, &Action::EndPhase);
    assert!(game.actions().contains(&Action::Attack { card }));
}

/// A（2/3）と B（3/2）は相打ちになり、同時に捨て札に移る。
#[test]
fn units_die_together_and_only_the_attacker_deals_damage_when_told() {
    for (kind, attacker_dies) in [("mutual", true), ("attacker", false)] {
        let mut r = rules();
        r["attack"]["damage"] = kind.into();
        let mut game = start(&r, deck("A", 10), deck("B", 10));
        let a = play_first(&mut game);
        act(&mut game, &Action::EndPhase);
        let b = play_first(&mut game);
        act(&mut game, &Action::EndPhase);
        act(&mut game, &Action::Attack { card: a });
        act(&mut game, &Action::ChooseCard { card: b });
        assert_eq!(zone(&game, P1, "discard"), [b]);
        assert_eq!(zone(&game, P0, "discard") == [a], attacker_dies, "{kind}");
        assert_eq!(zone(&game, P0, "field").is_empty(), attacker_dies, "{kind}");
    }
}

/// `ready` がなければ攻撃した回数は戻らず、あれば戻る。
#[test]
fn ready_restores_attacks() {
    for ready in [false, true] {
        let mut r = rules();
        r["player_values"]["life"]["initial"] = 100.into();
        if ready {
            r["phases"][0]["on_start"] = json!([{"op": "ready", "zone": "field"}]);
        }
        let mut game = start(&r, deck("A", 10), deck("B", 10));
        let card = play_first(&mut game);
        act(&mut game, &Action::Attack { card });
        act(&mut game, &Action::ChoosePlayer { player: P1 });
        act(&mut game, &Action::EndPhase);
        act(&mut game, &Action::EndPhase);
        assert_eq!(game.actions().contains(&Action::Attack { card }), ready);
    }
}

#[test]
fn cards_are_chosen_one_by_one() {
    let mut r = rules();
    let count = json!({"subtract": [{"cards_in": "hand"}, 2]});
    r["phases"][0]["on_end"] =
        json!([{"op": "choose_and_move", "from": "hand", "to": "discard", "count": count}]);
    let mut game = start(&r, deck("A", 10), deck("B", 10));
    let hand = zone(&game, P0, "hand");
    act(&mut game, &Action::EndPhase);
    for (n, &card) in [(2, &hand[1]), (1, &hand[3])] {
        let choice = ChoiceView::MoveCard {
            from: "hand".into(),
            to: "discard".into(),
            remaining: n,
        };
        assert_eq!(game.state().choice, Some(choice));
        assert_eq!(game.decision_player(), Some(P0));
        assert!(!game.actions().contains(&Action::Cancel));
        act(&mut game, &Action::ChooseCard { card });
    }
    assert_eq!(zone(&game, P0, "hand"), [hand[0], hand[2]]);
    assert_eq!(zone(&game, P0, "discard"), [hand[1], hand[3]]);
    assert_eq!(game.decision_player(), Some(P1));
}

/// 上限と下限を超えた値は、端の値になる。
#[test]
fn player_values_stay_in_range() {
    let mut r = rules();
    r["phases"][0]["on_start"] = json!([
        {"op": "add", "value": "mana", "amount": 5},
        {"op": "set", "value": "life", "amount": {"value": "mana"}}
    ]);
    r["phases"][0]["on_end"] = json!([{"op": "add", "value": "mana", "amount": -9}]);
    let mut game = start(&r, deck("A", 10), deck("B", 10));
    let values = |game: &Match| {
        let v = game.state().players[0].values.clone();
        (v["life"], v["mana"])
    };
    assert_eq!(values(&game), (4, 4));
    act(&mut game, &Action::EndPhase);
    assert_eq!(values(&game), (4, 0));
}

#[test]
fn both_losing_at_once_is_a_draw() {
    let config = MatchConfig::default();
    let game = try_new(&rules(), &[deck("A", 3), deck("B", 3)], &config).unwrap();
    let result = game.result().unwrap();
    assert_eq!(result.winner, None);
    assert!(matches!(&result.reason, EndReason::Rule { id, .. } if id == "deck"));
    let game = try_new(&rules(), &[deck("A", 4), deck("B", 3)], &config).unwrap();
    assert_eq!(game.result().unwrap().winner, Some(P0));
}

#[test]
fn a_full_zone_stops_drawing() {
    let mut r = rules();
    r["zones"]["hand"]["capacity"] = 3.into();
    let definition = Definition::from_json(&r.to_string(), &cards()).unwrap();
    let decks = [deck("A", 10), deck("B", 10)];
    let (game, events) = Match::new(Arc::new(definition), &decks, &MatchConfig::default()).unwrap();
    assert_eq!(zone(&game, P0, "hand").len(), 3);
    assert_eq!(zone(&game, P0, "deck").len(), 7);
    let failed = |e: &&Event| matches!(e, Event::MoveFailed { .. });
    assert_eq!(events.iter().filter(failed).count(), 2);

    // 山札も手札も相手には見えないので、相手の移動の中身だけが隠れる
    for event in game.visible_events(&events, P0) {
        if let Event::CardMoved { player, card, .. } | Event::MoveFailed { player, card, .. } =
            event
        {
            assert_eq!(card.is_some(), player == P0);
        }
    }
}

#[test]
fn bad_settings_are_rejected() {
    let decks = [deck("A", 10), deck("B", 10)];
    let max = params::int("P-052");
    let seeded = |seed: i64| MatchConfig {
        seed: u64::try_from(seed).unwrap(),
        first: None,
    };
    assert!(try_new(&rules(), &decks, &seeded(max)).is_ok());
    let over = try_new(&rules(), &decks, &seeded(max + 1));
    assert!(matches!(over, Err(Error::OutOfRange { item, .. }) if item == "seed"));
    let config = MatchConfig {
        seed: 0,
        first: Some(PlayerId(2)),
    };
    let first = try_new(&rules(), &decks, &config);
    assert!(matches!(first, Err(Error::OutOfRange { item, .. }) if item == "first"));

    let config = MatchConfig::default();
    let unknown = try_new(&rules(), &[deck("A", 10), deck("Z", 1)], &config);
    let expected = Error::UnknownCard {
        player: P1,
        card: "Z".into(),
    };
    assert_eq!(unknown, Err(expected));

    let limit = usize::try_from(params::int("P-003")).unwrap();
    let sized = |n| try_new(&rules(), &[deck("A", limit - 10), deck("B", n)], &config);
    assert!(sized(10).is_ok());
    let actual = limit + 1;
    assert_eq!(sized(11), Err(Error::TooManyCards { limit, actual }));
}

/// 指定がなければ、先攻は種によって変わる。
#[test]
fn first_player_is_random_by_default() {
    let decks = [deck("A", 10), deck("B", 10)];
    let first = |seed| {
        let config = MatchConfig { seed, first: None };
        try_new(&rules(), &decks, &config)
            .unwrap()
            .decision_player()
    };
    let firsts: Vec<_> = (0..20).map(first).collect();
    assert!(firsts.contains(&Some(P0)) && firsts.contains(&Some(P1)));
}

#[test]
fn random_ai_is_reproducible_and_never_concedes() {
    let mut picks = Vec::new();
    for seed in [1, 1, 2] {
        let mut game = start(&rules(), deck("A", 30), deck("B", 30));
        let mut ai = RandomAi::new(seed);
        let mut log = Vec::new();
        while game.result().is_none() && log.len() < 200 {
            let before = game.clone();
            let action = ai.choose(&game).unwrap();
            assert_eq!(game, before);
            assert_ne!(action, Action::Concede);
            act(&mut game, &action);
            log.push(action);
        }
        assert!(log.len() > 10);
        picks.push(log);
    }
    assert_eq!(picks[0], picks[1]);
    assert_ne!(picks[0], picks[2]);

    let mut game = start(&rules(), deck("A", 30), deck("B", 30));
    act(&mut game, &Action::Concede);
    assert_eq!(RandomAi::new(1).choose(&game), Err(Error::NoAction));
}

/// 同じターンに P-009 回選んだ後は、フェーズを終える。次のターンでは数え直す。
#[test]
fn random_ai_ends_the_phase_at_the_limit() {
    let limit = params::int("P-009");
    let mut game = start(&rules(), deck("A", 30), deck("B", 30));
    play_first(&mut game);
    play_first(&mut game);
    let mut ai = RandomAi::new(3);
    let mut others = 0;
    for _ in 0..limit {
        others += i32::from(ai.choose(&game).unwrap() != Action::EndPhase);
    }
    assert!(others > 0);
    for _ in 0..20 {
        assert_eq!(ai.choose(&game), Ok(Action::EndPhase));
    }
    act(&mut game, &Action::EndPhase);
    let next: Vec<_> = (0..20).map(|_| ai.choose(&game).unwrap()).collect();
    assert!(next.iter().any(|a| *a != Action::EndPhase));
}

#[test]
fn errors_have_the_same_code_in_json() {
    let error = Error::NotYourDecision {
        player: P0,
        decision_player: P1,
    };
    let json = serde_json::to_value(&error).unwrap();
    assert_eq!(json["code"], error.code());
    assert!(error.to_string().starts_with("not_your_decision"));
}

/// 開始手順の `first` と `second` は、先攻と後攻だけに行う。選ぶのは、その手順のプレイヤーである。
#[test]
fn setup_can_target_one_player() {
    let mut r = rules();
    r["setup"] = json!([
        {"players": "all", "do": [{"op": "draw", "from": "deck", "to": "hand", "count": 3}]},
        {"players": "first", "do": [{"op": "draw", "from": "deck", "to": "hand", "count": 1}]},
        {"players": "second", "do": [
            {"op": "choose_and_move", "from": "hand", "to": "deck", "count": 1}
        ]}
    ]);
    let mut game = start(&r, deck("A", 10), deck("B", 10));
    assert_eq!(game.decision_player(), Some(P1));
    assert_eq!(game.state().turn, 0);
    let card = zone(&game, P1, "hand")[0];
    act(&mut game, &Action::ChooseCard { card });
    assert_eq!(game.decision_player(), Some(P0));
    assert_eq!(zone(&game, P0, "hand").len(), 4);
    assert_eq!(zone(&game, P1, "hand").len(), 2);
}

#[test]
fn conceding_while_choosing_ends_the_match() {
    let mut game = start(&rules(), deck("A", 10), deck("B", 10));
    let card = play_first(&mut game);
    act(&mut game, &Action::Attack { card });
    act(&mut game, &Action::Concede);
    assert_eq!(game.result().unwrap().winner, Some(P1));
    assert_eq!(game.state().choice, None);
}

/// 引けなかった枚数と、値の変化を、出来事で知らせる。
#[test]
fn events_tell_amounts() {
    let decks = [deck("A", 10), deck("B", 1)];
    let definition = Definition::from_json(&rules().to_string(), &cards()).unwrap();
    let config = MatchConfig::default();
    let (_, events) = Match::new(Arc::new(definition), &decks, &config).unwrap();
    let failed = Event::DrawFailed {
        player: P1,
        count: 3,
    };
    assert!(events.contains(&failed));

    let mut game = start(&rules(), deck("A", 10), deck("B", 10));
    let card = zone(&game, P0, "hand")[0];
    let events = act(&mut game, &play(card));
    let paid = |e: &Event| {
        matches!(e, Event::ValueChanged { value, before: 3, after: 2, cause: Some(c), .. }
            if value == "mana" && c.id == card)
    };
    assert_eq!(events.iter().filter(|e| paid(e)).count(), 1);
    assert_eq!(events.len(), 3);
    // 公開のゾーンに移ったカードは、相手にも見える
    assert_eq!(game.visible_events(&events, P1), events);
    let view = game.view(P1);
    assert!(view.players[0].zones["hand"].cards.is_none());
    assert_eq!(
        view.players[0].zones["field"].cards.as_ref().unwrap().len(),
        1
    );
}

/// 引き算の結果が 0 より小さければ、0 枚として扱う（spec 4.20）。
#[test]
fn subtraction_is_used_for_counts() {
    let mut r = rules();
    let count = json!({"subtract": [{"cards_in": "hand"}, 1]});
    r["phases"][0]["on_start"] =
        json!([{"op": "draw", "from": "deck", "to": "hand", "count": count}]);
    let game = start(&r, deck("A", 10), deck("B", 10));
    assert_eq!(zone(&game, P0, "hand").len(), 7);
    r["phases"][0]["on_start"][0]["count"]["subtract"][1] = 6.into();
    let game = start(&r, deck("A", 10), deck("B", 10));
    assert_eq!(zone(&game, P0, "hand").len(), 4);
}
