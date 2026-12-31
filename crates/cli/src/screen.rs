//! 盤面・出来事・行動の、文字による表示（spec 5.2）。

use std::fmt::Write;
use tcg_engine_core::{
    Action, CardId, CardRef, CardView, ChoiceView, Definition, EndReason, Event, Match,
    MatchResult, MatchView, PlayerId, PlayerView, Target,
};

/// ある時点の対戦を、一人のプレイヤーの目線で表示する。
pub(crate) struct Screen<'a> {
    definition: &'a Definition,
    view: MatchView,
    me: PlayerId,
    actions: Vec<Action>,
    /// 番号を付けて表示するカード。相手の場・自分の場・自分の手札の順に並ぶ。
    cards: Vec<CardView>,
}

impl<'a> Screen<'a> {
    pub(crate) fn new(game: &'a Match, me: PlayerId) -> Self {
        let definition = game.definition();
        let view = game.view(me);
        let cards = by_side(&view, me)
            .into_iter()
            .flat_map(|p| listed_zones(definition, p))
            .flat_map(|(_, cards)| cards.to_vec())
            .chain(looked_cards(&view).to_vec())
            .collect();
        Self {
            actions: game.actions(),
            definition,
            view,
            me,
            cards,
        }
    }

    pub(crate) fn action_count(&self) -> usize {
        self.actions.len()
    }

    pub(crate) fn card_count(&self) -> usize {
        self.cards.len()
    }

    pub(crate) fn action(&self, index: usize) -> Action {
        self.actions[index].clone()
    }

    // ------------------------------------------------------------ 盤面

    pub(crate) fn board(&self, recent: &[Event]) -> String {
        let phase = self
            .definition
            .phases
            .iter()
            .find(|p| p.id == self.view.phase);
        let mut s = format!(
            "\n======== ターン {} ・ {}の番 ・ {} ========\n",
            self.view.turn,
            self.who(self.view.active_player),
            phase.map_or("", |p| &p.name)
        );
        for p in by_side(&self.view, self.me) {
            self.side(&mut s, p);
        }
        let looked = looked_cards(&self.view);
        if !looked.is_empty() {
            s += "見ているカード:\n";
            for card in looked {
                let _ = writeln!(s, "    {}", self.card_line(card));
            }
        }
        if !recent.is_empty() {
            s += "-- 直前の出来事 --\n";
            s += &self.events(recent);
        }
        s
    }

    fn side(&self, s: &mut String, p: &PlayerView) {
        let mut parts: Vec<String> = p
            .values
            .iter()
            .map(|(id, n)| format!("{} {n}", self.definition.player_values[id].name))
            .collect();
        let listed = listed_zones(self.definition, p);
        for (id, zone) in &p.zones {
            let name = &self.definition.zones[id].name;
            if zone.cards.is_none() && p.id != self.me && listed_when_mine(self.definition, id) {
                parts.push(format!("相手の{name}: {}枚", zone.count));
            } else if !listed.iter().any(|(z, _)| *z == id) {
                parts.push(format!("{name} {}枚", zone.count));
            }
        }
        let _ = writeln!(s, "【{}】{}", self.who(p.id), parts.join(" ・ "));
        for (id, cards) in listed {
            let name = &self.definition.zones[id].name;
            if cards.is_empty() {
                let _ = writeln!(s, "  {name}: なし");
                continue;
            }
            let _ = writeln!(s, "  {name}:");
            for card in cards {
                let can_attack = self.actions.contains(&Action::Attack { card: card.id });
                let mark = if can_attack {
                    " ← 攻撃できる"
                } else {
                    ""
                };
                // これから使うカードは、選ぶ前に効果が分かるようにする
                let text = &self.definition.cards[&card.card].text;
                let text = if listed_when_mine(self.definition, id) && !text.is_empty() {
                    format!(" … {text}")
                } else {
                    String::new()
                };
                let _ = writeln!(s, "    {}{mark}{text}", self.card_line(card));
            }
        }
    }

