"""scripts/spec-lint.py のテスト。実行: python3 -m unittest discover -s scripts/tests"""
import contextlib
import importlib.util
import io
import json
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("spec_lint", HERE.parent / "spec-lint.py")
sl = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(sl)

SPEC = textwrap.dedent("""\
    # 仕様書：テスト

    版: 1.0（承認: 2027-01-05）

    ## 1. 概要
    ### 1.1 コンセプト
    箱を跳び越えるゲーム。
    ### 1.2 ジャンル・参考作品
    アクション。
    ### 1.3 対象プラットフォーム
    Windows。
    ### 1.4 想定プレイ時間・規模
    5 分。

    ## 2. コアループ
    ### 2.1 プレイヤーが繰り返す行動
    箱を跳ぶ。
    ### 2.2 勝敗・クリア条件
    - AC-2.2-01　ゴールでクリア
      - 前提: ゴールの手前にいる
      - 操作: ゴールに触れる
      - 結果: クリア画面に移る

    ## 3. 操作
    ### 3.1 入力デバイスと割り当て
    | 場面 | 操作 | キーボード | ゲームパッド | 結果 |
    |------|------|------------|--------------|------|
    | プレイ中 | ジャンプ | Space / W | A | ジャンプする（spec 4.1） |
    | プレイ中 | ポーズ | Esc | Start | ポーズする |

    ## 4. ゲームシステム
    ### 4.1 ジャンプ
    | ID | 名前 | 初期値 | 単位 | 備考 |
    |----|------|--------|------|------|
    | P-001 | ジャンプの高さ | 3.0 | タイル | |

    - AC-4.1-01　ジャンプの高さ
      - 前提: 地上に立っている
      - 操作: Space を押す
      - 結果: 最高点が地面から P-001 タイル上になる

    ジャンプの手触りは【人間判断】気持ちよく跳べること。

    ## 5. 画面・UI
    ### 5.1 画面一覧と遷移
    | 遷移元 | 操作・条件 | 遷移先 |
    |--------|------------|--------|
    | （起動） | - | タイトル |
    | タイトル | Enter | プレイ |
    | タイトル | Esc | （終了） |
    | プレイ | ゴールに触れる | クリア |
    | クリア | Enter | タイトル |
    ### 5.2 各画面の要素
    タイトルにはロゴを出す。

    ## 6. コンテンツ
    ステージ 1 つ。

    ## 7. 非機能要件
    ### 7.1 解像度・フレームレート
    1280x720、60fps。
    ### 7.2 対応言語
    日本語。
    ### 7.3 セーブ
    なし。
    ### 7.4 その他（アクセシビリティ、配布形態など）
    なし。

    ## 8. 技術面の希望
    なし。

    ## 9. 範囲外
    オンライン対戦。

    ## 10. 未決事項
    ### 10.1 実装中に決めてよいもの
    なし。
    ### 10.2 ゲートで確認すべきもの
    なし。
    """)

MILESTONES = textwrap.dedent("""\
    # マイルストーン

    - フェーズ: 5-実装ループ
    - 現在のマイルストーン: M1

    ## 一覧
    | ID | 名前 | 対象仕様 | 状態 | PR | 試験項目書 |
    |----|------|----------|------|----|------------|
    | M1 | 跳ぶ | spec 2, spec 3, spec 4 | {m1} | | |
    | M2 | 画面 | spec 5, spec 6, spec 7 | 未着手 | | |
    """)

PLAN = textwrap.dedent("""\
    # M1 試験項目書

    ## 仕様の解釈
    | ID | 仕様 | 決めたこと |
    |----|------|------------|
    | I-01 | spec 4.1 | 空中で向きを変えられる |

    ## 人間が確認する項目
    ### 01　繰り返す行動（spec 2.1）
    ### 02　操作の割り当て（spec 3.1）
    ### 03　空中の向き（spec 4.1 / I-01）

    ## 感触の確認（自由記述）
    - ジャンプは気持ちよいか（spec 4.1）
    """)

JUNIT = """<?xml version="1.0"?>
<testsuite>
  <testcase classname="tests.core" name="test_AC_2_2_01_goal"/>
  <testcase classname="tests.core" name="test_AC_4_1_01_jump_height"{fail}</testsuite>
"""


def run_git(root, *args):
    subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True)


