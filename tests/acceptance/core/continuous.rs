//! 続く効果の受け入れテスト（spec 4.9）。

use crate::common::{
    P0, P1, act, field_value, has_card, spell, start_hands, unit, use_card, use_on, with,
};
use serde_json::{Value, json};
use tcg_engine_core::Action;

/// 場にある間、ほかの味方ユニットの攻撃力を上げるユニット。
fn banner(id: &str, amount: i64) -> Value {
    with(
        unit(id, 1, 3),
        "while_in_play",
        json!([{
            "cards": {"zone": "field", "of": "you", "type": "unit", "other": true},
            "value": "attack", "add": amount
        }]),
    )
}

/// 場のユニットを一体選び、一つの処理を行う呪文。
fn on_unit(id: &str, effect: &Value) -> Value {
    spell(
        id,
        &json!({
            "targets": [{"cards": {"zone": "field", "type": "unit"}}],
            "do": [effect]
        }),
    )
}

#[test]
fn ac_4_9_01_attack_drops_when_the_source_leaves() {
    let cards = [
        unit("SOLDIER", 2, 3),
        banner("SMALL", 1),
        banner("LARGE", 3),
        // 移す場合と、倒れる場合。
        on_unit(
            "REMOVE",
            &json!({"op": "move", "cards": "targets", "to": "hand"}),
        ),
        on_unit(
            "KILL",
            &json!({"op": "damage", "to": "targets", "amount": 3}),
        ),
    ];
    for removal in ["REMOVE", "KILL"] {
        let mut game = start_hands(&cards, &["SOLDIER", "SMALL", "LARGE", removal], &[]);
        let (soldier, _) = use_card(&mut game, "SOLDIER");
        use_card(&mut game, "SMALL");
        let (large, _) = use_card(&mut game, "LARGE");
        assert_eq!(field_value(&game, P0, soldier, "attack"), 2 + 1 + 3);
        use_on(&mut game, removal, large);
        assert!(!has_card(&game, P0, "field", large));
        assert_eq!(field_value(&game, P0, soldier, "attack"), 2 + 1);
    }
}

#[test]
fn ac_4_9_02_unit_entering_later_is_also_raised() {
    let cards = [unit("SOLDIER", 2, 3), banner("BANNER", 1)];
    let mut game = start_hands(&cards, &["BANNER", "SOLDIER"], &[]);
    use_card(&mut game, "BANNER");
    let (soldier, _) = use_card(&mut game, "SOLDIER");
    assert_eq!(field_value(&game, P0, soldier, "attack"), 3);
}

#[test]
fn ac_4_9_03_attack_returns_when_the_turn_ends() {
    let raise = |add: i64, until: &str| json!({"op": "modify", "cards": "targets", "value": "attack", "add": add, "until": until});
    let cards = [
        unit("SOLDIER", 2, 3),
        on_unit("TRAIN", &raise(1, "leaves")),
        on_unit("CHEER", &raise(4, "end_of_turn")),
    ];
    let mut game = start_hands(&cards, &["SOLDIER", "TRAIN", "CHEER"], &[]);
    let (soldier, _) = use_card(&mut game, "SOLDIER");
    // 「受ける前の値」を、カード定義の値と違う値にしておく。
    use_on(&mut game, "TRAIN", soldier);
    let before = field_value(&game, P0, soldier, "attack");
    assert_eq!(before, 3);
    use_on(&mut game, "CHEER", soldier);
    assert_eq!(field_value(&game, P0, soldier, "attack"), before + 4);
    act(&mut game, &Action::EndPhase);
    assert_eq!(game.decision_player(), Some(P1));
    assert_eq!(field_value(&game, P0, soldier, "attack"), before);
}

#[test]
fn ac_4_9_04_replacing_comes_before_adding() {
    let cards = [
        unit("SOLDIER", 2, 3),
        on_unit(
            "CHEER",
            &json!({"op": "modify", "cards": "targets", "value": "attack", "add": 3, "until": "leaves"}),
        ),
        on_unit(
            "RESHAPE",
            &json!({"op": "modify", "cards": "targets", "value": "attack", "set": 7, "until": "leaves"}),
        ),
    ];
    let mut game = start_hands(&cards, &["SOLDIER", "CHEER", "RESHAPE"], &[]);
    let (soldier, _) = use_card(&mut game, "SOLDIER");
    use_on(&mut game, "CHEER", soldier);
    assert_eq!(field_value(&game, P0, soldier, "attack"), 5);
    use_on(&mut game, "RESHAPE", soldier);
    assert_eq!(field_value(&game, P0, soldier, "attack"), 7 + 3);
}

#[test]
fn ac_4_9_05_damage_remains_when_raised_health_ends() {
    let cards = [
        unit("SOLDIER", 1, 2),
        on_unit(
            "TOUGHEN",
            &json!({"op": "modify", "cards": "targets", "value": "health", "add": 2, "until": "end_of_turn"}),
        ),
        on_unit(
            "HIT",
            &json!({"op": "damage", "to": "targets", "amount": 3}),
        ),
    ];
    let mut game = start_hands(&cards, &["SOLDIER", "TOUGHEN", "HIT"], &[]);
    let (soldier, _) = use_card(&mut game, "SOLDIER");
    use_on(&mut game, "TOUGHEN", soldier);
    use_on(&mut game, "HIT", soldier);
    assert_eq!(field_value(&game, P0, soldier, "health"), 1);
    act(&mut game, &Action::EndPhase);
    assert!(!has_card(&game, P0, "field", soldier));
    assert!(has_card(&game, P0, "discard", soldier));
}
