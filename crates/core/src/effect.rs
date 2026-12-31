//! 効果（spec 4.7〜4.9）。「いつ・対象・何をする」を、JSON の部品の組み合わせで書く。
//!
//! # カードの効果
//! カード定義には、次の項目で効果を書く。どれも省略できる。
//!
//! | 項目 | 内容 |
//! |------|------|
//! | `tags` | 性質やタグの ID の一覧。ルール定義の `tags` で決めたものを書く |
//! | `on_use` | カードを使ったときの効果。行動の処理の `card_effect` のところで起きる |
//! | `triggers` | 誘発する効果の一覧（spec 4.8）。カードがルール定義の `play_zones` にある間だけ働く。そこを離れたときの誘発も起きる |
//! | `while_in_play` | カードが `play_zones` にある間だけ続く効果の一覧（spec 4.9）。`{cards, value, add}`・`{cards, value, set}`・`{cards, tag}` |
//!
//! `on_use` は `{targets?, do}` か `{modes: [{name, targets?, do}]}`。`modes` は、使うプレイヤーが一つを選ぶ。
//! `while_in_play` の `cards` は、`"self"` かゾーンの中のカード（下の「カードの指定」）。`add` と `set` は整数。
//! この中の `tag` の条件は、カード定義に書いたタグだけを見る。
//!
//! 使うときの選択（効果と対象）は、コストを払う前に行い、すべてを選び終えるまでは [`Action::Cancel`] でやめられる。
//!
//! [`Action::Cancel`]: crate::Action::Cancel
//!
//! # 対象
//! `targets` は `{cards?, players?, count?, up_to?}` の一覧。上から順に、一つずつ選ぶ。
//!
//! - `cards`: ゾーンの中のカード（下の「カードの指定」の `{zone, ...}`）
//! - `players`: `you`・`opponent`・`all`。`cards` と両方を書くと、どちらからでも選べる
//! - `count`: 選ぶ数。省略すると 1。同じ対象は、一つの項目の中では一度しか選べない
//! - 使うカードそのものは、手札などを指しても選べない
//! - `up_to`: `true` なら、`count` より少なくてもよい（[`Action::Done`] で選び終える）
//!
//! 効果を行うときに条件に合わなくなった対象は飛ばす。すべての対象が合わなければ、効果全体を行わず、
//! [`Event::TargetsLost`] を通知する。
//!
//! [`Action::Done`]: crate::Action::Done
//! [`Event::TargetsLost`]: crate::Event::TargetsLost
//!
//! # 誘発
//! `triggers` の一つは `{when, ..., targets?, do}` か `{when, ..., modes}`。持ち主が対象を選び、やめることはできない。
//! 選べる対象が足りなければ、何も起きない。誘発は、きっかけになった処理をすべて行い、状態の確認をした後に、起きた順に行う。
//! 同時に起きたものは、ターンのプレイヤーのものを先に、その中では先に場に出たカードのものを先に行う。
//!
//! | `when` | 項目 | 起きるとき |
//! |--------|------|------------|
//! | `moved` | `from?`, `to?` | カードがゾーンを移った。「場に出たとき」は `to`、「倒れたとき」は `from` と `to` で書く |
//! | `attacks` | | カードが攻撃した |
//! | `damaged` | | カードがダメージを受けた |
//! | `used` | | カードが使われた |
//! | `phase_start`・`phase_end` | `phase`, `of?` | フェーズの始め・終わり。`of` は、だれのターンか（省略すると `you`） |
//!
//! 上の四つは、どのカードに起きたときかを `who`（`self`・`others`・`any`。省略すると `self`）、`of?`・`type?`・`tag?` で絞れる（`of` を省略すると、どちらのプレイヤーのカードでもよい）。
//! そのカードは、処理の中で `"it"` と書いて指せる。
//!
//! # カードの指定（`cards`）
//! - `"self"`: この効果を持つカード
//! - `"it"`: 誘発のきっかけになったカード。`for_each`・`choose`・`random` の中では、いま処理しているカード
//! - `"targets"`・`{"targets": n}`: 選んだ対象のすべて・`targets` の `n` 番目（0 から数える）の対象
//! - `{zone, of?, type?, tag?, other?}`: ゾーンの中のカード。`of` は `you`・`opponent`・`all`（省略すると `all`）。
//!   `other` が `true` なら、この効果を持つカードを除く
//!
//! # プレイヤーの指定（`player`）
//! `"you"`（効果を使うプレイヤー。省略したとき）・`"opponent"`・`"all"`・`"targets"`・`{"targets": n}`。
//! `damage` と `heal` の `to` には、カードの指定か、`"you"`・`"opponent"`・`"all_players"` を書く。
//!
//! # 処理（`do`）
//! 一覧に書いた順に行う。フェーズ・開始手順・行動の処理でも、同じ部品を使える（対象・`"self"`・`"it"` は、あるところだけ）。
//!
//! | `op` | 項目 | 内容 |
//! |------|------|------|
//! | `add`・`set` | `player?`, `value`, `amount` | プレイヤーの値を増やす（負の数で減らす）・決まった値にする |
//! | `draw` | `player?`, `from`, `to`, `count` | `from` の上から移す |
//! | `shuffle` | `player?`, `zone` | 混ぜる |
//! | `ready` | `player?`, `zone` | ゾーンのカードの、攻撃した回数を 0 に戻す |
//! | `choose_and_move` | `player?`, `from`, `to`, `count` | そのプレイヤーが、一枚ずつ選んで移す |
//! | `look_and_move` | `player?`, `from`, `look`, `to`, `count`, `up_to?`, `rest?` | `from` の上から `look` 枚を見て、`count` 枚を選んで移す。残りは `rest`（`top`・`bottom`。省略すると `top`）に戻す |
//! | `move_self` | `to` | 使ったカードを移す（行動の `do` の、一番外側だけ） |
//! | `card_effect` | | 使ったカードの `on_use` を行う（行動の `do` の、一番外側だけ） |
//! | `move` | `cards`, `to`, `position?` | 持ち主の `to` に移す。`position` は `top`・`bottom`（省略すると `bottom`） |
//! | `reveal` | `cards` | 両者に見せる |
//! | `create` | `player?`, `card`, `to`, `count?` | カード定義の ID を指定して、新しいカードを作る |
//! | `damage`・`heal` | `to`, `amount` | ダメージを与える・回復する。カードはルール定義の `health`、プレイヤーは `player_health` が変わる。カードの回復は受けたダメージの分まで、プレイヤーの回復はその値の `max` まで |
//! | `modify` | `cards`, `value`, `add` か `set`, `until` | 能力を増やす・決まった値にする。`until` は `end_of_turn`・`leaves`（ゾーンを移るまで） |
//! | `grant` | `cards`, `tag`, `until` | 性質を与える |
//! | `mark` | `cards`, `mark`, `amount` | 印を付ける（負の数で外す）。ルール定義の `marks` の ID を書く |
//! | `extra_turn` | `player?` | 今のターンの後に、追加のターンを得る |
//! | `skip_phase` | `player?`, `phase` | そのプレイヤーの、次のそのフェーズを飛ばす |
//! | `end_turn` | | 今の処理の後、残りのフェーズを飛ばしてターンを終える |
//! | `end_match` | `winner`, `id`, `name` | 対戦を終える。`winner` は `you`・`opponent`・`none`（引き分け） |
//! | `if` | `condition`, `then`, `else?` | 条件で分ける |
//! | `repeat` | `count`, `do` | くり返す |
//! | `for_each` | `cards`, `do` | カードのそれぞれに行う |
//! | `choose` | `player?`, `cards`, `count`, `up_to?`, `do` | 効果の途中でカードを選び、選んだそれぞれに行う |
//! | `random` | `cards`, `count`, `do` | 無作為に選んだカードのそれぞれに行う |
//!
//! 「カードを捨てる」は、捨て札のゾーンへの `move` か `choose_and_move` で書く。
//!
//! # 数（`amount`・`count` など）
//! 整数か、次のどれか。`of` のプレイヤーは `you`（省略したとき）・`opponent`・`all`（合計）。
//!
//! | 書き方 | 値 |
//! |--------|----|
//! | `{"value": ID, "of"?}` | プレイヤーの値 |
//! | `{"cards_in": ゾーン, "of"?}` | ゾーンのカードの枚数 |
//! | `{"count": カードの指定}` | 当てはまるカードの枚数 |
//! | `{"card_value": ID, "cards": カードの指定}` | カードの能力の値の合計 |
//! | `{"marks": ID, "cards": カードの指定}` | カードに付いている印の数の合計 |
//! | `"turn"` | 今のターンの数 |
//! | `{"subtract": [a, b]}` | 引き算 |
//! | `{"add": [...]}`・`{"multiply": [...]}`・`{"max": [...]}`・`{"min": [...]}` | 足し算・掛け算・最大・最小 |
//!
//! 枚数・回数・ダメージ・回復の量は、0 より小さければ 0 として扱う（spec 4.20）。
//!
//! # 条件（`condition`）
//! `{"at_least": [a, b]}`（a が b 以上）・`{"at_most": [a, b]}`・`{"equal": [a, b]}`・`{"all": [...]}`・`{"any": [...]}`・`{"not": 条件}`。

