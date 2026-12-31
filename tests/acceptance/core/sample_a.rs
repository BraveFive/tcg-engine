//! 見本ルール A を使う受け入れテスト（spec 2.1、4.2、6.1）。

use crate::common::{P0, P1, Picker, act, assert_card_choices, config, other, use_card, zone};
use std::sync::Arc;
use tcg_engine_core::{
    Action, CardId, Deck, Definition, EndReason, Event, Match, MatchView, PlayerId, params,
};

const RULES: &str = include_str!("../../../rules/sample-a/rules.json");
const CARDS: &str = include_str!("../../../rules/sample-a/cards.json");
const ATTACK: &str = include_str!("../../../rules/sample-a/decks/attack.json");
const DEFENSE: &str = include_str!("../../../rules/sample-a/decks/defense.json");

/// 終わらない対戦を見つけるための、行動の回数の上限。
const LIMIT: usize = 20_000;

fn new_match(deck0: &str, deck1: &str, seed: u64, first: Option<PlayerId>) -> (Match, Vec<Event>) {
    let definition = Arc::new(Definition::from_json(RULES, CARDS).unwrap());
    let decks = [
        Deck::from_json(deck0).unwrap(),
        Deck::from_json(deck1).unwrap(),
    ];
    Match::new(definition, &decks, &config(seed, first)).unwrap()
}

fn value(state: &MatchView, player: PlayerId, id: &str) -> i64 {
    state.players[player.0].values[id]
}

/// 攻撃をせず、呪文も使わず、出せるユニットを出してターンを終える。手札の超過は先頭から捨てる。
fn peaceful_action(game: &Match) -> Action {
    let actions = game.actions();
    actions
        .iter()
        .find(|a| matches!(a, Action::UseCard { action, .. } if action == "play_unit"))
        .or_else(|| {
            actions
                .iter()
                .find(|a| matches!(a, Action::ChooseCard { .. }))
        })
        .or_else(|| actions.iter().find(|a| **a == Action::EndPhase))
        .expect("ターンを進められない")
        .clone()
}

#[test]
fn ac_2_1_01_match_can_be_played_to_the_end() {
    for (deck0, deck1) in [
        (ATTACK, DEFENSE),
        (DEFENSE, ATTACK),
        (ATTACK, ATTACK),
        (DEFENSE, DEFENSE),
    ] {
        for seed in 0..10 {
            let (mut game, _) = new_match(deck0, deck1, seed, None);
            assert_eq!(game.result(), None);
            let mut picker = Picker::new(seed);
            let mut steps = 0;
            while game.result().is_none() {
                assert!(steps < LIMIT, "seed {seed}: 対戦が終わらない");
                let action = picker.pick(&game);
                act(&mut game, &action);
                steps += 1;
            }
            let result = game.result().unwrap();
            assert!(matches!(result.winner, None | Some(P0 | P1)));
        }
    }
}

#[test]
fn ac_4_2_01_same_seed_and_actions_give_same_match() {
    let largest = u64::try_from(params::int("P-052")).unwrap();
    for seed in [0, 1, 42, largest] {
        let (mut a, start_a) = new_match(ATTACK, DEFENSE, seed, None);
        let (mut b, start_b) = new_match(ATTACK, DEFENSE, seed, None);
        assert_eq!(start_a, start_b);
        assert_eq!(a.state(), b.state());
        let mut picker = Picker::new(seed ^ 0x55);
        let mut steps = 0;
        while a.result().is_none() {
            assert!(steps < LIMIT, "seed {seed}: 対戦が終わらない");
            let action = picker.pick(&a);
            assert_eq!(act(&mut a, &action), act(&mut b, &action));
            assert_eq!(a.state(), b.state());
            steps += 1;
        }
        assert!(steps > 0);
        assert_eq!(a.result(), b.result());
    }
}

#[test]
fn ac_6_1_01_max_mana_grows_and_mana_refills() {
    let cap = params::int("P-015");
    let (mut game, _) = new_match(ATTACK, DEFENSE, 7, Some(P0));
    // 先攻の最初のターンは、対戦の作成の中で始まる。
    let initial: serde_json::Value = serde_json::from_str(RULES).unwrap();
    let initial_max = initial["player_values"]["max_mana"]["initial"]
        .as_i64()
        .unwrap();
    assert!(initial_max < cap);
    assert_eq!(value(&game.state(), P0, "max_mana"), initial_max + 1);
    assert_eq!(value(&game.state(), P0, "mana"), initial_max + 1);

    let mut checked = 0;
    let mut refilled = 0;
    for _ in 0..LIMIT {
        let before = game.state();
        let next = other(before.active_player);
        if value(&before, next, "max_mana") == cap {
            break;
        }
        let action = peaceful_action(&game);
        act(&mut game, &action);
        let after = game.state();
        assert_eq!(after.result, None);
        if after.turn == before.turn {
            continue;
        }
        assert_eq!(after.active_player, next);
        let max = value(&before, next, "max_mana") + 1;
        assert_eq!(value(&after, next, "max_mana"), max);
        assert_eq!(value(&after, next, "mana"), max);
        checked += 1;
        if value(&before, next, "mana") < value(&before, next, "max_mana") {
            refilled += 1;
        }
    }
    // 両者の最大値が上限に届くまで、すべてのターンの開始を確かめた。
    assert_eq!(checked, 2 * (cap - initial_max) - 1);
    assert!(refilled > 0, "使ったマナの回復を一度も確かめていない");
}