    /// `[3] 見習い剣士（マナ 1 ・ 攻撃 2 ・ 体力 1）` の形。
    fn card_line(&self, card: &CardView) -> String {
        let d = &self.definition.cards[&card.card];
        let costs = d
            .cost
            .iter()
            .map(|(id, n)| format!("{} {n}", self.definition.player_values[id].name));
        let values = card.values.iter().map(|(id, n)| match d.values.get(id) {
            Some(base) if base != n => format!("{} {n}/{base}", value_name(id)),
            _ => format!("{} {n}", value_name(id)),
        });
        let tags = card.tags.iter().map(|t| self.definition.tags[t].clone());
        let marks = card
            .marks
            .iter()
            .map(|(id, n)| format!("{} {n}個", self.definition.marks[id]));
        let parts: Vec<String> = costs.chain(values).chain(tags).chain(marks).collect();
        format!("{}（{}）", self.numbered(card.id), parts.join(" ・ "))
    }

    /// 効果を持つカードの名前。使っている途中のカードは、盤面にない。
    fn source(&self, id: CardId) -> String {
        let effects = &self.view.effects;
        match effects.iter().find(|e| e.card.id == id) {
            Some(e) => format!("「{}」", self.name(&e.card.card)),
            None => self.numbered(id),
        }
    }

    /// `[3] 見習い剣士` の形。番号を付けていないカードは、名前だけにする。
    fn numbered(&self, id: CardId) -> String {
        match self.cards.iter().position(|c| c.id == id) {
            Some(i) => format!("[{}] {}", i + 1, self.name(&self.cards[i].card)),
            None => String::from("カード"),
        }
    }

    fn name<'b>(&'b self, card: &'b str) -> &'b str {
        self.definition.cards.get(card).map_or(card, |c| &c.name)
    }

