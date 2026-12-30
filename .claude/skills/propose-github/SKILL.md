---
name: propose-github
description: フェーズ3（G2）。このプロジェクトで使う GitHub 機能（Actions・ラベル・ブランチ保護・Secrets 等）を提案し、承認されたものだけを導入する。GitHub 設定の追加・変更が必要になったときにも使う。
---

# GitHub 機能選定（G2）

GitHub の機能は、承認されるまで一切導入しない。`templates/github/` は雛形であり、そのままでは有効にならない。

## 手順

1. 承認済みの技術選定 ADR と `.claude/project.env` を読む。
2. 次の表を埋めた提案を `docs/decisions/0002-github.md` に書く。各項目は「採用する / しない」を人間が個別に選べるようにする。

   | 機能 | 目的 | 雛形 | 費用・リスク | 推奨 |
   |------|------|------|--------------|------|
   | ラベル（`gate:*`） | ゲートの識別 | `templates/github/labels.json` | なし | 必須 |
   | PR テンプレート | ゲート PR の書式統一 | `templates/github/pull_request_template.md` | なし | 推奨 |
   | CI（テストと spec-lint） | push/PR ごとに `TEST_CMD` と、仕様と実装の照合（`scripts/spec-lint.py`）を実行。文書だけの変更ではテストを省く | `workflows/ci.yml` | Actions の実行時間 | 推奨 |
   | CI を対象OSでも実行 | Linux では起きない、対象OSだけの不具合を G3 の前に見つける | `workflows/ci.yml` の `matrix.os` | 非公開リポジトリでは、Windows ランナーは Linux の 2 倍、macOS ランナーは 10 倍の実行時間を消費する | 対象OSが Linux 以外なら推奨 |
   | 承認後の自動再開 | `/approve` のコメントで Claude が次の作業を自動で始める | `workflows/continue-after-gate.yml` | Actions の実行時間＋Claude の利用枠。Secrets に認証情報が必要 | 任意 |
   | ブランチ保護 | main への直接 push を防ぐ | （設定のみ） | なし。ただし必須チェックを設定すると CI が通るまでマージ不可。必須にするのは `ci-result` だけにする（`test` は文書だけの変更で省かれ、結果待ちのままになるため） | 推奨 |
   | Dependabot | 依存と Actions の更新 | （新規作成） | PR が増える | 任意 |
   | タグとリリース | 区切りごとに版のタグを打ち、必要なときだけ GitHub Release を作る（`/release`） | （設定なし） | なし。配布物は人間がテスト用PCでビルドして添付する | 推奨 |

   - 「承認後の自動再開」を提案する場合は、次を必ず書く
     - 公開リポジトリでは、第三者のコメントを処理させない対策が必要なこと（雛形はオーナーのコメントのみに反応する）
     - `CLAUDE_CODE_OAUTH_TOKEN` または `ANTHROPIC_API_KEY` を、**人間が** Secrets に登録する必要があること
     - Claude GitHub App（https://github.com/apps/claude）のインストールが必要なこと
   - ランナーでゲームのビルドに必要なツールチェーンのセットアップ手順を、選定された技術に合わせて雛形に書き足す
   - 確認用ビルドは配布しない。G3 では、人間がテスト用PCで自分でビルドする（署名のない実行ファイルを配布すると、
     SmartScreen やセキュリティソフトに実行を止められるため）。配布が必要になった場合は、ワークフローを新しく起案する
   - 「タグとリリース」を採用しなくても、`/release` でタグは打てる（タグは Git の機能のため）。採用しない場合は GitHub Release を作らない。
     配布物をビルドしてリリースに添付するワークフロー（タグの push で動くもの）は、ここでは提案しない。
     人間の手作業での添付が負担になったときに、自律フェーズで `gate:github` として起案する
   - 雛形の Actions のバージョンは、Web で最新版を確認して更新する

3. 人間に判断を求める。
   - **対話フェーズ（フェーズ 3）の場合**: 表を提示し、AskUserQuestion（multiSelect）で採用する機能を選んでもらう
   - **自律フェーズの場合**: ブランチ `gate/github` で PR を作り、`gate:github` ラベルを付けて終了する
4. 承認された機能だけを導入する。
   - `templates/github/` から `.github/` へコピーし、プロジェクトに合わせて書き換える
   - ラベルは `scripts/setup-labels.sh` で作成する
   - ブランチ保護は `gh api` で設定するか、人間に設定手順を示す（権限が足りない場合）
   - Secrets の登録と GitHub App のインストールは、人間が行う作業として手順を示す。Claude は値を扱わない
5. ADR に決定を記録し、PR をマージする。フェーズを `4-計画` にする（対話フェーズの場合）。
6. 導入後に CI が一度通ることを確認する。
