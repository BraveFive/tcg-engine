//! 誘発と、解決を待つ効果の受け入れテスト（spec 4.7、4.8、4.11）。

use crate::common::{
    P0, P1, act, assert_card_choices, choose, field_value, has_card, other, player_value, spell,
    start_hands, unit, use_card, with, zone,
};
use serde_json::{Value, json};
use tcg_engine_core::{Action, CardId, Event, Match, PlayerId, Target};

/// 効果のきっかけにする呪文。体力に関わらない値だけを変える。
fn signal() -> Value {
    spell(
        "SIGNAL",
        &json!({"do": [{"op": "add", "value": "gem", "amount": 1}]}),
    )
}

/// 自分が呪文を使ったとき、相手のユニットを `count` 体選んで `effect` を行うユニット。
fn hunter(id: &str, count: u32, effect: &Value) -> Value {
    with(
        unit(id, 1, 9),
        "triggers",
        json!([{
            "when": "used", "who": "others", "of": "you", "type": "spell",
            "targets": [{"cards": {"zone": "field", "of": "opponent", "type": "unit"}, "count": count}],
            "do": effect
        }]),
    )
}

/// 対象を場から離す二通りの方法。直接移すものと、倒して状態の確認で移すもの。
fn removals() -> [Value; 2] {
    [
        json!([{"op": "move", "cards": "targets", "to": "discard"}]),
        json!([{"op": "damage", "to": "targets", "amount": 5}]),
    ]
}

/// プレイヤー 0 の場に REMOVER と `second`（この順に出す）、プレイヤー 1 の場に PREY（1/5）が
/// 三体いて、プレイヤー 0 の手札に SIGNAL がある対戦。
fn hunting_match(removal: &Value, second: Value) -> (Match, CardId, [CardId; 3]) {
    let second_id = second["id"].as_str().unwrap().to_string();
    let cards = [
        unit("PREY", 1, 5),
        signal(),
        hunter("REMOVER", 1, removal),
        second,
    ];
    let mut game = start_hands(&cards, &["REMOVER", &second_id, "SIGNAL"], &["PREY"; 3]);
    use_card(&mut game, "REMOVER");
    let (second, _) = use_card(&mut game, &second_id);
    act(&mut game, &Action::EndPhase);
    let prey = [(); 3].map(|()| use_card(&mut game, "PREY").0);
    act(&mut game, &Action::EndPhase);
    assert_eq!(game.decision_player(), Some(P0));
    (game, second, prey)
}

#[test]
fn ac_4_7_02_effect_does_nothing_when_its_target_is_gone() {
    for removal in removals() {
        let striker = hunter(
            "STRIKER",
            1,
            &json!([
                {"op": "damage", "to": "targets", "amount": 2},
                {"op": "damage", "to": "opponent", "amount": 1}
            ]),
        );
        let (mut game, striker, prey) = hunting_match(&removal, striker);
        let life = player_value(&game, P1, "life");
        use_card(&mut game, "SIGNAL");
        // 二つの誘発が、どちらも同じユニットを対象にする。
        assert_card_choices(&game, &prey);
        choose(&mut game, prey[0]);
        assert_card_choices(&game, &prey);
        let events = choose(&mut game, prey[0]);

        assert!(!has_card(&game, P1, "field", prey[0]));
        let lost = events.iter().any(|e| {
            matches!(e, Event::TargetsLost { player, card }
                if *player == P0 && card.id == striker)
        });
        assert!(lost, "{events:?}");
        assert_eq!(player_value(&game, P1, "life"), life);
        for card in &prey[1..] {
            assert_eq!(field_value(&game, P1, *card, "health"), 5);
        }
        assert_eq!(game.result(), None);
        act(&mut game, &Action::EndPhase);
        assert_eq!(game.decision_player(), Some(P1));
    }
}

