#!/usr/bin/env python3
"""画面のデザイン（HTML）から、エンジンに依存しないデータと正解画像を作り、実装した画面と照合する。

使い方:
  # HTML を Chrome で表示して実測し、design.json と画面ごとの画像を作る
  python3 scripts/ui-design.py extract docs/ui/snapshot   # → docs/ui/design.json、docs/ui/reference/{画面}.png

  # design.json が今の HTML から作られたものかを確かめる（Chrome は不要）
  python3 scripts/ui-design.py verify

  # ゲームのテストが書き出した実際の位置・大きさ・色を、design.json と照合する（Chrome は不要）
  python3 scripts/ui-design.py check build/ui-actual.json

終了コード: 0 = エラーなし（警告はあってもよい）、1 = エラーあり、2 = 使い方の誤りや、Chrome がない

必要なもの: python3。extract だけは Chrome・Chromium・Edge のどれか（場所は環境変数 CHROME で指定できる）。

HTML に付ける属性:
  画面の枠（1 ファイルに 1 つ。左上を原点に置き、大きさは px で固定する）
    data-ui-screen="title"        画面の ID
    data-ui-spec="5.2.1"          仕様書の節番号
  要素
    data-ui="start-button"        要素の ID（画面の中で重複しない）
    data-ui-type="button"         種類。text / button / image / panel / bar / list / input / other
    data-ui-anchor="bottom-right" 画面の大きさが変わったときの基準点。親の要素（なければ画面）に対して決める。
                                  top-left top top-right left center right bottom-left bottom bottom-right のどれか、
                                  または伸縮する stretch-top stretch-bottom stretch-left stretch-right fill。
                                  画面の直下の要素では必須。入れ子の要素で省くと top-left
    data-ui-style="button"        スタイル見本の名前（見本と見た目が違うと警告する）
    data-ui-state="selected"      スタイル見本の状態。省くと normal
  スタイル見本（画面とは別のファイルに置く）
    data-token-color="accent"     この要素の background-color を、色 accent として記録する
    data-token-text="heading"     この要素の文字（フォント・大きさ・太さ）を、文字の段階 heading として記録する
    data-ui-style / data-ui-state を付けた要素を、部品の状態ごとの見た目として記録する

HTML の決まり:
  - 値はそのまま書く。{{…}}・sc-for・sc-if・dc-import・x-import や、スクリプトで組み立てる部分は、Design の外では描画されない
  - 画面の枠の中で vw・vh を使わない（撮影する窓の大きさで値が変わるため）

check が読む JSON（座標は画面の左上が原点。rect は [x, y, 幅, 高さ]。rect 以外は書いたものだけ照合する）:
  {"screens": {"title": {"size": [1280, 720], "elements": {
    "start-button": {"rect": [540, 400, 200, 60], "background": "#FFB020", "color": "#101010", "font_size": 24}}}}}
  - まだ実装していない画面は書かない（照合していない画面として警告する）
  - まだ実装していない要素や、デザインの変更を実装に反映していない要素は、design.json と同じフォルダの pending.json に
    {"画面": ["要素の ID"]} の形で書く（"*" は画面全体）。違いがエラーではなく警告になる。実装したら消す
  - size は、縦横比が同じなら design.json と違ってもよい（拡大率を合わせて比べる）
"""
import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

DEFAULT_DESIGN = "docs/ui/design.json"
FORMAT_VERSION = 1
BROWSERS = ["google-chrome-stable", "google-chrome", "chromium", "chromium-browser", "chrome", "msedge", "microsoft-edge"]
BROWSER_PATHS = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
]
# 窓の大きさ。ヘッドレスの Chrome は、表示域が窓より低く、幅は 500px より狭くならない
WINDOW_MARGIN = 200
MIN_WINDOW_WIDTH = 500
MEASURE_WINDOW = (2560, 1600)
TYPES = {"text", "button", "image", "panel", "bar", "list", "input", "other"}
ANCHORS = {
    "top-left", "top", "top-right", "left", "center", "right", "bottom-left", "bottom", "bottom-right",
    "stretch-top", "stretch-bottom", "stretch-left", "stretch-right", "fill",
}
ID_RE = re.compile(r"^[a-z][a-z0-9-]*$")
DYNAMIC_RE = re.compile(r"\{\{|<(?:sc-for|sc-if|dc-import|x-import)\b", re.I)
VIEWPORT_UNIT_RE = re.compile(r"\d(?:vw|vh|vmin|vmax)\b")
COLOR_TOLERANCE = 8
RECT_KEYS = ["x", "y", "w", "h"]

