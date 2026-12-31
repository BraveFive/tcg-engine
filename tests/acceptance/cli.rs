//! 対戦ツールの受け入れテスト。入力の文字列を渡し、画面の文字を調べる。

use std::cell::RefCell;
use std::io::{self, BufRead, Read, Write};
use std::rc::Rc;
use std::sync::Arc;
use tcg_engine_core::{Deck, Definition, Match, MatchConfig, PlayerId, params};

const RULES: &str = include_str!("../../rules/sample-a/rules.json");
const CARDS: &str = include_str!("../../rules/sample-a/cards.json");
const ATTACK: &str = include_str!("../../rules/sample-a/decks/attack.json");
const DEFENSE: &str = include_str!("../../rules/sample-a/decks/defense.json");

/// タイトルから、自分が攻め・相手が守り・自分が先攻で対戦を始める入力。最後に乱数の種を続ける。
const SETUP: [&str; 4] = ["1", "1", "2", "2"];

/// 出力を、入力を一行読むごとに区切って記録する。
type Screens = Rc<RefCell<Vec<Vec<u8>>>>;

struct Output(Screens);

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().last_mut().unwrap().extend(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 一行ずつ渡す入力。次の行を渡すたびに、出力の区切りを作る。
struct Input {
    lines: std::vec::IntoIter<String>,
    current: Vec<u8>,
    position: usize,
    screens: Screens,
}

impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(buf)?;
        self.consume(count);
        Ok(count)
    }
}

impl BufRead for Input {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.position == self.current.len()
            && let Some(line) = self.lines.next()
        {
            self.current = format!("{line}\n").into_bytes();
            self.position = 0;
            self.screens.borrow_mut().push(Vec::new());
        }
        Ok(&self.current[self.position..])
    }

    fn consume(&mut self, amount: usize) {
        self.position += amount;
    }
}

/// 対戦ツールを動かす。`[0]` は最初の画面、`[i + 1]` は `i` 番目の入力の後の画面。
fn run(lines: &[&str]) -> Vec<String> {
    let screens: Screens = Rc::new(RefCell::new(vec![Vec::new()]));
    let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
    let mut input = Input {
        lines: lines.into_iter(),
        current: Vec::new(),
        position: 0,
        screens: Rc::clone(&screens),
    };
    tcg_engine_cli::run(&mut input, &mut Output(Rc::clone(&screens)), 1).unwrap();
    screens
        .borrow()
        .iter()
        .map(|bytes| String::from_utf8(bytes.clone()).unwrap())
        .collect()
}

fn join<'a>(parts: &[&[&'a str]]) -> Vec<&'a str> {
    parts.concat()
}

/// 画面に表示された、`label` の付いた行動の番号。
fn number_of(screen: &str, label: &str) -> String {
    let before = screen
        .lines()
        .find_map(|line| line.split_once(label).map(|(before, _)| before))
        .unwrap_or_else(|| panic!("「{label}」が表示されていない:\n{screen}"));
    let digits: Vec<char> = before
        .chars()
        .rev()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    assert!(!digits.is_empty(), "「{label}」に番号がない:\n{screen}");
    digits.into_iter().rev().collect()
}

/// `before` の後の `bad` が退けられ、`after` の結果が `bad` のないときと同じになることを確かめる。
fn assert_rejected(before: &[&str], bad: &str, after: &[&str]) {
    let plain = run(&join(&[before, after]));
    let with_bad = run(&join(&[before, &[bad], after]));
    assert_eq!(plain.len(), before.len() + after.len() + 1);
    assert_eq!(with_bad.len(), plain.len() + 1, "入力を待たずに終わった");

    let response = &with_bad[before.len() + 1];
    assert!(
        response.lines().any(|l| l.starts_with("使える入力:")),
        "{before:?} の後の {bad:?}:\n{response}"
    );
    assert!(!after.is_empty());
    assert_eq!(
        with_bad[before.len() + 2..],
        plain[before.len() + 1..],
        "{before:?} の後の {bad:?} で状態が変わった"
    );
}

#[test]
fn ac_3_1_01_invalid_input_on_title_and_setup() {
    let all = join(&[&SETUP, &["7", "L"]]);
    for waiting in 0..=SETUP.len() {
        let (before, after) = all.split_at(waiting);
        // 乱数の種の設問では、数字はどれも使える。
        let bad: &[&str] = if waiting == SETUP.len() {
            &["X"]
        } else {
            &["X", "0", "999"]
        };
        for bad in bad {
            assert_rejected(before, bad, after);
        }
    }
}

