//! 決まった入力に対する画面の全体を、確かめてある正解と比べる。
//!
//! 表示を意図して変えたら、`UPDATE_TRANSCRIPT=1 cargo test -p tcg-engine-cli --test transcript` で
//! 正解を作り直し、差分を目で見て確かめる。

use std::path::Path;

/// 種 51・攻めのデッキ同士・先攻あなたで、勝つまで遊ぶ。選択の巻物の対象を選ぶ途中で、一度やめる。
const WIN: &str = "1 1 1 2 51 1 1 1 6 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 7 2 3 7 2 1 1 1 1 1";

fn run(inputs: &[&str], auto_seed: u32) -> String {
    let input = inputs.join("\n") + "\n";
    let mut output = Vec::new();
    tcg_engine_cli::run(&mut input.as_bytes(), &mut output, auto_seed).unwrap();
    String::from_utf8(output).unwrap()
}

#[test]
fn whole_match_looks_as_expected() {
    let mut inputs: Vec<&str> = WIN.split(' ').collect();
    // 途中で、記録・カードの説明・中断の取りやめを使う
    inputs.splice(8..8, ["l", "i 1", "I2", "Q", "2"]);
    inputs.push("Q");
    inputs.push("q");
    inputs.push("これは読まれない");
    let screen = run(&inputs, 0);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/transcript.txt");
    if std::env::var_os("UPDATE_TRANSCRIPT").is_some() {
        std::fs::write(&path, &screen).unwrap();
    }
    // Windows で取り出すと、改行が CRLF になることがある
    let expected = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    for (i, (line, expected)) in screen.lines().zip(expected.lines()).enumerate() {
        assert_eq!(line, expected, "{} 行目", i + 1);
    }
    assert_eq!(screen.lines().count(), expected.lines().count());
}

#[test]
fn leaving_and_losing() {
    let title = "==== TCG Engine 対戦ツール";
    let count = |s: &str, text: &str| s.matches(text).count();

    // 設問の途中と、種の設問から、タイトルに戻る
    assert_eq!(count(&run(&["1", "Q"], 0), title), 2);
    assert_eq!(count(&run(&["1", "1", "1", "1", "Q"], 0), title), 2);
    // 対戦を中断する。中断の確認で Q を入力しても、対戦に戻る
    let screen = run(&["1", "1", "1", "1", "7", "Q", "Q", "Q", "1"], 0);
    assert_eq!(count(&screen, title), 2);
    assert_eq!(count(&screen, "対戦を中断しますか"), 2);
    // 中断の確認で入力が尽きたら、終了する
    let screen = run(&["1", "1", "1", "1", "7", "Q"], 0);
    assert_eq!(count(&screen, title), 1);
    assert_eq!(count(&screen, "終了します。"), 1);

    // 種を空欄にすると、渡した種を使う。種 5・先攻あなたの最初の画面では、3 が投了になる
    let screen = run(&["1", "1", "1", "2", "", "3", ""], 5);
    assert!(screen.contains("相手の勝ち\n理由: 投了\nターンの数: 1\n乱数の種: 5\n"));
    assert_eq!(count(&screen, title), 2);
}

#[test]
fn first_player_follows_the_answer() {
    for (answer, first) in [("2", "あなた"), ("3", "相手")] {
        for seed in ["1", "2", "3"] {
            let screen = run(&["1", "1", "1", answer, seed], 0);
            assert!(
                screen.contains(&format!("先攻は{first}\n")),
                "{answer} {seed}"
            );
        }
    }
}