    fn who(&self, player: PlayerId) -> &'static str {
        if player == self.me {
            "あなた"
        } else {
            "相手"
        }
    }

    // ------------------------------------------------------------ 行動

    pub(crate) fn actions(&self) -> String {
        let mut s = match &self.view.choice {
            None => String::from("-- 行動を選んでください --\n"),
            Some(ChoiceView::AttackTarget { attacker }) => {
                format!(
                    "-- {} で攻撃する相手を選んでください --\n",
                    self.numbered(*attacker)
                )
            }
            Some(ChoiceView::MoveCard { to, remaining, .. }) => format!(
                "-- {}に移すカードを選んでください（残り {remaining} 枚） --\n",
                self.definition.zones[to].name
            ),
            Some(ChoiceView::Mode { card, .. }) => {
                format!("-- {} の効果を選んでください --\n", self.source(*card))
            }
            Some(ChoiceView::Target { card, remaining }) => format!(
                "-- {} の対象を選んでください（残り {remaining}） --\n",
                self.source(*card)
            ),
            Some(ChoiceView::Card { card, remaining }) => format!(
                "-- {}カードを選んでください（残り {remaining} 枚） --\n",
                card.map_or(String::new(), |c| format!("{} の効果で、", self.source(c)))
            ),
            Some(ChoiceView::LookedCard { to, remaining, .. }) => format!(
                "-- 見ているカードから、{}に移すカードを選んでください（残り {remaining} 枚） --\n",
                self.definition.zones[to].name
            ),
        };
        for (i, action) in self.actions.iter().enumerate() {
            let _ = writeln!(s, " {}) {}", i + 1, self.action_line(action));
        }
        s + "（I 番号: [ ] の番号のカードを調べる ・ L: 記録 ・ Q: 中断）"
    }

    fn action_line(&self, action: &Action) -> String {
        match action {
            Action::UseCard { action, card } => format!(
                "{} を{}",
                self.numbered(*card),
                self.definition.actions[action].name
            ),
            Action::Attack { card } => format!("{} で攻撃する", self.numbered(*card)),
            Action::ChooseCard { card } => self.numbered(*card),
            Action::ChoosePlayer { player } => format!("{}（プレイヤー）", self.who(*player)),
            Action::Cancel => "やめる".into(),
            Action::Done => "選び終える".into(),
            Action::ChooseMode { mode } => match &self.view.choice {
                Some(ChoiceView::Mode { modes, .. }) => modes[*mode].clone(),
                _ => format!("効果 {}", mode + 1),
            },
            Action::EndPhase => self
                .definition
                .phases
                .iter()
                .find(|p| p.id == self.view.phase)
                .and_then(|p| p.end_name.clone())
                .unwrap_or_else(|| "フェーズを終える".into()),
            Action::Concede => "投了する".into(),
        }
    }

    pub(crate) fn inspect(&self, index: usize) -> String {
        let card = &self.cards[index];
        let text = &self.definition.cards[&card.card].text;
        let text = if text.is_empty() {
            "効果なし"
        } else {
            text
        };
        format!("{}\n    {text}", self.card_line(card))
    }

    pub(crate) fn log(&self, events: &[Event]) -> String {
        format!("-- 記録 --\n{}-- 記録の終わり --", self.events(events))
    }

    // ------------------------------------------------------------ 出来事

    /// 一行に一つずつ並べる。中身の見えないカードを続けて引いたら、一行にまとめる。
    fn events(&self, events: &[Event]) -> String {
        let mut s = String::new();
        let mut rest = events;
        while let Some(event) = rest.first() {
            let same = rest.iter().take_while(|e| *e == event).count();
            let line = match event {
                Event::CardMoved {
                    player, card: None, ..
                } if self.is_draw(event) => {
                    Some(format!("{}がカードを {same} 枚引いた", self.who(*player)))
                }
                _ => self.event(event),
            };
            if let Some(line) = line {
                let _ = writeln!(s, " ・{line}");
            }
            // まとめたのは、中身の見えないカードの移動だけ
            let hidden = matches!(event, Event::CardMoved { card: None, .. });
            rest = &rest[if hidden { same } else { 1 }..];
        }
        s
    }

    /// 山札から、持ち主だけが見えるゾーン（手札）への移動か。
    fn is_draw(&self, event: &Event) -> bool {
        matches!(event, Event::CardMoved { from, to, .. }
            if *from == self.definition.deck_zone && listed_when_mine(self.definition, to))
    }

    /// 出来事を一行の文にする。表示しなくてよいものは `None`。
    fn event(&self, event: &Event) -> Option<String> {
        let zone = |id: &str| &self.definition.zones[id].name;
        let card = |c: &Option<CardRef>| {
            c.as_ref().map_or("カード".into(), |c| {
                format!("「{}」", self.name(&c.card))
            })
        };
        Some(match event {
            Event::MatchStarted { first } => format!("対戦開始。先攻は{}", self.who(*first)),
            Event::TurnStarted { turn, player } => {
                format!("── ターン {turn}（{}の番）", self.who(*player))
            }
            Event::PhaseStarted { .. } => return None,
            Event::ZoneShuffled { player, zone: z } => {
                format!("{}が{}を混ぜた", self.who(*player), zone(z))
            }
            // 使ったカードそのものの移動は、「場に出した」などの行で分かる
            Event::CardMoved { card, cause, .. } if card.is_some() && card == cause => {
                return None;
            }
            Event::CardMoved {
                player, card: c, ..
            } if self.is_draw(event) => format!("{}が{}を引いた", self.who(*player), card(c)),
            Event::CardUsed {
                player,
                card,
                action,
            } => format!(
                "{}が「{}」を{}",
                self.who(*player),
                self.name(&card.card),
                past(&self.definition.actions[action].name)
            ),
            Event::CardMoved {
                player,
                card: c,
                from,
                to,
                ..
            } => format!(
                "{}の{}が{}から{}へ",
                self.who(*player),
                card(c),
                zone(from),
                zone(to)
            ),
            Event::MoveFailed {
                player,
                card: c,
                to,
                ..
            } => format!(
                "{}の{}は、{}に空きがなく移れなかった",
                self.who(*player),
                card(c),
                zone(to)
            ),
            Event::DrawFailed { player, count } => {
                format!("{}はカードを {count} 枚引けなかった", self.who(*player))
            }
            Event::ValueChanged {
                target,
                value,
                before,
                after,
                cause,
            } => {
                let name = match target {
                    Target::Player(_) => &self.definition.player_values[value].name,
                    Target::Card(_) => value_name(value),
                };
                let cause = cause
                    .as_ref()
                    .map_or(String::new(), |c| format!("（{}）", self.name(&c.card)));
                format!("{}の{name} {before} → {after}{cause}", self.target(target))
            }
            Event::Attacked {
                player,
                attacker,
                target,
            } => format!(
                "{}の「{}」が、{}を攻撃",
                self.who(*player),
                self.name(&attacker.card),
                self.target(target)
            ),
            Event::MatchEnded { .. } => "対戦終了".into(),
            Event::Triggered { player, card } => {
                format!("{}の「{}」の効果", self.who(*player), self.name(&card.card))
            }
            Event::TargetsLost { card, .. } => format!(
                "「{}」は対象がいなくなり、何も起きなかった",
                self.name(&card.card)
            ),
            Event::CardRevealed { player, card } => format!(
                "{}が「{}」を見せた",
                self.who(*player),
                self.name(&card.card)
            ),
            Event::CardCreated {
                player,
                card: c,
                to,
                ..
            } => format!("{}の{}に{}ができた", self.who(*player), zone(to), card(c)),
            Event::CreateFailed {
                player,
                card,
                count,
            } => format!(
                "{}は「{}」を {count} 枚作れなかった",
                self.who(*player),
                self.name(card)
            ),
            Event::TagGranted { card, tag, .. } => format!(
                "「{}」が{}を得た",
                self.name(&card.card),
                self.definition.tags[tag]
            ),
            Event::MarksChanged {
                card,
                mark,
                before,
                after,
                ..
            } => format!(
                "「{}」の{} {before} → {after}",
                self.name(&card.card),
                self.definition.marks[mark]
            ),
            Event::ExtraTurnGained { player } => {
                format!("{}が追加のターンを得た", self.who(*player))
            }
            Event::PhaseSkipped { player, phase } => format!(
                "{}の{}を飛ばした",
                self.who(*player),
                self.definition
                    .phases
                    .iter()
                    .find(|p| p.id == *phase)
                    .map_or(phase, |p| &p.name)
            ),
        })
    }

    fn target(&self, target: &Target) -> String {
        match target {
            Target::Player(p) => self.who(*p).to_owned(),
            Target::Card(c) => format!("「{}」", self.name(&c.card)),
        }
    }
}

