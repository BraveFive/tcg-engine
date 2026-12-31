//! 対戦ツールの起動。

use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() -> io::Result<()> {
    // 種を空欄にしたときだけ使う。同じ種を指定すれば、同じ対戦を再現できる
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.subsec_nanos());
    tcg_engine_cli::run(&mut io::stdin().lock(), &mut io::stdout().lock(), seed)
}
