//! 画面の流れと入力（spec 3.1、spec 5.1）。

use crate::screen::{self, Screen};
use std::io::{self, BufRead, Write};
use std::sync::Arc;
use tcg_engine_core::{
    Action, Deck, Definition, Error, Event, Match, MatchConfig, PlayerId, RandomAi,
};

const HUMAN: PlayerId = PlayerId(0);

/// 画面を抜けるときの行き先。
enum Exit {
    /// タイトルに戻る。
    Title,
    /// 対戦ツールを終了する。入力が尽きたときも含む。
    Quit,
}

/// 入力した内容。前後の空白を除き、英字は大文字にしてある。空なら Enter だけ。
type Input = Option<String>;

pub(crate) struct Session<'a> {
    input: &'a mut dyn BufRead,
    output: &'a mut dyn Write,
    auto_seed: u32,
}

impl<'a> Session<'a> {
    pub(crate) fn new(
        input: &'a mut dyn BufRead,
        output: &'a mut dyn Write,
        auto_seed: u32,
    ) -> Self {
        Self {
            input,
            output,
            auto_seed,
        }
    }

    pub(crate) fn run(&mut self) -> io::Result<()> {
        loop {
            self.show(&format!(
                "\n==== TCG Engine 対戦ツール {} ====\n 1) 新しい対戦\n Q) 終了",
                tcg_engine_core::VERSION
            ))?;
            let exit = match self.ask("1（新しい対戦）、Q（終了）", |s| {
                matches!(s, "1" | "Q").then(|| s.to_owned())
            })? {
                Some(s) if s == "1" => self.new_match()?,
                _ => Exit::Quit,
            };
            if matches!(exit, Exit::Quit) {
                return self.show("終了します。");
            }
        }
    }

    // ------------------------------------------------------------ 対戦設定

    fn new_match(&mut self) -> io::Result<Exit> {
        let (definition, decks) = sample().map_err(io::Error::other)?;
        self.show(&format!(
            "\n---- 対戦設定（Q でタイトルに戻る） ----\nルール: {}（まだ「打ち消し」と応答がない、途中の内容）\n対戦の種類: 人 対 AI（無作為に選ぶ AI）",
            definition.name
        ))?;

        let names: Vec<&str> = decks.iter().map(|d| d.name.as_str()).collect();
        let mut answers = [0; 3];
        let first = ["乱数で決める", "あなた", "相手"];
        let questions: [(&str, &[&str]); 3] = [
            ("あなたのデッキ", &names),
            ("相手のデッキ", &names),
            ("先攻", &first),
        ];
        for (answer, (title, items)) in answers.iter_mut().zip(questions) {
            match self.choose_item(title, items)? {
                Ok(i) => *answer = i,
                Err(exit) => return Ok(exit),
            }
        }

        self.show(&format!(
            "\n乱数の種（同じ種なら同じ山札の並びになる）\n 0〜{} の数字。空欄なら自動",
            u32::MAX
        ))?;
        let auto = self.auto_seed;
        let seed = self.ask(
            "0 以上の数字、Enter だけ（自動）、Q（タイトルに戻る）",
            |s| match s {
                "Q" => Some(None),
                "" => Some(Some(auto)),
                _ => s.parse::<u32>().ok().map(Some),
            },
        )?;
        let seed = match seed {
            None => return Ok(Exit::Quit),
            Some(None) => return Ok(Exit::Title),
            Some(Some(seed)) => u64::from(seed),
        };

        let config = MatchConfig {
            seed,
            first: match answers[2] {
                1 => Some(HUMAN),
                2 => Some(PlayerId(1)),
                _ => None,
            },
        };
        let decks = [decks[answers[0]].clone(), decks[answers[1]].clone()];
        let (game, events) =
            Match::new(Arc::new(definition), &decks, &config).map_err(io::Error::other)?;
        self.play(game, &events, seed)
    }

    /// 番号の付いた項目から一つ選ぶ。
    fn choose_item(&mut self, title: &str, items: &[&str]) -> io::Result<Result<usize, Exit>> {
        let mut text = format!("\n{title}");
        for (i, item) in items.iter().enumerate() {
            text += &format!("\n {}) {item}", i + 1);
        }
        self.show(&text)?;
        let help = format!("1〜{} の番号、Q（タイトルに戻る）", items.len());
        let answer = self.ask(&help, |s| match s {
            "Q" => Some(None),
            _ => number(s, items.len()).map(Some),
        })?;
        Ok(match answer {
            None => Err(Exit::Quit),
            Some(None) => Err(Exit::Title),
            Some(Some(i)) => Ok(i),
        })
    }

    // ------------------------------------------------------------ 対戦