#[test]
fn ac_6_1_05_empty_deck_loses_at_turn_start() {
    for first in [P0, P1] {
        let (mut game, _) = new_match(ATTACK, DEFENSE, 11, Some(first));
        let mut finished = false;
        for _ in 0..LIMIT {
            let before = game.state();
            let player = other(before.active_player);
            let hand = zone(&game, player, "hand");
            let action = peaceful_action(&game);
            act(&mut game, &action);
            let Some(result) = game.result().cloned() else {
                continue;
            };

            assert_eq!(before.players[player.0].zones["deck"].count, 0);
            for p in [P0, P1] {
                assert_eq!(value(&before, p, "life"), params::int("P-010"));
            }
            assert_eq!(result.turns, before.turn + 1, "ターンの開始で負ける");
            assert_eq!(zone(&game, player, "hand"), hand, "カードを引けない");
            assert_eq!(result.winner, Some(other(player)));
            let EndReason::Rule { name, .. } = &result.reason else {
                panic!("理由が違う: {:?}", result.reason);
            };
            assert_eq!(name, "山札切れ");
            finished = true;
            break;
        }
        assert!(finished, "山札切れまで進まない");
    }
}

/// 二種類のカードを 15 枚ずつ入れたデッキ。
fn two_kinds(a: &str, b: &str) -> String {
    serde_json::json!({
        "name": "test",
        "cards": [{"card": a, "count": 15}, {"card": b, "count": 15}]
    })
    .to_string()
}

/// 攻撃できるカード。
fn attackers(game: &Match) -> Vec<CardId> {
    game.actions()
        .iter()
        .filter_map(|a| match a {
            Action::Attack { card } => Some(*card),
            _ => None,
        })
        .collect()
}

#[test]
fn ac_6_1_02_only_guards_can_be_attacked() {
    // 相手は、見習い剣士（守護なし）と城壁の番人（守護）を場に並べる。
    let (mut game, _) = new_match(
        &two_kinds("MA-01", "MA-07"),
        &two_kinds("MA-01", "MA-02"),
        3,
        Some(P0),
    );
    for _ in 0..LIMIT {
        let field = zone(&game, P1, "field");
        let guards: Vec<CardId> = field
            .iter()
            .filter(|c| c.card == "MA-02")
            .map(|c| c.id)
            .collect();
        let attackers = attackers(&game);
        if game.decision_player() == Some(P0)
            && !attackers.is_empty()
            && guards.len() >= 2
            && guards.len() < field.len()
        {
            for card in attackers {
                let mut copy = game.clone();
                act(&mut copy, &Action::Attack { card });
                assert_card_choices(&copy, &guards);
            }
            return;
        }
        let action = peaceful_action(&game);
        act(&mut game, &action);
    }
    panic!("守護を持つユニットと持たないユニットが並ばない");
}

#[test]
fn ac_6_1_03_only_haste_can_attack_on_the_first_turn() {
    let deck = two_kinds("MA-01", "MA-03");
    let (mut game, _) = new_match(&deck, &deck, 3, Some(P0));
    // 両方を同じターンに出せるマナ（1 + 3）がたまるまで、何も出さずに進める。
    for _ in 0..LIMIT {
        let state = game.state();
        if state.active_player == P0 && value(&state, P0, "mana") >= 4 {
            break;
        }
        let discard = game
            .actions()
            .into_iter()
            .find(|a| matches!(a, Action::ChooseCard { .. }));
        act(&mut game, &discard.unwrap_or(Action::EndPhase));
    }
    let (rider, _) = use_card(&mut game, "MA-03");
    let (apprentice, _) = use_card(&mut game, "MA-01");
    let field: Vec<CardId> = zone(&game, P0, "field").iter().map(|c| c.id).collect();
    assert_eq!(field, [rider, apprentice]);
    assert_eq!(attackers(&game), [rider]);
}
