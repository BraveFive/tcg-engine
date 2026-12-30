"""scripts/test-plan-tsv.py のテスト。実行: python3 -m unittest discover -s scripts/tests"""
import json
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "test-plan-tsv.py"

PLAN = textwrap.dedent("""\
    # M1 試験項目書：動作確認

    ## 人間が確認する項目

    ### 01　起動（spec 2.1）
    - 前提: テスト用の clone のフォルダにいる
    - 操作:
      1. 次のコマンドで起動する
         ```
         cargo run --release
         ```
      2. Enter を押す
         - 1 回だけ押す
      3. 次のコマンドで記録を見る
         ```
         cat log.txt
         ```
    - 期待結果: ステージ 1 が表示される
    - 結果:
    - コメント:

    ### 02　右端で止まる（spec 4.1 / AC-4.1-01）
    - 前提: ステージ 1 にいる
    - 操作: → を 5 秒押し続ける
    - 期待結果: キャラクターが画面右端で止まる

    ## 感触の確認（自由記述）
    - 移動は気持ちいいか（spec 4.1）

    ## 再試験の記録
    ### 第 1 回
    - 02　修正内容: 右端の判定を直した
    """)
MANY = PLAN.replace("- 期待結果: キャラクターが画面右端で止まる", "- 期待結果:\n  - 右端で止まる\n  - 音が鳴る")


class TestPlanTsv(unittest.TestCase):
    def run_script(self, plan, *args):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "M1.md"
            path.write_text(plan, encoding="utf-8")
            r = subprocess.run([sys.executable, str(SCRIPT), str(path), *args], capture_output=True, encoding="utf-8")
            tsv = {p.name: p.read_text(encoding="utf-8") for p in Path(d).glob("*.tsv")}
            return r, tsv

    def sheet(self, plan=PLAN, *args):
        r, _ = self.run_script(plan, "--sheet-json", "0", *args)
        self.assertEqual(r.returncode, 0, r.stderr)
        return json.loads(r.stdout)

    def test_one_row_per_step(self):
        rows = self.sheet()["values"][7:11]
        self.assertEqual([r[0] for r in rows], ['="01"', "", "", '="02"'])
        self.assertEqual(rows[0][4], '="1. 次のコマンドで起動する（→ コマンド列）"')
        self.assertEqual(rows[1][4], '="2. Enter を押す"&CHAR(10)&"・1 回だけ押す"')
        self.assertEqual([r[5] for r in rows], ['="cargo run --release"', "", '="cat log.txt"', ""])
        self.assertEqual([r[6] for r in rows], ["", "", '="ステージ 1 が表示される"', '="キャラクターが画面右端で止まる"'])

    def test_many_results_is_error(self):
        r, tsv = self.run_script(MANY)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("期待結果は 1 項目につき 1 つ", r.stderr)
        self.assertIn("02", r.stderr)
        self.assertEqual(tsv, {})

    def test_retest_accepts_old_format(self):
        r, tsv = self.run_script(MANY, "--retest", "1")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn('="・右端で止まる"&CHAR(10)&"・音が鳴る"', tsv["M1-retest1.tsv"])
        self.assertIn("（修正: 右端の判定を直した）", tsv["M1-retest1.tsv"])

    def test_empty_result_is_error(self):
        r, _ = self.run_script(PLAN.replace("ステージ 1 が表示される", ""))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("期待結果が空の項目があります: 01", r.stderr)

    def test_two_commands_in_a_step_is_error(self):
        r, _ = self.run_script(PLAN.replace("     cat log.txt\n", "     cat log.txt\n     ls\n"))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("コマンドは 1 手順につき 1 行", r.stderr)

    def test_paste_marks_id_by_own_result(self):
        _, tsv = self.run_script(PLAN)
        rows = [l.split("\t") for l in tsv["M1.tsv"].split("\n")]
        self.assertTrue(rows[7][0].startswith('=IF(TRIM(H10)="","⬜",'))  # 最後の手順の行の結果を見る
        self.assertTrue(rows[10][0].startswith('=IF(TRIM(H11)="","⬜",'))
        self.assertTrue(rows[10][0].endswith('&" 02"'))
        self.assertIn("H8:H11", rows[0][10])

    def test_sheet_inputs_and_colors(self):
        reqs = self.sheet()["requests"]
        dropdowns = [r["setDataValidation"]["range"]["startRowIndex"] for r in reqs if "setDataValidation" in r]
        self.assertEqual(dropdowns, [9, 10])  # 期待結果のある行だけ
        rules = [r["addConditionalFormatRule"]["rule"] for r in reqs if "addConditionalFormatRule" in r]
        self.assertEqual(len(rules), 9)  # ○・×・- のそれぞれに、番号・結果・理由
        for rule in rules:
            for rng in rule["ranges"]:
                self.assertEqual((rng["startRowIndex"], rng["endRowIndex"]), (7, 11))


if __name__ == "__main__":
    unittest.main()