    fn play(&mut self, mut game: Match, events: &[Event], seed: u64) -> io::Result<Exit> {
        let mut ai = RandomAi::new(seed);
        let mut log = game.visible_events(events, HUMAN);
        // 前に盤面を表示したときまでの、記録の長さ
        let mut shown = 0;
        loop {
            while game.decision_player().is_some_and(|p| p != HUMAN) {
                let player = PlayerId(1);
                let events = ai
                    .choose(&game)
                    .and_then(|action| game.apply(player, &action))
                    .map_err(io::Error::other)?;
                log.extend(game.visible_events(&events, HUMAN));
            }
            if let Some(result) = game.result().cloned() {
                let screen = Screen::new(&game, HUMAN);
                let text = screen.board(&log[shown..]) + &screen::result(&result, HUMAN, seed);
                self.show(&text)?;
                return Ok(
                    match self.ask("Enter か Q（タイトルに戻る）", |s| {
                        matches!(s, "" | "Q").then_some(())
                    })? {
                        Some(()) => Exit::Title,
                        None => Exit::Quit,
                    },
                );
            }

            let screen = Screen::new(&game, HUMAN);
            let text = screen.board(&log[shown..]) + &screen.actions();
            shown = log.len();
            self.show(&text)?;
            let action = match self.choose_action(&screen, &log)? {
                Ok(action) => action,
                Err(exit) => return Ok(exit),
            };
            match game.apply(HUMAN, &action) {
                Ok(events) => log.extend(game.visible_events(&events, HUMAN)),
                // 一覧から選んだ行動なので起きないはずだが、起きても対戦は続けられる
                Err(e) => self.show(&format!("その行動はできません（{}）", e.code()))?,
            }
        }
    }

    /// 行動が決まるまで、調べる・記録などの入力に答える。
    fn choose_action(
        &mut self,
        screen: &Screen,
        log: &[Event],
    ) -> io::Result<Result<Action, Exit>> {
        enum Command {
            Act(usize),
            Inspect(usize),
            Log,
            Quit,
        }
        let help = format!(
            "1〜{} の番号（行動）、I 番号（[ ] の番号のカードを調べる）、L（記録）、Q（中断）",
            screen.action_count()
        );
        loop {
            let command = self.ask(&help, |s| match s {
                "L" => Some(Command::Log),
                "Q" => Some(Command::Quit),
                _ => match s.strip_prefix('I') {
                    Some(n) => number(n.trim(), screen.card_count()).map(Command::Inspect),
                    None => number(s, screen.action_count()).map(Command::Act),
                },
            })?;
            match command {
                None => return Ok(Err(Exit::Quit)),
                Some(Command::Act(i)) => return Ok(Ok(screen.action(i))),
                Some(Command::Inspect(i)) => self.show(&screen.inspect(i))?,
                Some(Command::Log) => self.show(&screen.log(log))?,
                Some(Command::Quit) => match self.choose_item(
                    "対戦を中断しますか？（この対戦は残りません）",
                    &["はい", "いいえ"],
                )? {
                    Ok(0) => return Ok(Err(Exit::Title)),
                    Err(Exit::Quit) => return Ok(Err(Exit::Quit)),
                    _ => self.show(&screen.actions())?,
                },
            }
        }
    }

    // ------------------------------------------------------------ 入出力

    fn show(&mut self, text: &str) -> io::Result<()> {
        writeln!(self.output, "{text}")
    }

    /// 使える入力になるまで聞き直す。入力が尽きたら `None`。
    fn ask<T>(&mut self, help: &str, parse: impl Fn(&str) -> Option<T>) -> io::Result<Option<T>> {
        loop {
            write!(self.output, "> ")?;
            self.output.flush()?;
            let Some(line) = self.read_line()? else {
                self.show("")?;
                return Ok(None);
            };
            if let Some(value) = parse(&line) {
                return Ok(Some(value));
            }
            self.show(&format!("\n使える入力: {help}"))?;
        }
    }

    fn read_line(&mut self) -> io::Result<Input> {
        let mut bytes = Vec::new();
        if self.input.read_until(b'\n', &mut bytes)? == 0 {
            return Ok(None);
        }
        // 文字として読めない入力も、使えない入力として聞き直す
        let line = String::from_utf8_lossy(&bytes);
        Ok(Some(
            line.trim()
                .chars()
                .map(half_width)
                .collect::<String>()
                .to_uppercase(),
        ))
    }
}

/// 日本語入力のまま打った全角の英数字を、半角にそろえる。
fn half_width(c: char) -> char {
    match c {
        '！'..='～' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

/// 1 から `count` までの番号を、0 から数えた位置にする。
fn number(s: &str, count: usize) -> Option<usize> {
    let n: usize = s.parse().ok()?;
    (1..=count).contains(&n).then(|| n - 1)
}

/// 見本ルール A と、その見本デッキ（spec 6.1）。
fn sample() -> Result<(Definition, Vec<Deck>), Error> {
    let definition = Definition::from_json(
        include_str!("../../../rules/sample-a/rules.json"),
        include_str!("../../../rules/sample-a/cards.json"),
    )?;
    let decks = vec![
        Deck::from_json(include_str!("../../../rules/sample-a/decks/attack.json"))?,
        Deck::from_json(include_str!("../../../rules/sample-a/decks/defense.json"))?,
    ];
    Ok((definition, decks))
}

#[cfg(test)]
mod tests {
    use super::{half_width, number};

    #[test]
    fn numbers_start_at_one() {
        assert_eq!(number("1", 3), Some(0));
        assert_eq!(number("3", 3), Some(2));
        assert_eq!(number("0", 3), None);
        assert_eq!(number("4", 3), None);
        assert_eq!(number("x", 3), None);
    }

    #[test]
    fn full_width_input_is_accepted() {
        assert_eq!(
            "Ｉ　１２".chars().map(half_width).collect::<String>(),
            "I 12"
        );
    }
}
