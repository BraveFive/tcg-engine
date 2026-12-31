//! 攻撃・出来事・結果の受け入れテスト（spec 4.10〜4.12）。

use crate::common::{P0, P1, act, base_rules, card_in, play_first, start, zone};
use serde_json::Value;
use tcg_engine_core::{Action, CardId, ChoiceView, EndReason, Event, Match, Target};

/// プレイヤー 0 が剣（2/7）、プレイヤー 1 が壁（1/5）を一体ずつ出し、プレイヤー 1 の番になった対戦。
fn one_unit_each(rules: &Value) -> (Match, CardId, CardId) {
    let mut game = start(rules, "SWORD", "WALL");
    let sword = play_first(&mut game);
    act(&mut game, &Action::EndPhase);
    assert_eq!(game.decision_player(), Some(P1));
    let wall = play_first(&mut game);
    (game, sword, wall)
}

/// 両者が二体ずつ出し、プレイヤー 0 の番になった対戦。
fn two_units_each(rules: &Value) -> (Match, [CardId; 2], [CardId; 2]) {
    let mut game = start(rules, "SWORD", "WALL");
    let swords = [play_first(&mut game), play_first(&mut game)];
    act(&mut game, &Action::EndPhase);
    let walls = [play_first(&mut game), play_first(&mut game)];
    act(&mut game, &Action::EndPhase);
    assert_eq!(game.decision_player(), Some(P0));
    (game, swords, walls)
}

/// 選択肢を、並び順によらず比べられる形にする。
/// 選択待ちの一覧に投了を含めるかは仕様から決まらないため、投了は比べない。
fn options(game: &Match) -> Vec<String> {
    let mut list: Vec<String> = game
        .actions()
        .iter()
        .filter(|a| **a != Action::Concede)
        .map(|a| format!("{a:?}"))
        .collect();
    list.sort();
    list
}

fn sorted(actions: &[Action]) -> Vec<String> {
    let mut list: Vec<String> = actions.iter().map(|a| format!("{a:?}")).collect();
    list.sort();
    list
}

#[test]
fn ac_4_10_01_mutual_damage_reduces_both_units() {
    let (mut game, sword, wall) = one_unit_each(&base_rules());
    let sword_before = card_in(&game, P0, "field", sword).values;
    let wall_before = card_in(&game, P1, "field", wall).values;
    assert!(sword_before["health"] > wall_before["attack"]);
    assert!(wall_before["health"] > sword_before["attack"]);

    act(&mut game, &Action::Attack { card: wall });
    act(&mut game, &Action::ChooseCard { card: sword });

    assert_eq!(
        card_in(&game, P0, "field", sword).values["health"],
        sword_before["health"] - wall_before["attack"]
    );
    assert_eq!(
        card_in(&game, P1, "field", wall).values["health"],
        wall_before["health"] - sword_before["attack"]
    );
}

#[test]
fn ac_4_10_04_choice_lists_all_targets_and_cancel() {
    let (mut game, swords, walls) = two_units_each(&base_rules());
    assert_eq!(game.state().choice, None);

    act(&mut game, &Action::Attack { card: swords[0] });

    assert_eq!(game.decision_player(), Some(P0));
    assert_eq!(
        game.state().choice,
        Some(ChoiceView::AttackTarget {
            attacker: swords[0]
        })
    );
    assert_eq!(
        options(&game),
        sorted(&[
            Action::ChooseCard { card: walls[0] },
            Action::ChooseCard { card: walls[1] },
            Action::ChoosePlayer { player: P1 },
            Action::Cancel,
        ])
    );
}

