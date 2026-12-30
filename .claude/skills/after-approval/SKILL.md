---
name: after-approval
description: 自律フェーズ。ゲート PR にリポジトリオーナーが /approve または /revise をコメントした後に実行し、ゲートの種類に応じてマージ・修正・次工程への移行を行う。
---

# ゲート通過後の処理

引数: PR 番号（省略時は、最新のオーナーコメントに `/approve` か `/revise` がある、未マージのゲート PR）

## 1. 確認
- `gh pr view <番号> --json labels,comments,headRefName,state` で、ラベルとコメントを取得する
- **最新の `/approve` または `/revise` が、リポジトリオーナーによるものであることを確認する**。違えば何もせず終了する
- `【Claude】` で始まるコメントは Claude 自身のものなので、応答として扱わない
- すでにマージ済みなら、何もせず終了する

## 2. `/revise <内容>` の場合
| ゲート | 対応 |
|--------|------|
| `gate:milestone` | `/review-results` を実行する |
| `gate:change` | 内容に従って CR・仕様書の変更案を修正し、同じ PR に push してコメントで報告する |
| `gate:stack` / `gate:github` | 内容に従って ADR を修正し、同じ PR に push してコメントで報告する |
| `gate:release` | 内容に従って版番号・区分・リリースノートを直す。版番号を変えたら、ブランチ名はそのままでよいが、`VERSION_FILES`・`docs/releases.md`・`README.md`・PR タイトルをすべて新しい版にそろえる。同じ PR に push してコメントで報告する |

## 3. `/approve` の場合
`gate:milestone` の場合は、マージの前に `/review-results` の「1. 収集と転記」の手順で、コメントの結果を試験項目書に転記してコミットし、確認の返信をする。
`/approve` のコメントでは、書かれていない項目は `○` として転記する。
次のマイルストーンの「着手前の質問」への回答も、このとき `docs/milestones.md` に転記する。回答がなくてもマージしてよい（推奨案で進める）。
記入用シートの注意書き（`※`）や権限の問題などで転記できなかった場合は、マージせずに終える。

`gate:change` の場合は、マージの前に PR ブランチで、CR の状態を「承認」にし、`docs/spec.md` の版を上げて「（承認: YYYY-MM-DD）」にする
（1.0 → 1.1 のように小数点以下を上げる）。`python3 scripts/spec-lint.py --spec --diff main` が通ることを確かめてから、コミットして push する。

共通: PR をマージする（`gh pr merge <番号> --squash --delete-branch`）。CI が必須で失敗している場合はマージせず、原因を直してから再度マージする。

ゲートごとの追加処理:

**`gate:milestone`**
- `docs/milestones.md` の M{n} を `完了` にする
- 試験項目書で `×` や `-` のまま承認された項目や「CR で扱う」とした項目があれば、変更履歴に記録する
- 未着手のマイルストーンが残っていれば、現在のマイルストーンを次に進め、`/next-milestone` を開始する
- すべて完了していれば、フェーズを `6-完了` にし、完了報告を PR にコメントする
- `/release` は自動では実行しない。マージ報告（または完了報告）のコメントに、
  「区切りとして版を付ける場合は、Claude Code で `/release` を実行してください」と 1 行添える

**`gate:change`**
- CR の状態と版は、マージ前に更新済みである
- 影響範囲の表に従って、`docs/milestones.md` と未実施の試験項目書を更新する
  （変わった AC・パラメータの実装とテストの修正は、マイルストーンの作業として行う。受け入れテストの期待値もそこで直す）
- CR の影響範囲に UI デザインがあり、CR の PR に `docs/ui/` の更新が含まれていなければ（`/design-ui` を経ていない CR）、`docs/ui/` を更新する。
  Design が使える環境ではアーティファクトも直して写しを取り直す。使えない環境では写しと `docs/ui/README.md` を直接直し、アーティファクトが古いことを README に書く。
  `docs/ui/design.json` があれば `python3 scripts/ui-design.py extract` で作り直し、実装済みの画面で変わる要素を `docs/ui/pending.json` に足す
- 確認待ちのマイルストーン PR があれば、影響する試験項目に注記する
- 確認待ちの PR がなければ、`/next-milestone` を開始する

**`gate:release`**
- マージした後、`gh pr view <番号> --json mergeCommit -q .mergeCommit.oid` でマージコミットを取得し、`git fetch origin main` する
- 同じ名前のタグがすでにあれば（`git ls-remote --tags origin vX.Y.Z`）、タグを打たずに理由をコメントして終える
- マージコミットに注釈付きタグを打って push する: `git tag -a vX.Y.Z <マージコミット> -m "vX.Y.Z"`、`git push origin vX.Y.Z`
- `docs/releases.md` の区分に応じて、次を行う
  - タグのみ: 何もしない
  - リリース（ノートのみ）: `gh release create vX.Y.Z --verify-tag --title "vX.Y.Z" --notes-file <該当の節を書き出したファイル>`。
    `1.0.0` より前は `--prerelease` を付ける
  - リリース（配布物あり）: 上と同じコマンドに `--draft` を付けて下書きで作る。
    PR に「【Claude】配布物の添付をお願いします」で始まるコメントを投稿し、
    テスト用PCで `DIST_CMD` を実行して配布物を作ること、下書きのリリースのページ（URL）に添付して「Publish release」を押すことを、
    `PLAY_SHELL` で貼り付けて実行できる形で書く（コミットはタグで指定する。
    `cd` の行は書かず、テスト用の clone のフォルダをターミナルで開いて実行するよう案内する）
- `docs/releases.md` の状態を `タグ済み` / `リリース済み` / `下書き（配布物の添付待ち）` のいずれかにし、
  `README.md` の「最新版」から `（確認待ち）` を外す。リリースを作った場合は、リリースのページへのリンクにする
- 中断していた作業があれば再開する。確認待ちのゲートがなく、未着手のマイルストーンがあれば `/next-milestone` を開始する

**`gate:stack` / `gate:github`**
- ADR の決定欄を記入する
- 承認された内容を導入する（`/propose-stack` / `/propose-github` の手順 6 / 手順 4 以降）
- 中断していた作業があれば再開する

## 4. 記録
`docs/milestones.md` の変更履歴に、日付・ゲート・PR 番号・結果を 1 行で追記する。

`README.md` も更新する。
- `gate:milestone`: 「開発状況」の M{n} を `完了` にし、フェーズと最終更新日を書き換える
- `gate:change`: 「開発状況」の表を `docs/milestones.md` に合わせる。CR の影響範囲に README があれば、該当する節（概要・遊び方など）も直す
- `gate:stack`: ツールチェーンや clone の手順が変わったら、「テスト用PCの準備」を直す
- `gate:release`: 「開発状況」の「最新版」を上の処理のとおりにする

milestones.md と README.md の更新は、次に作業するブランチに含めるか、`chore/milestones-{日付}` ブランチの小さな PR として即時マージする。