# 撮影と実測の両方で使う。Design の独自タグを通常の箱として扱い、動きを止める
FREEZE_CSS = (
    "<style>x-dc{display:block}helmet{display:none}body{margin:0}"
    "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}</style>"
)

MEASURE_JS = r"""
(async () => {
  const round = v => Math.round(v * 100) / 100;
  const px = v => round(parseFloat(v) || 0);
  const ctx = Object.assign(document.createElement('canvas'), {width: 1, height: 1}).getContext('2d', {willReadFrequently: true});
  const hex = v => '#' + v.map(n => Math.round(n).toString(16).padStart(2, '0')).join('').toUpperCase();
  const color = v => {
    const m = /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)$/.exec(v);
    let c;
    if (m) c = [+m[1], +m[2], +m[3], m[4] === undefined ? 255 : +m[4] * 255];
    else { ctx.clearRect(0, 0, 1, 1); ctx.fillStyle = v; ctx.fillRect(0, 0, 1, 1); c = [...ctx.getImageData(0, 0, 1, 1).data]; }
    if (Math.round(c[3]) === 0) return null;
    return hex(Math.round(c[3]) === 255 ? c.slice(0, 3) : c);
  };
  const families = {}, probe = 'mmmmmmllliWQ01';
  const family = list => {
    const first = list.split(',')[0].trim().replace(/^["']|["']$/g, '');
    if (!(first in families)) {
      const generic = /^(serif|sans-serif|monospace|cursive|fantasy|system-ui|ui-.*|math|emoji)$/.test(first);
      const width = f => { ctx.font = '72px ' + f; return ctx.measureText(probe).width; };
      families[first] = generic ? 'generic'
        : ['monospace', 'serif', 'sans-serif'].some(g => width(`"${first}", ${g}`) !== width(g)) ? 'ok' : 'missing';
    }
    return first;
  };
  const font = el => {
    const s = getComputedStyle(el);
    return {family: family(s.fontFamily), size: px(s.fontSize), weight: +s.fontWeight, italic: s.fontStyle !== 'normal',
            line_height: s.lineHeight === 'normal' ? null : px(s.lineHeight), letter_spacing: px(s.letterSpacing)};
  };
  const shown = el => el.checkVisibility({visibilityProperty: true}) && el.getBoundingClientRect().width > 0;
  // el が受け持つ文字の節点（入れ子の data-ui の中は、そちらが受け持つ）
  const texts = el => {
    const out = [], walk = n => { for (const c of n.childNodes) {
      if (c.nodeType === 3 && c.data.trim()) out.push(c);
      else if (c.nodeType === 1 && !c.hasAttribute('data-ui') && !/^(script|style)$/i.test(c.tagName)) walk(c);
    } };
    walk(el); return out;
  };
  const style = (el, warn) => {
    const s = getComputedStyle(el), nodes = texts(el).filter(n => shown(n.parentElement)), out = {};
    const bg = color(s.backgroundColor);
    if (bg) out.background = bg;
    if (nodes.length || /^(input|textarea|select)$/i.test(el.tagName)) {
      const looks = new Map();
      for (const p of nodes.length ? nodes.map(n => n.parentElement) : [el]) {
        const l = {color: color(getComputedStyle(p).color), font: font(p)}; looks.set(JSON.stringify(l), l);
      }
      Object.assign(out, [...looks.values()][0]);
      out.text_align = s.textAlign;
      if (looks.size > 1) warn('1 つの要素に見た目の違う文字が混ざっている（最初の文字だけを記録した。data-ui を分ける）');
    }
    const sides = ['Top', 'Right', 'Bottom', 'Left'];
    const borders = sides.map(d => s[`border${d}Style`] === 'none' ? 0 : px(s[`border${d}Width`]));
    if (borders.some(Boolean)) {
      out.border = {width: borders, color: color(s[`border${sides[borders.findIndex(Boolean)]}Color`])};
      const cs = new Set(sides.filter((d, i) => borders[i]).map(d => s[`border${d}Color`]));
      if (cs.size > 1) warn('枠線の色が辺ごとに違う（最初の辺の色だけを記録した）');
    }
    const radius = ['TopLeft', 'TopRight', 'BottomRight', 'BottomLeft'].map(c => {
      const v = s[`border${c}Radius`];
      return v.includes('%') ? round(parseFloat(v) / 100 * Math.min(el.offsetWidth, el.offsetHeight)) : px(v); });
    if (radius.some(Boolean)) out.radius = radius;
    if (el.offsetWidth !== el.offsetHeight && /%/.test(s.borderTopLeftRadius + s.borderTopRightRadius + s.borderBottomRightRadius + s.borderBottomLeftRadius))
      warn('正方形でない要素の border-radius が % で、楕円になる（px で書く）');
    const padding = sides.map(d => px(s['padding' + d]));
    if (padding.some(Boolean)) out.padding = padding;
    if (+s.opacity !== 1) out.opacity = round(+s.opacity);
    // エンジンにそのまま移せるとは限らないので、CSS の値のまま残して知らせる
    const css = {};
    for (const [k, none] of [['backgroundImage', 'none'], ['boxShadow', 'none'], ['textShadow', 'none'], ['filter', 'none'],
        ['backdropFilter', 'none'], ['transform', 'none'], ['clipPath', 'none'], ['mixBlendMode', 'normal']])
      if (s[k] && s[k] !== none) css[k.replace(/[A-Z]/g, c => '-' + c.toLowerCase())] = s[k];
    if (Object.keys(css).length) { out.css = css; warn('エンジンで再現できるか確かめる CSS: ' + Object.keys(css).join(', ')); }
    return out;
  };
  const result = {errors: [], warnings: [], screens: [], colors: [], texts: [], styles: []};
  try {
    // Web フォントは使う文字の分だけ読み込まれるため、有無の判定に使う文字の分も先に読み込む
    const lists = new Set([...document.querySelectorAll('[data-ui-screen] *, [data-token-text], [data-ui-style]')].map(el => getComputedStyle(el).fontFamily));
    await Promise.all([...lists].map(f => document.fonts.load('72px ' + f, probe).catch(() => {})));
    await document.fonts.ready;
    const attr = (el, n) => el.getAttribute(n);
    const roots = [...document.querySelectorAll('[data-ui-screen]')];
    for (const root of roots) {
      const r0 = root.getBoundingClientRect(), id = attr(root, 'data-ui-screen');
      const rs = getComputedStyle(root);
      const screen = {id, spec: attr(root, 'data-ui-spec'), origin: [r0.x, r0.y], size: {w: round(r0.width), h: round(r0.height)},
                      background: color(rs.backgroundColor), elements: []};
      if (rs.backgroundImage !== 'none') result.warnings.push('画面の背景の background-image は記録されない（data-ui-type="image" の要素にする）');
      for (const el of root.querySelectorAll('[data-ui]')) {
        const name = attr(el, 'data-ui'), warn = m => result.warnings.push(`${name}: ${m}`);
        if (!shown(el)) { result.errors.push(`${name}: 表示されていない（大きさが 0 か、隠れている）`); continue; }
        const r = el.getBoundingClientRect(), parent = el.parentElement.closest('[data-ui]');
        const item = {id: name, type: attr(el, 'data-ui-type'), parent: parent && root.contains(parent) ? attr(parent, 'data-ui') : null,
                      anchor: attr(el, 'data-ui-anchor'), style_name: attr(el, 'data-ui-style'), state: attr(el, 'data-ui-state'),
                      rect: {x: round(r.x - r0.x), y: round(r.y - r0.y), w: round(r.width), h: round(r.height)}};
        const t = texts(el).filter(n => shown(n.parentElement)).map(n => n.data.trim().replace(/\s+/g, ' ')).join(' ') || attr(el, 'value');
        if (t) item.text = t;
        item.style = style(el, warn);
        screen.elements.push(item);
      }
      // data-ui の付け忘れ。文字は受け持つ要素がないもの、箱は背景か枠線があるものを探す
      for (const n of texts(root)) if (shown(n.parentElement)) result.errors.push(`data-ui のない文字がある: 「${n.data.trim().slice(0, 20)}」`);
      for (const el of root.querySelectorAll(':not([data-ui])')) {
        if (!shown(el) || el.closest('svg')?.parentElement.closest('[data-ui]')) continue;
        const s = getComputedStyle(el);
        if (color(s.backgroundColor) || s.backgroundImage !== 'none' || px(s.borderTopWidth) || /^(img|svg|canvas|video)$/i.test(el.tagName))
          result.warnings.push(`data-ui のない、見える要素がある: <${el.tagName.toLowerCase()}>${el.className && el.className.baseVal === undefined ? '.' + el.className : ''}`);
      }
      result.screens.push(screen);
    }
    const loose = sel => [...document.querySelectorAll(sel)].filter(el => !el.closest('[data-ui-screen]'));
    for (const el of loose('[data-token-color]'))
      result.colors.push({name: attr(el, 'data-token-color'), value: color(getComputedStyle(el).backgroundColor)});
    for (const el of loose('[data-token-text]')) result.texts.push({name: attr(el, 'data-token-text'), value: font(texts(el)[0]?.parentElement || el)});
    for (const el of loose('[data-ui-style]')) {
      const name = attr(el, 'data-ui-style'), state = attr(el, 'data-ui-state') || 'normal';
      result.styles.push({name, state, value: style(el, m => result.warnings.push(`${name}/${state}: ${m}`))});
    }
    for (const i of document.images) if (!i.naturalWidth) result.warnings.push('読み込めない画像がある: ' + i.getAttribute('src'));
    for (const [f, st] of Object.entries(families)) {
      if (st === 'missing') result.errors.push(`フォント「${f}」が読み込めない（別のフォントで測ると寸法がずれる）`);
      if (st === 'generic') result.warnings.push(`フォントの名前が「${f}」（環境で変わる。同梱するフォントの名前を先頭に書く）`);
    }
  } catch (e) { result.errors.push('実測に失敗した: ' + e.message); }
  const out = document.createElement('pre');
  out.id = 'ui-design-result';
  out.textContent = btoa(unescape(encodeURIComponent(JSON.stringify(result))));
  document.documentElement.appendChild(out);
})();
"""