/// [`Definition`](crate::Definition) の `blocks` の添え字。
pub(crate) type BlockId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    You,
    Opponent,
    All,
}

/// ゾーンの中のカードの条件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Filter {
    pub zone: String,
    pub of: Side,
    pub card_type: Option<String>,
    pub tag: Option<String>,
    pub other: bool,
}

/// カードやプレイヤーの指定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Who {
    SelfCard,
    It,
    /// 対象のすべてか、`targets` の何番目か。
    Targets(Option<usize>),
    Zone(Filter),
    Player(Side),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Amount {
    Int(i64),
    Value(String, Side),
    CardsIn(String, Side),
    Count(Who),
    CardValue(String, Who),
    Marks(String, Who),
    Turn,
    Subtract(Box<(Amount, Amount)>),
    Add(Vec<Amount>),
    Multiply(Vec<Amount>),
    Max(Vec<Amount>),
    Min(Vec<Amount>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Condition {
    AtLeast(Amount, Amount),
    AtMost(Amount, Amount),
    Equal(Amount, Amount),
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
}

/// 続く効果の期間。カードが場にある間の効果は、カード定義の `while_in_play` に書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Until {
    EndOfTurn,
    Leaves,
}

/// 能力の変え方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change<T = i64> {
    Add(T),
    Set(T),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Op {
    Add {
        player: Who,
        value: String,
        amount: Amount,
    },
    Set {
        player: Who,
        value: String,
        amount: Amount,
    },
    Draw {
        player: Who,
        from: String,
        to: String,
        count: Amount,
    },
    Shuffle {
        player: Who,
        zone: String,
    },
    Ready {
        player: Who,
        zone: String,
    },
    ChooseAndMove {
        player: Who,
        from: String,
        to: String,
        count: Amount,
    },
    LookAndMove {
        player: Who,
        from: String,
        look: Amount,
        to: String,
        count: Amount,
        up_to: bool,
        rest_to_bottom: bool,
    },
    MoveSelf {
        to: String,
    },
    CardEffect,
    Move {
        cards: Who,
        to: String,
        top: bool,
    },
    Reveal {
        cards: Who,
    },
    Create {
        player: Who,
        card: String,
        to: String,
        count: Amount,
    },
    Damage {
        to: Who,
        amount: Amount,
    },
    Heal {
        to: Who,
        amount: Amount,
    },
    Modify {
        cards: Who,
        value: String,
        change: (Change<()>, Amount),
        until: Until,
    },
    Grant {
        cards: Who,
        tag: String,
        until: Until,
    },
    Mark {
        cards: Who,
        mark: String,
        amount: Amount,
    },
    ExtraTurn {
        player: Who,
    },
    SkipPhase {
        player: Who,
        phase: String,
    },
    EndTurn,
    EndMatch {
        /// 空なら引き分け。
        winner: Option<Side>,
        id: String,
        name: String,
    },
    If {
        condition: Condition,
        then: BlockId,
        otherwise: BlockId,
    },
    Repeat {
        count: Amount,
        block: BlockId,
    },
    ForEach {
        cards: Who,
        block: BlockId,
    },
    Choose {
        player: Who,
        cards: Who,
        count: Amount,
        up_to: bool,
        block: BlockId,
    },
    Random {
        cards: Who,
        count: Amount,
        block: BlockId,
    },
}

/// 対象の選び方の一つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TargetRule {
    pub cards: Option<Filter>,
    pub players: Option<Side>,
    pub count: usize,
    pub up_to: bool,
}

/// 選べる効果の一つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mode {
    /// 選ばせる効果（`modes`）でなければ空。
    pub name: String,
    pub targets: Vec<TargetRule>,
    pub block: BlockId,
}

/// カードを使ったときか、誘発したときの効果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Effect {
    /// 一つ以上ある。
    pub modes: Vec<Mode>,
    /// 効果をプレイヤーが選ぶ（`modes` と書いた）。
    pub choose_mode: bool,
}

/// カードに起きる出来事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CardEvent {
    Moved {
        from: Option<String>,
        to: Option<String>,
    },
    Attacks,
    Damaged,
    Used,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Subject {
    SelfCard,
    Others,
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum When {
    Card {
        event: CardEvent,
        who: Subject,
        of: Side,
        card_type: Option<String>,
        tag: Option<String>,
    },
    Phase {
        phase: String,
        /// 始めでなければ、終わり。
        start: bool,
        of: Side,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Trigger {
    pub when: When,
    pub effect: Effect,
}

/// 場にある間だけ続く効果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Continuous {
    /// [`Who::SelfCard`] か [`Who::Zone`]。
    pub cards: Who,
    pub gives: Gives,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Gives {
    Value(String, Change),
    Tag(String),
}
