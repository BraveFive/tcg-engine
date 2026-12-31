//! 対戦の作成と進行の受け入れテスト（spec 2、4.2〜4.6、4.13、7.2）。

use crate::common::{
    P0, P1, Picker, act, base_rules, card_in, cards, config, deck_of, definition, other,
    play_first, shuffling_rules, start, zone,
};
use serde_json::json;
use tcg_engine_core::{Action, CardId, EndReason, Error, Event, Match, PlayerId, Reason, params};

fn deck_order(game: &Match, player: PlayerId) -> Vec<CardId> {
    zone(game, player, "deck").iter().map(|c| c.id).collect()
}

/// 二つの対戦を同じようにターンの終わりまで進め、混ぜた結果まで一致することを確かめる。
fn assert_same_future(game: &mut Match, reference: &mut Match) {
    let mut reordered = false;
    for _ in 0..4 {
        let next = other(game.decision_player().unwrap());
        let order = deck_order(game, next);
        assert_eq!(
            act(game, &Action::EndPhase),
            act(reference, &Action::EndPhase)
        );
        assert_eq!(game.state(), reference.state());
        reordered |= deck_order(game, next) != order;
    }
    assert!(reordered, "乱数の結果が状態に表れていない");
}

#[test]
fn ac_2_1_02_reading_twice_returns_same_content() {
    let mut game = start(&shuffling_rules(), "SWORD", "WALL");
    let mut picker = Picker::new(5);
    for _ in 0..30 {
        assert_eq!(game.result(), None, "対戦の途中で確かめる");
        let first = (game.state(), game.actions());
        let second = (game.state(), game.actions());
        assert_eq!(first, second);
        assert!(!first.1.is_empty());
        let action = picker.pick(&game);
        act(&mut game, &action);
        if game.result().is_some() {
            break;
        }
    }
}

#[test]
fn ac_2_2_01_finished_match_rejects_every_action() {
    let mut game = start(&base_rules(), "SWORD", "WALL");
    let sword = play_first(&mut game);
    let mut tried = game.actions();
    tried.extend([
        Action::Attack { card: sword },
        Action::ChooseCard { card: sword },
        Action::ChoosePlayer { player: P1 },
        Action::Cancel,
        Action::EndPhase,
        Action::Concede,
    ]);
    act(&mut game, &Action::Concede);
    assert!(game.result().is_some());

    assert!(game.actions().is_empty());
    let before = game.clone();
    let state = game.state();
    for player in [P0, P1] {
        for action in &tried {
            assert_eq!(
                game.apply(player, action),
                Err(Error::MatchOver { player }),
                "{action:?}"
            );
            assert_eq!(game.state(), state);
            assert_eq!(game, before);
        }
    }
}

#[test]
fn ac_2_2_02_concede_gives_win_to_opponent() {
    for loser in [P0, P1] {
        let mut game = start(&base_rules(), "SWORD", "WALL");
        if loser == P1 {
            act(&mut game, &Action::EndPhase);
        }
        assert_eq!(game.decision_player(), Some(loser));
        assert_eq!(game.result(), None);

        act(&mut game, &Action::Concede);

        let result = game.result().expect("投了で対戦が終わる");
        assert_eq!(result.winner, Some(other(loser)));
        assert_eq!(result.reason, EndReason::Concede { player: loser });
        assert_eq!(game.decision_player(), None);
    }
}

#[test]
fn ac_4_2_02_matches_are_independent() {
    let rules = definition(&shuffling_rules(), &cards());
    let decks = [deck_of("SWORD", 20), deck_of("WALL", 20)];
    let settings = config(3, Some(P0));
    let (mut played, _) = Match::new(rules.clone(), &decks, &settings).unwrap();
    let (untouched, _) = Match::new(rules, &decks, &settings).unwrap();
    let state = untouched.state();
    let actions = untouched.actions();

    play_first(&mut played);
    for _ in 0..4 {
        act(&mut played, &Action::EndPhase);
    }

    assert_ne!(played.state(), state);
    assert_eq!(untouched.state(), state);
    assert_eq!(untouched.actions(), actions);
}

#[test]
fn ac_4_2_03_wrong_number_of_decks_is_an_error() {
    let expected = usize::try_from(params::int("P-002")).unwrap();
    let rules = definition(&base_rules(), &cards());
    for actual in [0, expected - 1, expected + 1] {
        let decks = vec![deck_of("SWORD", 20); actual];
        let error =
            Match::new(rules.clone(), &decks, &config(1, None)).expect_err("対戦は作成されない");
        assert_eq!(error, Error::PlayerCountMismatch { expected, actual });
    }
}