#[test]
fn ac_3_1_01_invalid_input_in_match() {
    let in_match = join(&[&SETUP, &["7"]]);
    for bad in ["X", "0", "999", "I 999"] {
        assert_rejected(&in_match, bad, &["L", "1", "L"]);
    }
    // 中断の確認。
    let confirming = join(&[&in_match, &["Q"]]);
    for bad in ["X", "999"] {
        assert_rejected(&confirming, bad, &["2", "L", "1", "L"]);
    }
}

#[test]
fn ac_3_1_01_invalid_input_on_result() {
    let in_match = join(&[&SETUP, &["7"]]);
    let screens = run(&in_match);
    let concede = number_of(screens.last().unwrap(), "投了");
    let finished = join(&[&in_match, &[&concede]]);
    for bad in ["X", "999"] {
        assert_rejected(&finished, bad, &["", "1"]);
    }
}

/// カード定義の ID から、表示名を読む。
fn card_name(id: &str) -> &'static str {
    let (_, rest) = CARDS.split_once(&format!("\"id\": \"{id}\"")).unwrap();
    let (_, rest) = rest.split_once("\"name\": \"").unwrap();
    rest.split_once('"').unwrap().0
}

#[test]
fn ac_5_2_01_opponent_hand_shows_only_count() {
    let definition = Arc::new(Definition::from_json(RULES, CARDS).unwrap());
    let decks = [
        Deck::from_json(ATTACK).unwrap(),
        Deck::from_json(DEFENSE).unwrap(),
    ];
    let dealt = params::int("P-013") + params::int("P-014");
    let mut hidden_on_first_turn = 0;
    let mut hidden_after_ai_turn = 0;

    for seed in 0..20_u32 {
        // 同じ種の対戦を核で作り、両者の手札と、次に引くカードを知る。
        let config = MatchConfig {
            seed: u64::from(seed),
            first: Some(PlayerId(0)),
        };
        let (game, _) = Match::new(Arc::clone(&definition), &decks, &config).unwrap();
        let names = |player: usize, zone: &str| -> Vec<&'static str> {
            let state = game.state();
            let cards = state.players[player].zones[zone].cards.as_ref().unwrap();
            cards.iter().map(|c| card_name(&c.card)).collect()
        };
        let mut mine = names(0, "hand");
        let mut theirs = names(1, "hand");
        assert_eq!(i64::try_from(theirs.len()).unwrap(), dealt);

        let seed = seed.to_string();
        let opening = join(&[&SETUP, &[&seed, "L"]]);
        let screens = run(&opening);
        let board = &screens[opening.len() - 1];
        for name in &mine {
            assert!(board.contains(name), "自分の手札の {name} がない:\n{board}");
        }
        assert!(board.contains(&format!("相手の手札: {dealt}枚")), "{board}");
        for name in theirs.iter().filter(|n| !mine.contains(n)) {
            hidden_on_first_turn += 1;
            for screen in &screens[opening.len() - 1..] {
                assert!(!screen.contains(name), "{name} が見えている:\n{screen}");
            }
        }

        // 何もせずに番を渡す。AI は 1 マナなので、出して公開できるのは見習い剣士だけである。
        let end_turn = number_of(board, "ターンを終える");
        let later = join(&[&SETUP, &[&seed, &end_turn, "L"]]);
        let screens = run(&later);
        let board = &screens[later.len() - 1];
        mine.push(names(0, "deck")[0]);
        mine.push(card_name("MA-01"));
        theirs.push(names(1, "deck")[0]);
        assert!(
            [dealt, dealt + 1]
                .iter()
                .any(|n| board.contains(&format!("相手の手札: {n}枚"))),
            "{board}"
        );
        for name in theirs.iter().filter(|n| !mine.contains(n)) {
            hidden_after_ai_turn += 1;
            for screen in &screens[later.len() - 1..] {
                assert!(!screen.contains(name), "{name} が見えている:\n{screen}");
            }
        }
    }
    assert!(hidden_on_first_turn > 0 && hidden_after_ai_turn > 0);
}
