"""scripts/ui-design.py のテスト。実行: python3 -m unittest discover -s scripts/tests

Chrome を使うテストは、Chrome がない環境では飛ばす。
"""
import contextlib
import importlib.util
import io
import json
import struct
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("ui_design", HERE.parent / "ui-design.py")
ud = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ud)

try:
    ud.find_browser()
    HAS_BROWSER = True
except ud.Fatal:
    HAS_BROWSER = False

# Design のアートボード（.dc.html）と同じ骨組み
PAGE = """<!doctype html>
<html lang="ja"><head><meta charset="utf-8"><title>t</title><script src="./support.js"></script></head>
<body><x-dc><helmet><style>body{margin:0} *{box-sizing:border-box}
@font-face{font-family:"TestFont";src:local("DejaVu Sans"),local("Liberation Sans"),local("Arial"),local("Noto Sans")}</style></helmet>
%s
</x-dc><script type="text/x-dc" data-dc-script data-props='{"$preview":{"width":320,"height":180}}'>
class Component extends DCLogic {}
</script></body></html>"""
FONT = "font-family:TestFont,sans-serif;font-weight:400;line-height:20px"
BUTTON = f"background:#FFB020;color:#101010;border:0;padding:0;font-size:16px;text-align:center;{FONT}"
STYLE = PAGE % f"""<div>
<div data-token-color="bg" style="background:#202840">bg</div>
<div data-token-color="accent" style="background:#FFB020">accent</div>
<div data-token-color="ink" style="background:#101010">ink</div>
<div data-token-text="label" style="font-size:16px;{FONT}">ラベル</div>
<button data-ui-style="button" style="{BUTTON}">A</button></div>"""
TITLE = PAGE % f"""<div data-ui-screen="title" data-ui-spec="5.2" style="position:relative;width:320px;height:180px;background:#202840">
<button data-ui="start" data-ui-type="button" data-ui-anchor="bottom-right" data-ui-style="button"
 style="position:absolute;right:10px;bottom:20px;width:100px;height:40px;{BUTTON}"><span>スタート</span></button></div>"""