#[test]
fn ac_4_2_04_specified_player_goes_first_for_any_seed() {
    let rules = definition(&base_rules(), &cards());
    let decks = [deck_of("SWORD", 20), deck_of("WALL", 20)];
    for first in [P0, P1] {
        for seed in 0..50 {
            let (game, events) =
                Match::new(rules.clone(), &decks, &config(seed, Some(first))).unwrap();
            assert_eq!(game.state().turn, 1);
            assert_eq!(game.state().active_player, first, "seed {seed}");
            assert_eq!(game.decision_player(), Some(first), "seed {seed}");
            assert!(events.contains(&Event::MatchStarted { first }));
        }
    }
}

#[test]
fn ac_4_4_01_phases_advance_in_defined_order() {
    let ids = ["dawn", "noon", "dusk"];
    let mut rules = base_rules();
    rules["phases"] = ids
        .iter()
        .map(|id| json!({"id": id, "name": id, "actions": ["play"]}))
        .collect();
    let mut game = start(&rules, "SWORD", "WALL");

    for (turn, player) in [(1, P0), (2, P1), (3, P0)] {
        for id in ids {
            let state = game.state();
            assert_eq!(state.phase, id);
            assert_eq!(state.turn, turn);
            assert_eq!(state.active_player, player);
            assert_eq!(state.decision_player, Some(player));
            act(&mut game, &Action::EndPhase);
        }
    }
}

#[test]
fn ac_4_4_02_automatic_phase_draws_and_moves_on() {
    let mut rules = base_rules();
    rules["phases"] = json!([
        {"id": "before", "name": "前", "actions": ["play"]},
        {"id": "draw", "name": "引く",
         "on_start": [{"op": "draw", "from": "deck", "to": "hand", "count": 1}]},
        {"id": "after", "name": "後", "actions": ["play"]}
    ]);
    let mut game = start(&rules, "SWORD", "WALL");
    assert_eq!(game.state().phase, "before");
    let hand = zone(&game, P0, "hand").len();
    let deck = deck_order(&game, P0);

    let events = act(&mut game, &Action::EndPhase);

    assert!(
        events.contains(&Event::PhaseStarted {
            player: P0,
            phase: "draw".to_string()
        }),
        "自動のフェーズに入っている"
    );
    assert_eq!(zone(&game, P0, "hand").len(), hand + 1);
    card_in(&game, P0, "hand", deck[0]);
    assert_eq!(deck_order(&game, P0), deck[1..]);
    assert_eq!(game.state().phase, "after");
    assert_eq!(game.decision_player(), Some(P0));
}

#[test]
fn ac_4_5_02_rejected_actions_change_nothing() {
    let mut game = start(&shuffling_rules(), "SWORD", "TOO_COSTLY");
    let mut reference = game.clone();
    let hand_of_other = zone(&game, P1, "hand")[0].id;

    // 判断する番ではないプレイヤーの行動。
    for action in [Action::EndPhase, Action::Concede] {
        reject(
            &mut game,
            P1,
            &action,
            &Error::NotYourDecision {
                player: P1,
                decision_player: P0,
            },
        );
    }

    // 選択待ちではないのに、やめる。
    assert!(!game.actions().contains(&Action::Cancel));
    reject(
        &mut game,
        P0,
        &Action::Cancel,
        &Error::ActionNotAvailable {
            player: P0,
            card: None,
            reason: Reason::NoChoicePending,
        },
    );

    // 相手の手札のカードを使う。
    let steal = Action::UseCard {
        action: "play".to_string(),
        card: hand_of_other,
    };
    assert!(!game.actions().contains(&steal));
    reject(
        &mut game,
        P0,
        &steal,
        &Error::ActionNotAvailable {
            player: P0,
            card: Some(hand_of_other),
            reason: Reason::WrongCard,
        },
    );

    // 攻撃先の選択待ちで、フェーズを終える。
    let sword = play_first(&mut game);
    let sword_in_reference = play_first(&mut reference);
    assert_eq!(sword, sword_in_reference);
    act(&mut game, &Action::Attack { card: sword });
    assert!(!game.actions().contains(&Action::EndPhase));
    reject(
        &mut game,
        P0,
        &Action::EndPhase,
        &Error::ActionNotAvailable {
            player: P0,
            card: None,
            reason: Reason::ChoicePending,
        },
    );
    act(&mut game, &Action::Cancel);

    // コストが足りないカードを使う。
    act(&mut game, &Action::EndPhase);
    act(&mut reference, &Action::EndPhase);
    let costly = zone(&game, P1, "hand")[0].id;
    let use_costly = Action::UseCard {
        action: "play".to_string(),
        card: costly,
    };
    assert!(!game.actions().contains(&use_costly));
    reject(
        &mut game,
        P1,
        &use_costly,
        &Error::ActionNotAvailable {
            player: P1,
            card: Some(costly),
            reason: Reason::NotEnough {
                value: "mana".to_string(),
                required: 4,
                available: 3,
            },
        },
    );

    // 何度エラーになっても、その後の乱数の結果は、エラーのなかった対戦と同じ。
    assert_same_future(&mut game, &mut reference);
}