class Fatal(Exception):
    """使い方の誤りや環境の不足。終了コード 2 にする。"""


class Report:
    def __init__(self):
        self.errors, self.warnings = [], []

    def error(self, where, msg):
        self.errors.append(f"{where}: {msg}")

    def warn(self, where, msg):
        self.warnings.append(f"{where}: {msg}")

    def finish(self, ok):
        for w in self.warnings:
            print(f"警告: {w}")
        for e in self.errors:
            print(f"エラー: {e}")
        print(f"エラー {len(self.errors)} 件、警告 {len(self.warnings)} 件" if self.errors else ok)
        return 1 if self.errors else 0


# ---- Chrome ----

def find_browser():
    env = os.environ.get("CHROME")
    if env:
        found = shutil.which(env)
        if not found:
            raise Fatal(f"環境変数 CHROME の {env} が見つからない")
        return found
    for name in BROWSERS + BROWSER_PATHS:
        found = shutil.which(name)
        if found:
            return found
    raise Fatal("Chrome・Chromium・Edge が見つからない（環境変数 CHROME で場所を指定できる）")


def run_browser(browser, profile, window, page, *extra):
    cmd = [browser, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
           "--no-first-run", "--disable-extensions", "--allow-file-access-from-files", f"--user-data-dir={profile}",
           "--virtual-time-budget=10000", f"--window-size={window[0]},{window[1]}", *extra, page.as_uri()]
    if hasattr(os, "geteuid") and os.geteuid() == 0:
        cmd.insert(1, "--no-sandbox")
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=90)
    except subprocess.TimeoutExpired:
        raise Fatal("Chrome が 90 秒以内に終わらなかった")
    return p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def prepared_page(source, text, work, script=""):
    """元のフォルダを基準に相対パスを解決したまま、止めるための CSS と実測のスクリプトを足した写しを作る。"""
    head = f'<base href="{source.resolve().parent.as_uri()}/">'
    body = FREEZE_CSS + (f"<script>addEventListener('load',()=>{{{script}}})</script>" if script else "")
    m = re.search(r"<head[^>]*>", text, re.I) or re.search(r"<!doctype[^>]*>", text, re.I)
    at = m.end() if m else 0
    page = work / ("measure.html" if script else "shot.html")
    page.write_text(text[:at] + '<meta charset="utf-8">' + head + text[at:] + body, encoding="utf-8")
    return page