class Repo:
    def __init__(self, tmp, spec=SPEC, m1="完了", env='TEST_REPORT="build/report.xml"\nPARAMS_FILE="params.json"\n'):
        self.root = Path(tmp)
        self.write("docs/spec.md", spec)
        self.write("docs/milestones.md", MILESTONES.format(m1=m1))
        self.write(".claude/project.env", env)
        self.write("docs/test-plans/M1.md", PLAN)
        self.write("build/report.xml", JUNIT.format(fail="/>\n"))
        self.write("params.json", json.dumps({"P-001": 3.0}))
        self.write("src/jump.py", "# spec 4.1 / P-001\n")
        self.write(".gitignore", "build/\n")
        run_git(self.root, "init", "-q", "-b", "main")
        run_git(self.root, "-c", "user.name=t", "-c", "user.email=t@t", "add", "-A")
        run_git(self.root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init")

    def write(self, rel, text):
        p = self.root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")

    def read(self, rel):
        return (self.root / rel).read_text(encoding="utf-8")

    def lint(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            rc = sl.run(["--root", str(self.root), *args])
        return rc, out.getvalue()


class SpecMode(unittest.TestCase):
    def check(self, spec, *expected, rc=1):
        with tempfile.TemporaryDirectory() as tmp:
            got_rc, out = Repo(tmp, spec=spec).lint("--spec")
        for e in expected:
            self.assertIn(e, out)
        self.assertEqual(got_rc, rc, out)

    def test_ok(self):
        self.check(SPEC, "エラーなし", rc=0)

    def test_template_has_errors(self):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            rc = sl.run(["--root", str(HERE.parent.parent), "--spec"])
        self.assertEqual(rc, 1)
        self.assertNotIn("節番号のない見出し", out.getvalue())
        self.assertNotIn("版の行", out.getvalue())

    def test_vague_word(self):
        self.check(SPEC.replace("箱を跳ぶ。", "適度に箱を跳ぶ。"), "あいまいな語（適度）")

    def test_vague_word_in_chapter1_is_allowed(self):
        self.check(SPEC.replace("箱を跳び越えるゲーム。", "爽快に箱を跳び越えるゲーム。"), rc=0)

    def test_empty_section(self):
        self.check(SPEC.replace("日本語。\n", ""), "節 7.2 対応言語 が空")

    def test_missing_required(self):
        self.check(SPEC.replace("### 7.3 セーブ\nなし。\n", ""), "必須の節 7.3 がない")

    def test_version(self):
        self.check(SPEC.replace("版: 1.0（承認: 2027-01-05）", "版: 1.0"), "版の行の書式が違う")
        self.check(SPEC.replace("版: 1.0（承認: 2027-01-05）", "版: 1.0（未承認）"), "未承認の版は 0.x")

    def test_heading_depth(self):
        self.check(SPEC.replace("### 4.1 ジャンプ", "## 4.1 ジャンプ"), "見出しの深さと節番号が合わない")

    def test_ac_in_wrong_section(self):
        self.check(SPEC.replace("AC-4.1-01", "AC-4.2-01"), "ID の節番号を 4.1 にする")

    def test_ac_missing_field(self):
        self.check(SPEC.replace("  - 操作: Space を押す\n", ""), "AC-4.1-01 に「操作」がない")

    def test_ac_malformed(self):
        self.check(SPEC.replace("- AC-2.2-01", "- AC-2.2-1"), "受け入れ条件の書式が違う")

    def test_ac_result_number_warns(self):
        self.check(SPEC.replace("P-001 タイル上", "3 タイル上"), "結果に数値がある", rc=0)

    def test_param_value_range(self):
        self.check(SPEC.replace("| 3.0 |", "| 3〜5 |"), "初期値は 1 つの値にする")

    def test_param_duplicate(self):
        dup = "| P-001 | ジャンプの高さ | 3.0 | タイル | |\n"
        self.check(SPEC.replace(dup, dup + dup), "P-001 が重複している")

    def test_unknown_refs(self):
        self.check(SPEC.replace("（spec 4.1）", "（spec 4.9 / AC-4.1-09 / P-009）"),
                   "spec 4.9 という節はない", "AC-4.1-09 という受け入れ条件はない", "P-009 というパラメータはない")

    def test_control_duplicate_and_blank(self):
        self.check(SPEC.replace("| Esc | Start |", "| w | |"), "w が重複している", "操作表に空欄がある")

    def test_transition_unreachable_and_dead_end(self):
        spec = SPEC.replace("| クリア | Enter | タイトル |", "| ヘルプ | Esc | タイトル |")
        self.check(spec, "画面「ヘルプ」に （起動） からたどり着けない", "画面「クリア」から出る遷移がない")

    def test_transition_no_start(self):
        self.check(SPEC.replace("| （起動） | - | タイトル |\n", ""), "遷移元が （起動） の行がない")

    def test_deleted_section_keeps_number(self):
        spec = SPEC.replace("### 7.3 セーブ\nなし。", "### 7.3 セーブ（CR-001 で削除）")
        self.check(spec, rc=0)


class DiffMode(unittest.TestCase):
    CR = textwrap.dedent("""\
        # CR-001: ジャンプを高くする

        - 状態: {status}
        - 起票元: M1 試験項目 03
        - 日付: 2027-01-10

        ## 変更内容
        ### 変更 1（spec 4.1）
        #### 変更前
        > | P-001 | ジャンプの高さ | 3.0 | タイル | |

        #### 変更後
        > | P-001 | ジャンプの高さ | 4.0 | タイル | |

        ### 変更理由
        もっと高く跳びたい。
        """)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = Repo(self.tmp.name)
        run_git(self.repo.root, "checkout", "-qb", "cr-001-jump")

    def tearDown(self):
        self.tmp.cleanup()

    def change_spec(self):
        self.repo.write("docs/spec.md", SPEC.replace("| 3.0 |", "| 4.0 |"))

    def test_no_change_ok(self):
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 0, out)

    def test_change_without_cr(self):
        self.change_spec()
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 1)
        self.assertIn("CR（docs/changes/CR-nnn-*.md）がない", out)

    def test_change_with_cr(self):
        self.change_spec()
        self.repo.write("docs/changes/CR-001-jump.md", self.CR.format(status="提案中"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 0, out)

    def test_quote_mismatch(self):
        self.change_spec()
        self.repo.write("docs/changes/CR-001-jump.md", self.CR.format(status="提案中").replace("> | P-001 | ジャンプの高さ | 4.0", "> | P-001 | ジャンプの高さ | 5.0"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertIn("変更後の引用が", out)

    def test_uncovered_section(self):
        self.change_spec()
        self.repo.write("docs/spec.md", self.repo.read("docs/spec.md").replace("日本語。", "日本語と英語。"))
        self.repo.write("docs/changes/CR-001-jump.md", self.CR.format(status="提案中"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertIn("節 7.2 が変わっているが、どの CR の変更にも含まれていない", out)

    def test_approved_requires_version_bump(self):
        self.change_spec()
        self.repo.write("docs/changes/CR-001-jump.md", self.CR.format(status="承認"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertIn("版を上げ", out)
        self.repo.write("docs/spec.md", self.repo.read("docs/spec.md").replace("版: 1.0（承認: 2027-01-05）", "版: 1.1（承認: 2027-01-12）"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 0, out)

    def test_removed_section_and_ids(self):
        spec = SPEC.replace("### 7.3 セーブ\nなし。\n", "").replace("- AC-2.2-01　ゴールでクリア", "- AC-2.2-02　ゴールでクリア")
        self.repo.write("docs/spec.md", spec)
        rc, out = self.repo.lint("--diff", "main")
        self.assertIn("節 7.3 が消えている", out)
        self.assertIn("受け入れ条件 AC-2.2-01 が消えている", out)

    def test_new_and_deleted_section(self):
        spec = SPEC.replace("### 7.3 セーブ\nなし。", "### 7.3 セーブ（CR-001 で削除）").replace(
            "## 5. 画面・UI", "### 4.2 二段ジャンプ\n空中でもう一度跳べる。\n\n## 5. 画面・UI")
        self.repo.write("docs/spec.md", spec)
        self.repo.write("docs/changes/CR-001-x.md", textwrap.dedent("""\
            - 状態: 提案中
            ## 変更内容
            ### 変更 1（spec 4.2）
            #### 変更前
            > （新設）
            #### 変更後
            > 空中でもう一度跳べる。
            ### 変更 2（spec 7.3）
            #### 変更前
            > なし。
            #### 変更後
            > （削除）
            """))
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 0, out)

    def test_dialogue_phase_needs_no_cr(self):
        self.repo.write("docs/milestones.md", MILESTONES.format(m1="未着手").replace("5-実装ループ", "1-UIデザイン"))
        self.repo.write("docs/spec.md", SPEC.replace("ロゴを出す。", "ロゴと開始ボタンを出す。"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 0, out)
        self.assertIn("版を上げる", out)
        self.repo.write("docs/spec.md", self.repo.read("docs/spec.md").replace("版: 1.0（承認: 2027-01-05）", "版: 1.1（承認: 2027-01-06）"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertNotIn("版を上げる", out)

    def test_cr_without_spec_change(self):
        self.repo.write("docs/changes/CR-002-ui.md", "- 状態: 提案中\n## 変更内容\n仕様書の変更なし。docs/ui/ のみ\n")
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 0, out)

    def test_unapproved_base_is_skipped(self):
        run_git(self.repo.root, "checkout", "-q", "main")
        self.repo.write("docs/spec.md", SPEC.replace("版: 1.0（承認: 2027-01-05）", "版: 0.1（未承認）"))
        run_git(self.repo.root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qam", "draft")
        run_git(self.repo.root, "checkout", "-qb", "spec")
        self.repo.write("docs/spec.md", SPEC.replace("版: 1.0（承認: 2027-01-05）", "版: 0.1（未承認）").replace("日本語。", "英語。"))
        rc, out = self.repo.lint("--diff", "main")
        self.assertEqual(rc, 0, out)


class TraceMode(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()

    def tearDown(self):
        self.tmp.cleanup()

    def test_ok(self):
        rc, out = Repo(self.tmp.name).lint("--trace")
        self.assertEqual(rc, 0, out)

    def test_unallocated_section(self):
        r = Repo(self.tmp.name)
        r.write("docs/milestones.md", MILESTONES.format(m1="完了").replace("spec 5, spec 6, spec 7", "spec 5, spec 6"))
        rc, out = r.lint("--trace")
        self.assertIn("spec 7.1 がどのマイルストーンにも割り当てられていない", out)

    def test_failed_ac_test(self):
        r = Repo(self.tmp.name)
        r.write("build/report.xml", JUNIT.format(fail="><failure/></testcase>\n"))
        rc, out = r.lint("--trace")
        self.assertIn("AC-4.1-01 のテストが失敗している", out)
        self.assertIn("AC-4.1-01 が確認されていない", out)

    def test_lowercase_ac_test_name(self):
        r = Repo(self.tmp.name)
        r.write("build/report.xml", JUNIT.format(fail="/>\n").replace("test_AC_", "ac_"))
        rc, out = r.lint("--trace")
        self.assertEqual(rc, 0, out)

    def test_ac_verified_by_human_item(self):
        r = Repo(self.tmp.name)
        r.write("build/report.xml", JUNIT.format(fail="/>\n").replace("test_AC_4_1_01_jump_height", "test_other"))
        rc, out = r.lint("--trace")
        self.assertIn("AC-4.1-01 が確認されていない", out)
        r.write("docs/test-plans/M1.md", PLAN.replace("### 03　空中の向き（spec 4.1 / I-01）", "### 03　空中の向き（spec 4.1 / I-01 / AC-4.1-01）"))
        rc, out = r.lint("--trace")
        self.assertEqual(rc, 0, out)

    def test_open_milestone_not_due(self):
        r = Repo(self.tmp.name, m1="実装中")
        r.write("build/report.xml", "<testsuite/>")
        rc, out = r.lint("--trace")
        self.assertEqual(rc, 0, out)

    def test_explicit_ac_assignment(self):
        r = Repo(self.tmp.name)
        r.write("docs/milestones.md", MILESTONES.format(m1="完了").replace("| M2 | 画面 | spec 5,", "| M2 | 画面 | AC-4.1-01, spec 4.1, spec 5,"))
        r.write("build/report.xml", JUNIT.format(fail="/>\n").replace("test_AC_4_1_01_jump_height", "test_other"))
        rc, out = r.lint("--trace")
        self.assertEqual(rc, 0, out)  # AC-4.1-01 は未着手の M2 に割り当てたので、まだ確認しなくてよい

    def test_missing_report(self):
        r = Repo(self.tmp.name)
        (r.root / "build/report.xml").unlink()
        rc, out = r.lint("--trace")
        self.assertIn("TEST_REPORT（build/report.xml）のファイルがない", out)

    def test_param_mismatch_and_unknown(self):
        r = Repo(self.tmp.name)
        r.write("params.json", json.dumps({"P-001": 3.5, "P-002": 1}))
        rc, out = r.lint("--trace")
        self.assertIn("P-001（ジャンプの高さ）の値 3.5 が、仕様書の初期値 3.0 と違う", out)
        self.assertIn("P-002 は仕様書にないパラメータ", out)

    def test_param_missing(self):
        r = Repo(self.tmp.name)
        r.write("params.json", "{}")
        rc, out = r.lint("--trace")
        self.assertIn("P-001（ジャンプの高さ）がない", out)

    def test_unknown_ref_in_code(self):
        r = Repo(self.tmp.name)
        r.write("src/jump.py", "# spec 4.9\ndef test_AC_4_1_02(): pass\n")
        rc, out = r.lint("--trace")
        self.assertIn("src/jump.py:1: spec 4.9 という節はない", out)
        self.assertIn("src/jump.py:2: AC-4.1-02 という受け入れ条件はない", out)

    def test_waiting_plan_requirements(self):
        r = Repo(self.tmp.name, m1="確認待ち")
        r.write("docs/test-plans/M1.md", PLAN.replace("### 01　繰り返す行動（spec 2.1）\n", "").replace(
            "（spec 4.1 / I-01）", "（spec 4.1）").replace("- ジャンプは気持ちよいか（spec 4.1）", ""))
        rc, out = r.lint("--trace")
        self.assertIn("spec 2.1（受け入れ条件のない節）を確認する項目がない", out)
        self.assertIn("仕様の解釈 I-01 を確認する項目がない", out)
        self.assertEqual(rc, 1)

    def test_focus_milestone(self):
        r = Repo(self.tmp.name, m1="実装中")
        (r.root / "docs/test-plans/M1.md").unlink()
        rc, out = r.lint("--trace", "--milestone", "M1")
        self.assertIn("M1 は確認待ちだが、試験項目書がない", out)

    def test_human_list(self):
        r = Repo(self.tmp.name, m1="実装中")
        r.write("build/report.xml", JUNIT.format(fail="/>\n").replace("test_AC_4_1_01_jump_height", "test_other"))
        rc, out = r.lint("--human-list", "M1")
        self.assertEqual(rc, 0, out)
        self.assertIn("- spec 2.1 プレイヤーが繰り返す行動", out)
        self.assertIn("- spec 3.1 入力デバイスと割り当て", out)
        self.assertIn("【人間判断】気持ちよく跳べること", out)
        self.assertIn("- AC-4.1-01 ジャンプの高さ（テストの結果報告にない）", out)
        self.assertNotIn("AC-2.2-01", out)
        self.assertIn("- I-01", out)


class Phase(unittest.TestCase):
    def test_rank_by_name(self):
        self.assertEqual(sl.phase_rank("5-実装ループ"), sl.PHASE_LOOP)
        self.assertEqual(sl.phase_rank("4-実装ループ"), sl.PHASE_LOOP)  # 番号の古いテンプレート
        self.assertEqual(sl.phase_rank("4-計画"), sl.PHASE_PLAN)
        self.assertIsNone(sl.phase_rank("不明"))


class HookMode(unittest.TestCase):
    def test_phase0_skips(self):
        with tempfile.TemporaryDirectory() as tmp:
            r = Repo(tmp, spec="# 空\n")
            r.write("docs/milestones.md", "- フェーズ: 0-仕様策定\n")
            rc, out = r.lint("--hook")
            self.assertEqual(rc, 0, out)

    def test_runs_all(self):
        with tempfile.TemporaryDirectory() as tmp:
            r = Repo(tmp)
            run_git(r.root, "checkout", "-qb", "m2-screens")
            r.write("docs/spec.md", SPEC.replace("日本語。", "英語。"))
            r.write("src/x.py", "# spec 9.9\n")
            rc, out = r.lint("--hook")
            self.assertIn("CR（docs/changes/CR-nnn-*.md）がない", out)
            self.assertIn("spec 9.9 という節はない", out)



class TestsSkipped(unittest.TestCase):
    """文書だけの変更で CI がテストを省いたとき。結果報告はない。"""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Repo(tmp.name, m1="確認待ち")
        (self.repo.root / "build/report.xml").unlink()

    def test_ac_written_in_tests_is_ok(self):
        self.repo.write("tests/a.py", "def test_AC_2_2_01(): pass\ndef test_AC_4_1_01(): pass\n")
        self.assertEqual(self.repo.lint("--trace")[0], 1)
        rc, out = self.repo.lint("--hook", "--tests-skipped")
        self.assertEqual(rc, 0, out)
        self.assertIn("テストを省いたため", out)

    def test_ac_without_test_is_error(self):
        self.repo.write("tests/a.py", "def test_AC_2_2_01(): pass\n")
        rc, out = self.repo.lint("--trace", "--tests-skipped")
        self.assertEqual(rc, 1, out)
        self.assertIn("AC-4.1-01 が確認されていない（実装・テストに ID がない", out)
        self.assertNotIn("AC-2.2-01 が", out)


if __name__ == "__main__":
    unittest.main()