pub(crate) fn result(result: &MatchResult, me: PlayerId, seed: u64) -> String {
    let winner = match result.winner {
        Some(p) if p == me => "あなたの勝ち",
        Some(_) => "相手の勝ち",
        None => "引き分け",
    };
    let reason = match &result.reason {
        EndReason::Concede { .. } => "投了",
        EndReason::Rule { name, .. } => name,
    };
    format!(
        "\n######## 結果 ########\n{winner}\n理由: {reason}\nターンの数: {}\n乱数の種: {seed}\n（Enter: タイトルに戻る）",
        result.turns
    )
}

/// 相手を先に、自分を後に並べる。
fn by_side(view: &MatchView, me: PlayerId) -> Vec<&PlayerView> {
    let (mine, others): (Vec<_>, Vec<_>) = view.players.iter().partition(|p| p.id == me);
    others.into_iter().chain(mine).collect()
}

/// カードを一枚ずつ表示するゾーン。場のような枚数の上限があるゾーンと、持ち主だけに見えるゾーンとする。
/// 捨て札のように増え続けるゾーンは、枚数だけを表示する。
fn listed_zones<'v>(d: &Definition, p: &'v PlayerView) -> Vec<(&'v String, &'v [CardView])> {
    p.zones
        .iter()
        .filter(|(id, _)| d.zones[*id].capacity.is_some() || listed_when_mine(d, id))
        .filter_map(|(id, z)| Some((id, z.cards.as_deref()?)))
        .collect()
}

fn listed_when_mine(d: &Definition, zone: &str) -> bool {
    d.zones[zone].visible_to == tcg_engine_core::definition::Visibility::Owner
}

/// 能力の表示名。定義には ID だけがあるため、見本ルールで使うものをここで決める。
fn value_name(id: &str) -> &str {
    match id {
        "attack" => "攻撃",
        "health" => "体力",
        _ => id,
    }
}

/// 選んでいる途中で見ているカード。
fn looked_cards(view: &MatchView) -> &[CardView] {
    match &view.choice {
        Some(ChoiceView::LookedCard { cards, .. }) => cards,
        _ => &[],
    }
}

/// 「場に出す」を「場に出した」、「使う」を「使った」にする。
fn past(name: &str) -> String {
    if let Some(stem) = name.strip_suffix('す') {
        format!("{stem}した")
    } else if let Some(stem) = name.strip_suffix('う') {
        format!("{stem}った")
    } else {
        format!("{name}（実行）")
    }
}