#[test]
fn ac_4_7_03_only_the_remaining_target_is_damaged() {
    for removal in removals() {
        let sweeper = hunter(
            "SWEEPER",
            2,
            &json!([{"op": "damage", "to": "targets", "amount": 2}]),
        );
        let (mut game, sweeper, prey) = hunting_match(&removal, sweeper);
        use_card(&mut game, "SIGNAL");
        choose(&mut game, prey[0]);
        choose(&mut game, prey[0]);
        let events = choose(&mut game, prey[1]);

        assert!(!has_card(&game, P1, "field", prey[0]));
        assert_eq!(field_value(&game, P1, prey[1], "health"), 3);
        assert_eq!(field_value(&game, P1, prey[2], "health"), 5);
        // 場を離れたユニットは、二つ目の効果のダメージを受けていない。
        let damaged: Vec<CardId> = events
            .iter()
            .filter_map(|e| match e {
                Event::ValueChanged {
                    target: Target::Card(card),
                    cause: Some(cause),
                    ..
                } if cause.id == sweeper => Some(card.id),
                _ => None,
            })
            .collect();
        assert_eq!(damaged, [prey[1]]);
    }
}

/// 出来事の中で、プレイヤーの値が変わった原因のカードを、起きた順に並べる。
fn causes(events: &[Event], cards: &[CardId]) -> Vec<CardId> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::ValueChanged {
                target: Target::Player(_),
                cause: Some(cause),
                ..
            } if cards.contains(&cause.id) => Some(cause.id),
            _ => None,
        })
        .collect()
}

/// `turn_player` の番に、両者の場の「呪文が使われたとき」を同時に誘発させる。
/// 相手のカードを先に場に出し、場に出た順では決まらないことを確かめる。
fn assert_turn_player_first(turn_player: PlayerId) {
    let bell = with(
        unit("BELL", 1, 3),
        "triggers",
        json!([{
            "when": "used", "who": "any", "type": "spell",
            "do": [{"op": "add", "value": "life", "amount": 1}]
        }]),
    );
    let hand = ["BELL", "SIGNAL"];
    let mut game = start_hands(&[bell, signal()], &hand, &hand);
    if turn_player == P0 {
        act(&mut game, &Action::EndPhase);
    }
    assert_eq!(game.decision_player(), Some(other(turn_player)));
    let (theirs, _) = use_card(&mut game, "BELL");
    act(&mut game, &Action::EndPhase);
    let (mine, _) = use_card(&mut game, "BELL");
    let (_, events) = use_card(&mut game, "SIGNAL");
    assert_eq!(causes(&events, &[mine, theirs]), [mine, theirs]);
}

#[test]
fn ac_4_8_04_turn_player_resolves_first() {
    assert_turn_player_first(P0);
    assert_turn_player_first(P1);
}

#[test]
fn ac_4_11_01_both_units_die_together_and_both_trigger() {
    let martyr = with(
        unit("MARTYR", 3, 3),
        "triggers",
        json!([{
            "when": "moved", "from": "field", "to": "discard",
            "do": [{"op": "add", "value": "life", "amount": 1}]
        }]),
    );
    let mut game = start_hands(&[martyr], &["MARTYR"], &["MARTYR"]);
    let (a, _) = use_card(&mut game, "MARTYR");
    act(&mut game, &Action::EndPhase);
    let (b, _) = use_card(&mut game, "MARTYR");
    let life = [P0, P1].map(|p| player_value(&game, p, "life"));

    act(&mut game, &Action::Attack { card: b });
    let events = choose(&mut game, a);

    for (player, card) in [(P0, a), (P1, b)] {
        assert!(zone(&game, player, "field").is_empty());
        assert!(has_card(&game, player, "discard", card));
        assert_eq!(player_value(&game, player, "life"), life[player.0] + 1);
    }
    // どちらかの効果が始まる前に、双方が捨て札に移っている。
    let last_move = events
        .iter()
        .rposition(|e| {
            matches!(e, Event::CardMoved { card: Some(card), to, .. }
                if [a, b].contains(&card.id) && to == "discard")
        })
        .expect("捨て札に移った出来事がある");
    let triggered: Vec<(usize, CardId)> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Event::Triggered { card, .. } => Some((i, card.id)),
            _ => None,
        })
        .collect();
    assert_eq!(triggered.len(), 2, "{events:?}");
    for card in [a, b] {
        assert!(triggered.iter().any(|(_, id)| *id == card));
    }
    assert!(triggered.iter().all(|(i, _)| *i > last_move), "{events:?}");
}
