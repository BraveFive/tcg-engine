---
name: resume
description: セッションを開始・再開したときに、docs/milestones.md と GitHub 上のゲート PR の状態から、次に何をすべきかを判断して実行する。「続けて」「再開して」と言われたときに使う。
---

# 再開

会話の記憶ではなく、ファイルと GitHub の状態から判断する。

## 1. 状態を集める
- `docs/milestones.md` のフェーズと現在のマイルストーン
- `git status`（未コミットの変更があれば、その内容を確認する）
- 未マージのゲート PR: `gh pr list --state open --json number,title,labels,headRefName`
- それぞれのゲート PR について、最新のオーナーコメント（`/approve` / `/revise` の有無）
- 下書きのリリース: `gh release list --json tagName,isDraft -q '.[] | select(.isDraft) | .tagName'`
  （あれば、配布物の添付と公開を人間が待っていることを、どの行に当たっても報告に含める）
  `docs/releases.md` で `下書き（配布物の添付待ち）` の版が、すでに公開されていれば、状態を `リリース済み` にする
  （次に作業するブランチに含める）

## 2. 判断
上から順に、最初に当てはまるものを行う。

| 状態 | 行動 |
|------|------|
| フェーズ 0〜4 | 対応する Skill（`/kickoff` `/design-ui` `/propose-stack` `/propose-github` `/plan-milestones`）を途中から再開する |
| ゲート PR に、未処理の `/approve` か `/revise` がある | `/after-approval <番号>` |
| ゲート PR があり、オーナーの新しい応答がない | 何が確認待ちかを人間に短く報告して終了する |
| ゲート PR はなく、実装中のマイルストーンがある | そのブランチに切り替えて `/next-milestone` の続きから行う |
| ゲート PR はなく、未着手のマイルストーンがある | `/next-milestone` |
| フェーズ 6-完了 | 完了していることを報告して終了する。最新のタグより後に main のコミットがあれば、`/release` を実行できることを添える |

「未処理」は、そのコメントより後に Claude の処理報告コメント（`【Claude】` で始まるもの）や push がないことで判断する。
Claude の認証はオーナーと同じアカウントのことがあるため、コメントの作成者ではなくこの印で Claude のコメントを見分ける。