def measure(browser, work, source, text):
    page = prepared_page(source, text, work, MEASURE_JS)
    out, err = run_browser(browser, work / "profile", MEASURE_WINDOW, page, "--dump-dom")
    m = re.search(r'<pre id="ui-design-result">([A-Za-z0-9+/=]+)</pre>', out)
    if not m:
        raise Fatal(f"{source}: Chrome から結果を受け取れなかった\n{err[-800:]}")
    return json.loads(base64.b64decode(m.group(1)))


def screenshot(browser, work, source, text, size, dest):
    page = prepared_page(source, text, work)
    shot = work / "shot.png"
    shot.unlink(missing_ok=True)
    window = (max(size[0], MIN_WINDOW_WIDTH), size[1] + WINDOW_MARGIN)
    _, err = run_browser(browser, work / "profile", window, page, f"--screenshot={shot}")
    if not shot.exists():
        raise Fatal(f"{source}: 画像を撮れなかった\n{err[-800:]}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_bytes(crop_png(shot.read_bytes(), *size))


def crop_png(data, width, height):
    """PNG の左上から width × height を切り出す（8 ビットの RGB / RGBA だけを扱う）。"""
    pos, idat, header = 8, b"", None
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    w, h, depth, ctype, _, _, interlace = header
    if depth != 8 or ctype not in (2, 6) or interlace or w < width or h < height:
        raise Fatal(f"想定外の PNG（{w}x{h}, depth {depth}, type {ctype}）")
    bpp = 3 if ctype == 2 else 4
    stride = w * bpp + 1
    raw = zlib.decompress(idat)
    if w == width:  # 行を落とすだけなら、フィルタを解く必要がない
        rows = raw[:stride * height]
    else:
        prev, parts = bytearray(w * bpp), []
        for y in range(height):
            line = bytearray(raw[y * stride + 1:(y + 1) * stride])
            unfilter(raw[y * stride], line, prev, bpp)
            parts.append(b"\0" + line[:width * bpp])
            prev = line
        rows = b"".join(parts)

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, ctype, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def unfilter(kind, line, prev, bpp):
    for i in range(len(line)):
        a = line[i - bpp] if i >= bpp else 0
        b = prev[i]
        c = prev[i - bpp] if i >= bpp else 0
        if kind == 1:
            add = a
        elif kind == 2:
            add = b
        elif kind == 3:
            add = (a + b) // 2
        elif kind == 4:
            p = a + b - c
            pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            add = a if pa <= pb and pa <= pc else b if pb <= pc else c
        else:
            add = 0
        line[i] = (line[i] + add) & 255


# ---- extract ----

def source_files(folder):
    return sorted(p for p in folder.rglob("*") if p.suffix.lower() in (".html", ".htm", ".css") and p.is_file())


def digest(folder):
    """HTML と CSS の内容のハッシュ。改行コードの違いは無視する（Windows の checkout で変わるため）。"""
    h = hashlib.sha256()
    for p in source_files(folder):
        h.update(p.relative_to(folder).as_posix().encode() + b"\0")
        h.update(p.read_bytes().replace(b"\r\n", b"\n") + b"\0")
    return h.hexdigest()


def placement(rect, parent, anchor):
    """親に対する余白と、基準点からのずれ（要素の同じ側の点で測る）。"""
    left, top = rect["x"] - parent["x"], rect["y"] - parent["y"]
    right, bottom = parent["w"] - left - rect["w"], parent["h"] - top - rect["h"]
    out = {"margin": {k: round(v, 2) for k, v in zip(("left", "top", "right", "bottom"), (left, top, right, bottom))}}
    if anchor != "fill" and not anchor.startswith("stretch"):
        fx = 0 if "left" in anchor else 1 if "right" in anchor else 0.5
        fy = 0 if "top" in anchor else 1 if "bottom" in anchor else 0.5
        out["offset"] = {"x": round(left + fx * (rect["w"] - parent["w"]), 2), "y": round(top + fy * (rect["h"] - parent["h"]), 2)}
    return out


def build_tokens(pages, report):
    colors, texts, styles = {}, {}, {}
    for where, page in pages:
        for kind, table in (("colors", colors), ("texts", texts)):
            for t in page[kind]:
                name, value = t["name"], t["value"]
                if not ID_RE.match(name):
                    report.error(where, f"名前「{name}」は英小文字で始まる英小文字・数字・- にする")
                if value is None:
                    report.error(where, f"色 {name} の background-color がない")
                elif name in table and table[name] != value:
                    report.error(where, f"{name} が 2 回、違う値で決められている")
                elif value in table.values() and name not in table:
                    report.warn(where, f"{name} は別の名前と同じ値（要素には先に書いた名前が付く）")
                table.setdefault(name, value)
        for s in page["styles"]:
            states = styles.setdefault(s["name"], {})
            if s["state"] in states and states[s["state"]] != s["value"]:
                report.error(where, f"スタイル {s['name']}/{s['state']} が 2 回、違う見た目で決められている")
            states.setdefault(s["state"], s["value"])
    return colors, texts, styles


def name_values(style, colors, texts, where, report):
    """見た目の値に、一致する色と文字の名前を添える。名前のない値は、その場で決めた値として知らせる。"""
    by_color = {v: k for k, v in reversed(list(colors.items()))}
    tokens = {}
    for key, value in (("background", style.get("background")), ("color", style.get("color")),
                       ("border", style.get("border", {}).get("color"))):
        if value in by_color:
            tokens[key] = by_color[value]
        elif value:
            report.warn(where, f"{key} の {value} に色の名前がない")
    if "font" in style:
        name = next((k for k, v in texts.items() if v == style["font"]), None)
        if name:
            tokens["font"] = name
        else:
            f = style["font"]
            report.warn(where, f"文字（{f['family']} {f['size']}px {f['weight']}）に一致する文字の段階がない")
    if tokens:
        style["tokens"] = tokens


def build_screen(where, raw, styles, report):
    sid = raw["id"]
    if not ID_RE.match(sid or ""):
        report.error(where, f"画面の ID「{sid}」は英小文字で始まる英小文字・数字・- にする")
    if not raw["spec"]:
        report.error(where, "画面に data-ui-spec（仕様書の節番号）がない")
    if raw["origin"] != [0, 0]:
        report.error(where, f"画面の枠が左上にない（{raw['origin']}）")
    size = raw["size"]
    if not all(v > 0 and v == int(v) for v in size.values()):
        report.error(where, f"画面の大きさが整数の px でない（{size['w']}x{size['h']}）")
    elements, rects = {}, {None: {"x": 0, "y": 0, **size}}
    for e in raw["elements"]:
        eid = e.pop("id")
        at = f"{where} {eid}"
        if not ID_RE.match(eid):
            report.error(at, "要素の ID は英小文字で始まる英小文字・数字・- にする")
        if eid in elements:
            report.error(at, "要素の ID が重複している")
            continue
        if e["type"] not in TYPES:
            report.error(at, f"data-ui-type が「{e['type']}」（{' / '.join(sorted(TYPES))} のどれかにする）")
        if not e["anchor"]:
            if e["parent"] is None:
                report.error(at, "画面の直下の要素に data-ui-anchor がない")
            e["anchor"] = "top-left"
        elif e["anchor"] not in ANCHORS:
            report.error(at, f"data-ui-anchor の「{e['anchor']}」は使えない")
            e["anchor"] = "top-left"
        r = e["rect"]
        if r["x"] < -1 or r["y"] < -1 or r["x"] + r["w"] > size["w"] + 1 or r["y"] + r["h"] > size["h"] + 1:
            report.warn(at, "画面の外にはみ出している")
        rects[eid] = r
        e.update(placement(r, rects.get(e["parent"], rects[None]), e["anchor"]))
        name, state = e.pop("style_name"), e.pop("state")
        if name:
            state = state or "normal"
            e["style_ref"] = f"{name}/{state}"
            sample = styles.get(name, {}).get(state)
            if sample is None:
                report.error(at, f"スタイル見本に {name}/{state} がない")
            elif sample != e["style"]:
                diff = sorted(k for k in {*sample, *e["style"]} if sample.get(k) != e["style"].get(k))
                report.warn(at, f"スタイル見本 {name}/{state} と違う: {', '.join(diff)}")
        elements[eid] = e
    if not elements:
        report.error(where, "data-ui を付けた要素がない")
    return {"spec": raw["spec"], "size": size, "background": raw["background"], "elements": elements}


def cmd_extract(args):
    folder, out = Path(args.source), Path(args.out)
    if not folder.is_dir():
        raise Fatal(f"{folder} というフォルダがない")
    browser, report = find_browser(), Report()
    pages, shots, texts_of = [], [], {}
    with tempfile.TemporaryDirectory(prefix="ui-design-", ignore_cleanup_errors=True) as tmp:
        work = Path(tmp)
        for path in source_files(folder):
            if path.suffix.lower() == ".css":
                continue
            text = path.read_text(encoding="utf-8")
            if not re.search(r"\sdata-(?:ui|token)-", text):
                continue
            where = path.relative_to(folder).as_posix()
            if DYNAMIC_RE.search(text):
                report.error(where, "{{…}}・sc-for・sc-if・dc-import・x-import は実測できない（値と要素をそのまま書く）")
            if VIEWPORT_UNIT_RE.search(text):
                report.error(where, "vw・vh などは、窓の大きさで値が変わるため使えない（px で書く）")
            page = measure(browser, work, path, text)
            for m in page["errors"]:
                report.error(where, m)
            for m in page["warnings"]:
                report.warn(where, m)
            if len(page["screens"]) > 1:
                report.error(where, "1 つのファイルに画面が 2 つ以上ある（画面ごとに分ける）")
            pages.append((where, page))
            texts_of[where] = (path, text)
        colors, texts, styles = build_tokens(pages, report)
        screens = {}
        for where, page in pages:
            for raw in page["screens"][:1]:
                if raw["id"] in screens:
                    report.error(where, f"画面 {raw['id']} が 2 つある")
                    continue
                screens[raw["id"]] = {"file": where, **build_screen(where, raw, styles, report)}
        if not screens:
            report.error(str(folder), "data-ui-screen を付けた画面がない")
        if not colors or not texts:
            report.error(str(folder), "スタイル見本（data-token-color と data-token-text）がない")
        if len({(s["size"]["w"], s["size"]["h"]) for s in screens.values()}) > 1:
            report.warn(str(folder), "画面ごとに大きさが違う")
        # 名前の付与は、見本との比較が済んでから行う（比較に名前を混ぜないため）
        for name, states in styles.items():
            for state, s in states.items():
                name_values(s, colors, texts, f"スタイル {name}/{state}", report)
        for s in screens.values():
            for eid, e in s["elements"].items():
                name_values(e["style"], colors, texts, f"{s['file']} {eid}", report)
        if report.errors:  # 誤った値を実装に渡さないよう、何も書き換えない
            report.error(str(out), "エラーがあるため書き出さなかった")
            return report.finish("")
        reference = out.parent / "reference"
        for sid, s in screens.items():
            path, text = texts_of[s["file"]]
            shot = work / "out" / f"{sid}.png"
            screenshot(browser, work, path, text, (int(s["size"]["w"]), int(s["size"]["h"])), shot)
            shots.append(shot)
            s["reference"] = f"reference/{sid}.png"
        reference.mkdir(parents=True, exist_ok=True)
        for old in reference.glob("*.png"):
            if old.stem not in screens:
                old.unlink()
        for shot in shots:
            shutil.copyfile(shot, reference / shot.name)
    design = {
        "format": FORMAT_VERSION,
        "note": "scripts/ui-design.py extract が作る。手で編集しない（元の HTML を直して作り直す）",
        "source": {"dir": Path(os.path.relpath(folder, out.parent)).as_posix(), "sha256": digest(folder)},
        "colors": colors, "texts": texts, "styles": styles, "screens": screens,
    }
    out.write_text(json.dumps(design, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    n = sum(len(s["elements"]) for s in screens.values())
    return report.finish(f"{out} を作った（画面 {len(screens)}、要素 {n}、色 {len(colors)}、文字 {len(texts)}、警告 {len(report.warnings)} 件）")


# ---- verify / check ----

def load_json(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise Fatal(f"{path} がない")
    except json.JSONDecodeError as e:
        raise Fatal(f"{path} が JSON として読めない: {e}")


def verify(design_path, design, report):
    folder = Path(design_path).parent / design["source"]["dir"]
    if not folder.is_dir():
        report.error(design_path, f"元の HTML のフォルダ {folder} がない")
    elif digest(folder) != design["source"]["sha256"]:
        report.error(design_path, f"{folder} が変わっている。extract で作り直す")


def cmd_verify(args):
    report = Report()
    verify(args.design, load_json(args.design), report)
    return report.finish(f"{args.design} は元の HTML と一致している")


def parse_color(v):
    m = re.fullmatch(r"#([0-9a-fA-F]{6})([0-9a-fA-F]{2})?", v) if isinstance(v, str) else None
    return tuple(bytes.fromhex(m.group(1) + (m.group(2) or "ff"))) if m else None


def numbers(value, count):
    return (isinstance(value, list) and len(value) == count
            and all(isinstance(v, (int, float)) and not isinstance(v, bool) for v in value))


def cmd_check(args):
    design, actual, report = load_json(args.design), load_json(args.actual), Report()
    verify(args.design, design, report)
    screens = actual.get("screens") if isinstance(actual, dict) else None
    if not isinstance(screens, dict) or not screens:
        report.error(args.actual, "screens が空か、ない（画面を 1 つも照合できない）")
        screens = {}
    pending_path = Path(args.design).parent / "pending.json"
    pending = load_json(pending_path) if pending_path.exists() else {}
    compared = 0
    for sid, got in screens.items():
        waiting = set(pending.get(sid, []))
        want = design["screens"].get(sid)
        found = Report()  # この画面の違い。pending にある要素の分は警告に落とす
        if want is None:
            found.error(sid, "design.json にない画面")
        elif not isinstance(got, dict) or not numbers(got.get("size"), 2) or min(got["size"]) <= 0:
            report.error(sid, "size が [幅, 高さ] でない")
            continue
        else:
            size, scale = got["size"], got["size"][0] / want["size"]["w"]
            if abs(scale / (size[1] / want["size"]["h"]) - 1) > 0.01:
                found.error(sid, f"縦横比が違う（デザイン {want['size']['w']}x{want['size']['h']}、実装 {size[0]}x{size[1]}）")
            else:
                elements = got.get("elements", {})
                for eid in [*want["elements"], *sorted(set(elements) - set(want["elements"]))]:
                    one = Report()
                    if eid not in elements:
                        one.error(f"{sid} {eid}", "実装にない要素")
                    elif eid not in want["elements"]:
                        one.error(f"{sid} {eid}", "design.json にない要素")
                    else:
                        compare(f"{sid} {eid}", want["elements"][eid], elements[eid], scale, args, one)
                        compared += 1
                    if eid in waiting:
                        for m in one.errors:
                            report.warnings.append(f"{m}（pending）")
                        if not one.errors:
                            report.warn(f"{sid} {eid}", "デザインと一致している。pending.json から消す")
                    else:
                        found.errors += one.errors
        if "*" in waiting:
            report.warnings += [f"{m}（pending）" for m in found.errors]
            if not found.errors:
                report.warn(sid, 'デザインと一致している。pending.json から "*" を消す')
        else:
            report.errors += found.errors
    rest = [sid for sid in design["screens"] if sid not in screens]
    if rest:
        report.warn(args.actual, f"照合していない画面: {', '.join(rest)}")
    return report.finish(f"デザインと一致している（画面 {len(screens)}、要素 {compared}、警告 {len(report.warnings)} 件）")


def compare(at, want, got, scale, args, report):
    rect = got.get("rect") if isinstance(got, dict) else None
    if not numbers(rect, 4):
        report.error(at, "rect が [x, y, 幅, 高さ] でない")
        return
    # 文字の箱は、同じフォントでもエンジンごとに寸法の測り方が違うため、許容差を分ける
    limit = args.text_tolerance if want["type"] == "text" else args.tolerance
    for key, value in zip(RECT_KEYS, rect):
        value = value / scale
        if abs(value - want["rect"][key]) > limit:
            report.error(at, f"{key} がデザインでは {want['rect'][key]}、実装では {value:.1f}（許容差 {limit}）")
    style = want["style"]
    for key in ("background", "color"):
        if key not in got:
            continue
        a, b = parse_color(style.get(key)), parse_color(got[key])
        if b is None:
            report.error(at, f"{key} の {got[key]!r} は #RRGGBB か #RRGGBBAA で書く")
        elif a is None:
            if b[3]:
                report.error(at, f"{key} がデザインにはない（実装では {got[key]}）")
        elif max(abs(x - y) for x, y in zip(a, b)) > COLOR_TOLERANCE:
            report.error(at, f"{key} がデザインでは {style[key]}、実装では {got[key]}")
    if "font_size" in got:
        if "font" not in style:
            report.error(at, "デザインに文字がない要素に font_size がある")
        elif not numbers([got["font_size"]], 1) or abs(got["font_size"] / scale - style["font"]["size"]) > 1:
            report.error(at, f"font_size がデザインでは {style['font']['size']}、実装では {got['font_size']}（拡大率 {scale:.2f}）")


def main(argv=None):
    ap = argparse.ArgumentParser(description="画面のデザイン（HTML）の抽出と、実装との照合。詳しくはスクリプト冒頭の説明")
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("extract", help="HTML から design.json と正解画像を作る")
    p.add_argument("source", help="HTML のフォルダ（docs/ui/snapshot か docs/ui/mockups）")
    p.add_argument("--out", default=DEFAULT_DESIGN)
    p.set_defaults(run=cmd_extract)
    p = sub.add_parser("verify", help="design.json が今の HTML から作られたものかを確かめる")
    p.add_argument("--design", default=DEFAULT_DESIGN)
    p.set_defaults(run=cmd_verify)
    p = sub.add_parser("check", help="実装した画面の位置・大きさ・色を照合する")
    p.add_argument("actual", help="ゲームのテストが書き出した JSON")
    p.add_argument("--design", default=DEFAULT_DESIGN)
    p.add_argument("--tolerance", type=float, default=2, help="位置と大きさの許容差（デザインの px。既定 2）")
    p.add_argument("--text-tolerance", type=float, default=8, help="種類が text の要素の許容差（既定 8）")
    p.set_defaults(run=cmd_check)
    args = ap.parse_args(argv)
    try:
        return args.run(args)
    except Fatal as e:
        print(f"エラー: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