/// 行動が決まったエラーになり、状態と乱数が変わらないことを確かめる。
fn reject(game: &mut Match, player: PlayerId, action: &Action, expected: &Error) {
    let before = game.clone();
    let state = game.state();
    assert_eq!(game.apply(player, action).as_ref(), Err(expected));
    assert_eq!(game.state(), state, "{action:?}");
    assert_eq!(*game, before, "{action:?}");
}

#[test]
fn ac_4_6_01_exact_cost_is_paid() {
    let mut game = start(&base_rules(), "COSTLY", "WALL");
    let before = game.state();
    let mana = before.players[0].values["mana"];
    let cost = 3;
    assert_eq!(mana, cost, "ちょうど払える");
    let card = zone(&game, P0, "hand")[0].id;

    play_first(&mut game);

    let after = game.state();
    let mut expected = before.players[0].values.clone();
    expected.insert("mana".to_string(), mana - cost);
    assert_eq!(after.players[0].values, expected);
    assert_eq!(after.players[1].values, before.players[1].values);
    assert!(zone(&game, P0, "hand").iter().all(|c| c.id != card));
    let on_field = zone(&game, P0, "field");
    assert_eq!(on_field.len(), 1);
    assert_eq!(on_field[0].id, card);
}

#[test]
fn ac_4_13_01_trying_on_a_clone_does_not_affect_original() {
    let mut game = start(&shuffling_rules(), "SWORD", "WALL");
    act(&mut game, &Action::EndPhase);
    let mut reference = start(&shuffling_rules(), "SWORD", "WALL");
    act(&mut reference, &Action::EndPhase);
    let state = game.state();

    let mut copy = game.clone();
    play_first(&mut copy);
    for _ in 0..3 {
        act(&mut copy, &Action::EndPhase);
    }

    assert_ne!(copy.state(), state, "写しは進んでいる");
    assert_eq!(game.state(), state);
    assert_same_future(&mut game, &mut reference);
}

#[test]
fn ac_4_13_02_editing_a_read_state_does_not_affect_match() {
    let mut game = start(&base_rules(), "SWORD", "WALL");
    play_first(&mut game);
    let original = game.state();
    let actions = game.actions();

    let mut edited = game.state();
    edited.turn += 1;
    edited.active_player = P1;
    edited.decision_player = None;
    edited.phase.clear();
    for player in &mut edited.players {
        player.values.insert("life".to_string(), 0);
        for zone in player.zones.values_mut() {
            zone.count = 0;
            zone.cards = None;
        }
    }
    let mut seen = game.view(P0);
    let original_view = seen.clone();
    seen.players.clear();

    assert_ne!(edited, original);
    assert_eq!(game.state(), original);
    assert_eq!(game.view(P0), original_view);
    assert_eq!(game.actions(), actions);
}

#[test]
fn ac_7_2_01_error_exposes_code_and_related_values() {
    let mut game = start(&base_rules(), "TOO_COSTLY", "WALL");
    let card = zone(&game, P0, "hand")[0].id;

    let error = game.apply(P1, &Action::EndPhase).unwrap_err();
    assert_eq!(error.code(), "not_your_decision");
    let data = serde_json::to_value(&error).unwrap();
    assert_eq!(data["code"], "not_your_decision");
    assert_eq!(data["player"], 1);
    assert_eq!(data["decision_player"], 0);

    let error = game
        .apply(
            P0,
            &Action::UseCard {
                action: "play".to_string(),
                card,
            },
        )
        .unwrap_err();
    assert_eq!(error.code(), "action_not_available");
    let data = serde_json::to_value(&error).unwrap();
    assert_eq!(data["code"], "action_not_available");
    assert_eq!(data["player"], 0);
    assert_eq!(data["card"], card.0);
    assert_eq!(data["reason"]["type"], "not_enough");
    assert_eq!(data["reason"]["value"], "mana");
}