/// 攻撃先の範囲を、ルール定義でユニットだけにした場合。
#[test]
fn ac_4_10_04_choice_excludes_player_when_rule_disallows_it() {
    let mut rules = base_rules();
    rules["attack"]
        .as_object_mut()
        .unwrap()
        .remove("target_player");
    let (mut game, swords, walls) = two_units_each(&rules);

    act(&mut game, &Action::Attack { card: swords[1] });

    assert_eq!(
        game.state().choice,
        Some(ChoiceView::AttackTarget {
            attacker: swords[1]
        })
    );
    assert_eq!(
        options(&game),
        sorted(&[
            Action::ChooseCard { card: walls[0] },
            Action::ChooseCard { card: walls[1] },
            Action::Cancel,
        ])
    );
}

#[test]
fn ac_4_10_05_cancel_returns_to_before_choosing_attacker() {
    let (mut game, swords, walls) = two_units_each(&base_rules());
    let state = game.state();
    let actions = game.actions();
    let attack = Action::Attack { card: swords[0] };

    // 一度やめても攻撃の回数を使わないことを、繰り返して確かめる。
    for _ in 0..3 {
        act(&mut game, &attack);
        assert_ne!(game.state().choice, None);
        act(&mut game, &Action::Cancel);
        assert_eq!(game.state(), state);
        assert_eq!(game.actions(), actions);
    }

    act(&mut game, &attack);
    let before = card_in(&game, P1, "field", walls[0]).values["health"];
    act(&mut game, &Action::ChooseCard { card: walls[0] });
    assert!(card_in(&game, P1, "field", walls[0]).values["health"] < before);
}

#[test]
fn ac_4_11_03_result_after_rule_condition() {
    let mut rules = base_rules();
    // 剣の攻撃力と同じ体力にし、一度の攻撃で決着させる。
    rules["player_values"]["life"]["initial"] = 2.into();
    let mut game = start(&rules, "SWORD", "WALL");
    let sword = play_first(&mut game);
    act(&mut game, &Action::EndPhase);
    act(&mut game, &Action::EndPhase);
    assert_eq!(game.state().turn, 3);
    assert_eq!(game.result(), None);

    act(&mut game, &Action::Attack { card: sword });
    act(&mut game, &Action::ChoosePlayer { player: P1 });

    let result = game.result().expect("対戦が終わっている");
    assert_eq!(result.winner, Some(P0));
    assert_eq!(
        result.reason,
        EndReason::Rule {
            id: "no_life".to_string(),
            name: "体力なし".to_string(),
        }
    );
    assert_eq!(result.turns, 3);
}

#[test]
fn ac_4_11_03_result_after_concede() {
    let mut game = start(&base_rules(), "SWORD", "WALL");
    act(&mut game, &Action::EndPhase);
    assert_eq!(game.state().turn, 2);
    act(&mut game, &Action::Concede);

    let result = game.result().expect("対戦が終わっている");
    assert_eq!(result.winner, Some(P0));
    assert_eq!(result.reason, EndReason::Concede { player: P1 });
    assert_eq!(result.turns, 2);
}

#[test]
fn ac_4_12_02_damage_event_has_before_after_and_cause() {
    let (mut game, sword, wall) = one_unit_each(&base_rules());
    let before = card_in(&game, P0, "field", sword).values["health"];
    let damage = card_in(&game, P1, "field", wall).values["attack"];

    act(&mut game, &Action::Attack { card: wall });
    let events = act(&mut game, &Action::ChooseCard { card: sword });

    let changes: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::ValueChanged {
                target: Target::Card(card),
                value,
                before,
                after,
                cause,
            } if card.id == sword => Some((value.as_str(), *before, *after, cause.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(changes.len(), 1, "{events:?}");
    let (value, event_before, event_after, cause) = &changes[0];
    assert_eq!(*value, "health");
    assert_eq!(*event_before, before);
    assert_eq!(*event_after, before - damage);
    let cause = cause.as_ref().expect("原因となったカードがある");
    assert_eq!(cause.id, wall);
    assert_eq!(cause.card, "WALL");
    assert_eq!(zone(&game, P0, "field")[0].values["health"], *event_after);
}