class Base(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.src = self.root / "ui/snapshot"
        self.src.mkdir(parents=True)
        self.design = self.root / "ui/design.json"

    def run_cli(self, *argv):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = ud.main([str(a) for a in argv])
        return code, out.getvalue()

    def write(self, **pages):
        for name, text in pages.items():
            (self.src / f"{name}.dc.html").write_text(text, encoding="utf-8")


@unittest.skipUnless(HAS_BROWSER, "Chrome がない")
class ExtractTest(Base):
    def extract(self, title=TITLE, style=STYLE):
        self.write(Main=title, Style=style)
        return self.run_cli("extract", self.src, "--out", self.design)

    def test_measures_screen(self):
        code, out = self.extract()
        self.assertEqual(code, 0, out)
        self.assertNotIn("警告:", out)
        d = json.loads(self.design.read_text(encoding="utf-8"))
        self.assertEqual(d["colors"], {"bg": "#202840", "accent": "#FFB020", "ink": "#101010"})
        s = d["screens"]["title"]
        self.assertEqual((s["spec"], s["size"], s["background"]), ("5.2", {"w": 320, "h": 180}, "#202840"))
        e = s["elements"]["start"]
        self.assertEqual(e["rect"], {"x": 210, "y": 120, "w": 100, "h": 40})
        self.assertEqual(e["offset"], {"x": -10, "y": -20})
        self.assertEqual((e["text"], e["style_ref"]), ("スタート", "button/normal"))
        self.assertEqual(e["style"]["tokens"], {"background": "accent", "color": "ink", "font": "label"})
        png = (self.design.parent / "reference/title.png").read_bytes()
        self.assertEqual(struct.unpack(">II", png[16:24]), (320, 180))
        self.assertEqual(self.run_cli("verify", "--design", self.design)[0], 0)

    def test_errors_write_nothing(self):
        cases = {
            "data-ui-anchor がない": TITLE.replace(' data-ui-anchor="bottom-right"', ""),
            "data-ui のない文字": TITLE.replace("<button data-ui=", "<p>迷子</p><button data-ui="),
            "は実測できない": TITLE.replace("スタート", "{{label}}"),
            "が読み込めない": TITLE.replace("TestFont,", "NoSuchFontXyz,"),
            "スタイル見本に button/selected がない": TITLE.replace('data-ui-style="button"', 'data-ui-style="button" data-ui-state="selected"'),
            "表示されていない": TITLE.replace("width:100px", "display:none;width:100px"),
        }
        for message, title in cases.items():
            with self.subTest(message):
                code, out = self.extract(title)
                self.assertEqual(code, 1, out)
                self.assertIn(message, out)
                self.assertFalse(self.design.exists())

    def test_warns_on_off_palette_and_style_drift(self):
        i = TITLE.index("data-ui=")
        code, out = self.extract(TITLE[:i] + TITLE[i:].replace("#FFB020", "#FFB122"))
        self.assertEqual(code, 0, out)
        self.assertIn("#FFB122 に色の名前がない", out)
        self.assertIn("スタイル見本 button/normal と違う: background", out)

    def test_warns_on_elliptical_radius(self):
        code, out = self.extract(TITLE.replace("width:100px", "border-radius:50%;width:100px"))
        self.assertEqual(code, 0, out)
        self.assertIn("楕円になる", out)


class CheckTest(Base):
    def setUp(self):
        super().setUp()
        self.write(Main="<p>x</p>")
        element = {"type": "button", "rect": {"x": 210, "y": 120, "w": 100, "h": 40},
                   "style": {"background": "#FFB020", "color": "#101010", "font": {"size": 16}}}
        self.design.write_text(json.dumps({
            "source": {"dir": "snapshot", "sha256": ud.digest(self.src)},
            "screens": {"title": {"size": {"w": 320, "h": 180}, "elements": {"start": element}}}}), encoding="utf-8")

    def check(self, elements, size=(320, 180), **extra):
        actual = self.root / "actual.json"
        actual.write_text(json.dumps({"screens": {"title": {"size": size, "elements": elements, **extra}}}), encoding="utf-8")
        return self.run_cli("check", actual, "--design", self.design)

    def test_accepts_scaled_match(self):
        code, out = self.check({"start": {"rect": [421, 240, 200, 80], "background": "#FFB022", "font_size": 32}}, (640, 360))
        self.assertEqual(code, 0, out)

    def test_reports_differences(self):
        good = {"rect": [210, 120, 100, 40]}
        cases = [
            ({"start": {"rect": [200, 120, 100, 40]}}, {}, "x がデザインでは 210"),
            ({"start": {**good, "background": "#00FF00"}}, {}, "background がデザインでは"),
            ({"start": {**good, "font_size": 24}}, {}, "font_size がデザインでは 16"),
            ({"start": {"rect": [None, 0, 1, 1]}}, {}, "rect が"),
            ({}, {}, "実装にない要素"),
            ({"start": good, "extra": good}, {}, "design.json にない要素"),
            ({"start": good}, {"size": (320, 240)}, "縦横比が違う"),
        ]
        for elements, kw, message in cases:
            with self.subTest(message):
                code, out = self.check(elements, **kw)
                self.assertEqual(code, 1, out)
                self.assertIn(message, out)

    def test_pending_is_warning(self):
        pending = self.design.parent / "pending.json"
        moved = {"start": {"rect": [0, 0, 100, 40]}}
        for ids in (["start"], ["*"]):
            pending.write_text(json.dumps({"title": ids}))
            for elements in ({}, moved):
                code, out = self.check(elements)
                self.assertEqual(code, 0, out)
                self.assertIn("（pending）", out)
            self.assertIn("消す", self.check({"start": {"rect": [210, 120, 100, 40]}})[1])
        pending.write_text(json.dumps({"title": ["other"]}))
        self.assertEqual(self.check(moved)[0], 1)

    def test_empty_actual_is_error(self):
        (self.root / "a.json").write_text("{}")
        self.assertEqual(self.run_cli("check", self.root / "a.json", "--design", self.design)[0], 1)

    def test_stale_design(self):
        self.assertEqual(self.run_cli("verify", "--design", self.design)[0], 0)
        (self.src / "Main.dc.html").write_bytes(b"<p>y</p>")
        self.assertEqual(self.run_cli("verify", "--design", self.design)[0], 1)

    def test_digest_ignores_line_endings(self):
        (self.src / "Main.dc.html").write_bytes(b"a\nb\n")
        before = ud.digest(self.src)
        (self.src / "Main.dc.html").write_bytes(b"a\r\nb\r\n")
        self.assertEqual(before, ud.digest(self.src))


if __name__ == "__main__":
    unittest.main()
