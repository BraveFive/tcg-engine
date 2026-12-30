"""scripts/spec-view.py のテスト。実行: python3 -m unittest discover -s scripts/tests"""
import contextlib
import importlib.util
import io
import re
import tempfile
import unittest
from html.parser import HTMLParser
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


sv = load("spec_view", HERE.parent / "spec-view.py")
SPEC = load("lint_fixture", HERE / "test_spec_lint.py").SPEC
VOID = {"meta", "br", "hr", "img", "path", "rect"}


class Page(HTMLParser):
    def __init__(self, page):
        super().__init__()
        self.ids, self.hrefs, self.stack, self.text, self.bad = [], [], [], "", []
        self.feed(page)

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if "id" in a:
            self.ids.append(a["id"])
        if a.get("href", "").startswith("#"):
            self.hrefs.append(a["href"][1:])
        if tag not in VOID:
            self.stack.append(tag)

    def handle_endtag(self, tag):
        if tag in VOID:
            return
        if not self.stack or self.stack.pop() != tag:
            self.bad.append(tag)

    def handle_data(self, data):
        if not {"style", "script"} & set(self.stack):
            self.text += data


def body(md):
    """4.1 の本文を差し替えて変換する。"""
    head, rest = SPEC.split("### 4.1 ジャンプ\n")
    tail = rest[rest.index("## 5. "):]
    table = "| ID | 名前 | 初期値 | 単位 | 備考 |\n|--|--|--|--|--|\n| P-001 | 高さ | 3.0 | タイル | |\n| P-002 | 残機 | 5 | - | |\n\n"
    page = sv.render(f"{head}### 4.1 ジャンプ\n{table}{md}\n\n{tail}")[0]
    return page[page.index('id="s4.1"'):page.index('id="s5"')]


class SpecViewTest(unittest.TestCase):
    def setUp(self):
        self.html, self.spec, self.lint = sv.render(SPEC)
        self.page = Page(self.html)

    def test_valid_html_and_links(self):
        self.assertEqual(self.lint.errors, [])
        self.assertEqual((self.page.bad, self.page.stack), ([], []))
        self.assertEqual(len(self.page.ids), len(set(self.page.ids)), "id の重複")
        self.assertEqual(set(self.page.hrefs) - set(self.page.ids), set(), "リンク切れ")

    def test_no_text_is_lost(self):
        text = re.sub(r"\s+", "", self.page.text)
        for line in SPEC.splitlines():
            if re.match(r"^[|:\s-]+$", line):
                continue
            line = re.sub(r"^\s*(#+|[-*])\s*", "", line)
            for part in re.split(r"\||P-\d{3}|^(?:前提|操作|結果):|^(?:[\d.]+)\s", line):
                part = re.sub(r"\s+", "", part or "")
                self.assertIn(part, text)

    def test_param_is_shown_with_value(self):
        self.assertIn(">3.0<small>P-001</small></a> タイル上", self.html)  # 単位を重ねない
        self.assertIn(">3.0 タイル<small>P-001</small></a> 以上", body("高さは P-001 以上"))
        self.assertIn(">5<small>P-002</small></a>", body("残機は P-002"))
        self.assertIn('class="broken"', body("P-999 を使う"))
        self.assertIn("<code>P-001</code>", body("`P-001` と書く"))

    def test_review_lists_same_items_as_human_list(self):
        review = self.html[self.html.index('id="review"'):self.html.index("</section>")]
        self.assertIn("気持ちよく跳べること", review)
        self.assertIn('href="#s2.1"', review)
        self.assertNotIn('href="#s2.2"', review)  # AC がある
        self.assertNotIn("未決事項", review)  # 「なし」だけ

    def test_open_items_gate_first(self):
        text = SPEC.replace("### 10.1 実装中に決めてよいもの\nなし。", "### 10.1 実装中に決めてよいもの\n- 敵の色（Claude の仮置き: 赤）")
        text = text.replace("### 10.2 ゲートで確認すべきもの\nなし。", "### 10.2 ゲートで確認すべきもの\n- 難易度【人間判断】")
        html = sv.render(text)[0]
        review = html[html.index('id="review"'):html.index("</section>")]
        self.assertLess(review.index('href="#s10.2"'), review.index('href="#s10.1"'))
        self.assertIn("Claude の仮置き", review)
        page = Page(html)
        self.assertEqual(len(page.ids), len(set(page.ids)))
        self.assertEqual(set(page.hrefs) - set(page.ids), set())

    def test_markdown_blocks(self):
        self.assertIn("<ul><li>親<ul><li>子</li></ul></li><li>次</li></ul>", body("- 親\n  - 子\n- 次"))
        self.assertIn('<ol start="3"><li>三</li></ol>', body("3. 三"))
        self.assertIn("<strong>太い</strong>", body("**太い**字"))
        self.assertIn("<p>一行目二行目</p>", body("一行目\n二行目"))
        fenced = body("```\n## 見出しではない\n| a |\n```")
        self.assertIn("<pre><code>## 見出しではない\n| a |</code></pre>", fenced)

    def test_escapes_html_and_unsafe_links(self):
        out = body("<script>alert(1)</script> [x](javascript:alert(1)) [ok](https://example.com/?a=1&b=2)")
        self.assertNotIn("<script>", out)
        self.assertNotIn('href="javascript', out)
        self.assertIn('href="https://example.com/?a=1&amp;b=2"', out)

    def test_ac_after_list_is_folded(self):
        out = body("- 普通の項目\n- AC-4.1-01　題名\n  - 前提: 甲\n    乙\n  - 操作: 丙\n  - 結果: 丁【人間判断】")
        self.assertIn('<details class="ac" id="AC-4.1-01">', out)
        self.assertIn("<dd>甲<br>乙</dd>", out)

    def test_diagram(self):
        svg = self.html[self.html.index("<svg"):self.html.index("</svg>")]
        for label in ("Enter → プレイ", "ゴールに触れる → クリア", "（起動）", "（終了）"):
            self.assertIn(label, svg)
        self.assertEqual(svg.count('class="fwd"'), 4)
        self.assertEqual(svg.count('class="back"'), 1)
        # 自分への遷移・たどり着けない画面があっても作れる
        self.assertIn("孤立", sv.diagram([("（起動）", "-", "A"), ("A", "R", "A"), ("孤立", "x", "A")]))
        self.assertEqual(sv.diagram([]), "")

    def test_broken_spec_still_renders(self):
        page, _, lint = sv.render(SPEC.replace("| タイトル | Esc | （終了） |", "| タイトル | |"))
        self.assertTrue(lint.errors)
        self.assertIn('class="errors"', page)
        sv.render("")

    def test_cli(self):
        with tempfile.TemporaryDirectory() as d, contextlib.redirect_stdout(io.StringIO()), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(sv.run(["--root", d]), 2)
            (Path(d) / "docs").mkdir()
            src = Path(d) / "docs/spec.md"
            src.write_text(SPEC, encoding="utf-8")
            self.assertEqual(sv.run(["--root", d, "--out", str(src)]), 2)
            self.assertEqual(sv.run(["--root", d]), 0)
            self.assertEqual(src.read_text(encoding="utf-8"), SPEC)
            self.assertTrue((Path(d) / "docs/spec.html").exists())


if __name__ == "__main__":
    unittest.main()
