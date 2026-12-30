#!/usr/bin/env python3
"""仕様書（docs/spec.md）を、人間が読みやすい 1 ファイルの HTML（docs/spec.html）に変換する。

使い方:
  python3 scripts/spec-view.py               # docs/spec.html を作る
  python3 scripts/spec-view.py --open        # 作って、ブラウザで開く
  python3 scripts/spec-view.py --out x.html  # 出力先を変える

- 正は docs/spec.md。HTML は閲覧用で、コミットも編集もしない。仕様書を直したら作り直す
- 文章は書き換えない。変えるのは見せ方だけで、次のことをする
  - 人間の判断が必要なもの（【人間判断】、受け入れ条件のない節、10 章の未決事項）を冒頭に集める
  - 本文の P-nnn を「値 単位 P-nnn」と表示する。spec x.x・AC・P には参照先へのリンクを付ける
  - 5.1 の画面遷移表から図を作る
  - 受け入れ条件（AC）を題名だけの一覧に折りたたむ
- 書式の誤りがあっても HTML は作り、誤りの一覧を冒頭に出す（検査そのものは spec-lint.py が行う）
- 仕様書の解析は scripts/spec-lint.py の処理を使う。外部ライブラリは使わない

終了コード: 0 = 作成した、2 = 仕様書がないか、使い方の誤り
"""
import argparse
import datetime
import html
import importlib.util
import re
import sys
import unicodedata
import webbrowser
from pathlib import Path

_mod = importlib.util.spec_from_file_location("spec_lint", Path(__file__).resolve().parent / "spec-lint.py")
sl = importlib.util.module_from_spec(_mod)
_mod.loader.exec_module(sl)

OUT_PATH = "docs/spec.html"
FENCE_RE = re.compile(r"^\s*(`{3,}|~{3,})")
ITEM_RE = re.compile(r"^(\s*)([-*+]|\d+[.)])\s+(.*)$")
QUOTE_RE = re.compile(r"^\s*>\s?(.*)$")
RULE_RE = re.compile(r"^\s*([-*_])(\s*\1){2,}\s*$")
SAFE_URL_RE = re.compile(r"^(?:https?://|mailto:|(?![a-z][a-z0-9+.-]*:))", re.I)

esc = html.escape


def indent_of(s):
    return len(s) - len(s.lstrip())


# ---------------------------------------------------------------- 本文

class Renderer:
    def __init__(self, spec):
        self.spec = spec
        self.sec_at = {s.idx: s for s in spec.sections.values()}
        self.ac_at = {a.idx: a for a in spec.acs.values()}
        self.param_at = {p.idx: p for p in spec.params.values()}
        self.no_ac = {s.num for s in sections_without_ac(spec)}
        self.anchors = True  # 冒頭のまとめに同じ文を再掲するときは、id が重複しないよう False にする
        self.tokens = [
            (re.compile(r"(`+)(.+?)\1"), lambda m, _: f"<code>{esc(m.group(2).strip())}</code>"),
            (re.compile(r"(!?)\[([^\]]*)\]\(([^)\s]+)\)"), self._link),
            (re.compile(r"\*\*(.+?)\*\*"), lambda m, _: f"<strong>{self.inline(m.group(1))}</strong>"),
            (re.compile(r"~~(.+?)~~"), lambda m, _: f"<del>{self.inline(m.group(1))}</del>"),
            (re.compile(r"<br\s*/?>", re.I), lambda m, _: "<br>"),
            (re.compile(re.escape(sl.HUMAN_MARK)), lambda m, _: f'<span class="human">{sl.HUMAN_MARK}</span>'),
            (sl.P_REF_RE, self._param),
            (sl.AC_REF_RE, self._ac_ref),
            (sl.SPEC_REF_RE, self._spec_ref),
        ]

    # ---- 行の中

    def inline(self, text):
        out, pos = [], 0
        while pos < len(text):
            best = None
            for rx, fn in self.tokens:
                m = rx.search(text, pos)
                if m and (best is None or m.start() < best[0].start()):
                    best = (m, fn)
            if best is None:
                break
            m, fn = best
            out += [esc(text[pos:m.start()]), fn(m, text[m.end():])]
            pos = m.end()
        out.append(esc(text[pos:]))
        return "".join(out)

    def _link(self, m, _):
        bang, label, url = m.groups()
        if not SAFE_URL_RE.match(url):
            return esc(m.group(0))
        if bang:
            return f'<img src="{esc(url)}" alt="{esc(label)}">'
        return f'<a href="{esc(url)}">{self.inline(label)}</a>'

    def _param(self, m, rest):
        pid = f"P-{m.group(1)}"
        p = self.spec.params.get(pid)
        if p is None:
            return f'<span class="broken" title="参照先がない">{esc(m.group(0))}</span>'
        if p.deleted:
            return f'<a class="ref" href="#{pid}">{pid}（削除済み）</a>'
        # 「P-002 タイル上」のように、続けて単位が書いてあれば重ねて出さない
        unit = "" if p.unit in ("", "-") or rest.lstrip().startswith(p.unit) else f" {p.unit}"
        return (f'<a class="param" href="#{pid}" title="{esc(p.name)}">{esc(p.value + unit)}'
                f"<small>{pid}</small></a>")

    def _ac_ref(self, m, _):
        id_ = sl.ac_id(m.group(1), m.group(2))
        ac = self.spec.acs.get(id_)
        if ac is None:
            return f'<span class="broken" title="参照先がない">{esc(m.group(0))}</span>'
        return f'<a class="ref" href="#{id_}" title="{esc(ac.title)}">{esc(m.group(0))}</a>'

    def _spec_ref(self, m, _):
        sec = self.spec.sections.get(m.group(1))
        if sec is None:
            return f'<span class="broken" title="参照先がない">{esc(m.group(0))}</span>'
        return f'<a class="ref" href="#s{sec.num}" title="{esc(sec.title)}">{esc(m.group(0))}</a>'

    def anchor(self, idx, text):
        """冒頭のまとめから飛べるように、【人間判断】の行に目印を付ける。"""
        return f'<span id="L{idx + 1}"></span>' if self.anchors and sl.HUMAN_MARK in text else ""

    def line(self, idx, text):
        return self.anchor(idx, text) + self.inline(text)

    def join(self, rows):
        """段落の中の改行。日本語どうしの間には空白を入れない。"""
        out, prev = [], ""
        for idx, raw in rows:
            text = raw.strip()
            if out:
                if prev.endswith("  "):
                    out.append("<br>")
                elif prev.strip()[-1:].isascii() or text[:1].isascii():
                    out.append(" ")
            out.append(self.line(idx, text))
            prev = raw
        return "".join(out)

    # ---- かたまり

    def rows(self, idxs):
        return [(i, self.spec.lines[i]) for i in idxs]

    def _starts_block(self, idx, s):
        return (not s.strip() or idx in self.sec_at or sl.HEADING_RE.match(s) or FENCE_RE.match(s)
                or s.strip().startswith("|") or QUOTE_RE.match(s) or ITEM_RE.match(s) or RULE_RE.match(s))

    def blocks(self, rows):
        """(行番号, 文字列) の並びを HTML にする。解釈できない行は段落として残し、捨てない。"""
        out, k, n = [], 0, len(rows)
        while k < n:
            idx, s = rows[k]
            start = k
            if not s.strip():
                k += 1
                continue
            fence = FENCE_RE.match(s)
            if fence:
                k += 1
                while k < n and not FENCE_RE.match(rows[k][1]):
                    k += 1
                body = rows[start + 1:k]
                k += 1
                out.append("".join(self.anchor(i, t) for i, t in body)
                           + "<pre><code>" + esc("\n".join(t for _, t in body)) + "</code></pre>")
                continue
            h = sl.HEADING_RE.match(s)
            if h:
                out.append(self.heading(idx, h))
                k += 1
                continue
            if s.strip().startswith("|"):
                while k < n and rows[k][1].strip().startswith("|"):
                    k += 1
                out.append(self.table(rows[start:k]))
                continue
            if RULE_RE.match(s):
                out.append("<hr>")
                k += 1
                continue
            if QUOTE_RE.match(s):
                while k < n and QUOTE_RE.match(rows[k][1]):
                    k += 1
                inner = [(i, QUOTE_RE.match(t).group(1)) for i, t in rows[start:k]]
                out.append(f"<blockquote>{self.blocks(inner)}</blockquote>")
                continue
            if idx in self.ac_at and not s[:1].isspace():
                k += 1
                while k < n and (not rows[k][1].strip() or rows[k][1][:1].isspace()):
                    k += 1
                out.append(self.ac(self.ac_at[idx], rows[start:k]))
                continue
            if ITEM_RE.match(s):
                base = indent_of(s)
                k += 1
                while k < n:
                    t = rows[k][1]
                    if not t.strip():
                        # 空行の後も、項目か字下げが続くなら同じ一覧とする
                        nxt = next((r for r in rows[k:] if r[1].strip()), None)
                        if nxt is None or nxt[0] in self.ac_at or not (
                                ITEM_RE.match(nxt[1]) or indent_of(nxt[1]) > base):
                            break
                    elif rows[k][0] in self.ac_at or (not ITEM_RE.match(t) and indent_of(t) <= base):
                        break
                    k += 1
                out.append(self.list(rows[start:k]))
                continue
            k += 1
            while k < n and not self._starts_block(*rows[k]):
                k += 1
            out.append(f"<p>{self.join(rows[start:k])}</p>")
        return "\n".join(out)

    def heading(self, idx, m):
        level = min(len(m.group(1)), 6)
        sec = self.sec_at.get(idx)
        if sec is None:
            return f"<h{level}>{self.line(idx, m.group(2))}</h{level}>"
        id_ = f' id="s{sec.num}"' if self.anchors else ""
        tag = '<span class="tag">人間が確認</span>' if sec.num in self.no_ac else ""
        cls = ' class="deleted"' if self.spec.is_deleted(sec.num) else ""
        return (f'<h{level}{id_}{cls}><span class="num">{sec.num}</span> '
                f"{self.line(idx, sec.title)}{tag}</h{level}>")

    def list(self, rows):
        base = indent_of(rows[0][1])
        out, items, kind = [], [], None

        def flush():
            if not items:
                return
            start = f' start="{items[0][0]}"' if kind == "ol" and items[0][0] != "1" else ""
            lis = "".join(f"<li>{self.line(i, t)}{self.blocks(sub)}</li>" for _, i, t, sub in items)
            out.append(f"<{kind}{start}>{lis}</{kind}>")
            items.clear()

        for idx, s in rows:
            m = ITEM_RE.match(s)
            if m and indent_of(s) <= base:
                k = "ol" if m.group(2)[0].isdigit() else "ul"
                if k != kind:
                    flush()
                    kind = k
                items.append((m.group(2)[:-1], idx, m.group(3), []))
            else:
                items[-1][3].append((idx, s))
        flush()
        return "".join(out)

    def table(self, rows):
        parsed = [(i, sl.split_row(s)) for i, s in rows]
        (hidx, header), body = parsed[0], parsed[1:]
        if body and sl.is_separator(body[0][1]):
            body = body[1:]
        out = ["<tr>" + "".join(f"<th>{self.line(hidx, c)}</th>" for c in header) + "</tr>"]
        for i, cells in body:
            p = self.param_at.get(i)
            attr = f' id="{p.id}"' if p and self.anchors else ""
            attr += ' class="deleted"' if p and p.deleted else ""
            tds = [esc(c) if p and j == 0 else self.line(i, c) for j, c in enumerate(cells)]
            tds += [""] * (len(header) - len(cells))
            out.append(f"<tr{attr}>" + "".join(f"<td>{c}</td>" for c in tds) + "</tr>")
        return f'<div class="scroll"><table>{"".join(out)}</table></div>'

    def ac(self, ac, rows):
        parts = []  # [見出し, 行の一覧]
        for idx, s in rows[1:]:
            if not s.strip():
                continue
            m = sl.AC_FIELD_RE.match(s)
            if m:
                parts.append([m.group(1), [(idx, m.group(2))]])
            elif parts:
                parts[-1][1].append((idx, s.strip()))
            else:
                parts.append(["補足", [(idx, s.strip())]])
        dl = "".join(f"<dt>{k}</dt><dd>{'<br>'.join(self.line(i, t) for i, t in ls)}</dd>" for k, ls in parts)
        id_ = f' id="{ac.id}"' if self.anchors else ""
        cls = "ac deleted" if ac.deleted else "ac"
        badge = ""
        if any(sl.HUMAN_MARK in t for _, ls in parts for _, t in ls):
            badge = f'<span class="human">{sl.HUMAN_MARK}</span>'
        return (f'<details class="{cls}"{id_}><summary><span class="acid">{ac.id}</span> '
                f"{self.line(ac.idx, ac.title)}{badge}</summary><dl>{dl}</dl></details>")


# ---------------------------------------------------------------- 画面遷移図

def text_width(s, size):
    return sum(size if unicodedata.east_asian_width(c) in "WFA" else size * 0.58 for c in s)


def wrap(s, size, width):
    lines, cur = [], ""
    for c in s:
        if cur and text_width(cur + c, size) > width:
            lines.append(cur)
            cur = c.lstrip()
        else:
            cur += c
    return lines + [cur]


def transitions(spec):
    """5.1 の画面遷移表の (遷移元, 条件, 遷移先)。"""
    def node(s):
        return s.replace("(", "（").replace(")", "）").strip()

    return [(node(c[0]), c[1], node(c[2]))
            for _, _, rows, _ in sl._tables_in(spec, "5.1", sl.TRANSITION_HEADER)
            for _, c in rows if len(c) == 3 and c[0] and c[2]]


def diagram(edges):
    """画面を起動からの近さで左から右に並べる。

    操作は箱の中の行に書き、線はその行から出すので、線の上の文字が重なることはない。
    右隣の列への線は実線、それ以外（戻る線など）は図の下を回る点線で、遷移先ごとに 1 本にまとめる。
    """
    if not edges:
        return ""
    names = list(dict.fromkeys(n for a, _, b in edges for n in (a, b)))
    outs = {n: [(c, b) for a, c, b in edges if a == n] for n in names}
    depth, todo = {}, [sl.START_NODE] if sl.START_NODE in outs else [names[0]]
    depth[todo[0]] = 0
    order = [todo[0]]
    while todo:
        a = todo.pop(0)
        for _, b in outs[a]:
            if b not in depth:
                depth[b] = depth[a] + 1
                order.append(b)
                todo.append(b)
    lost = [n for n in names if n not in depth]  # たどり着けない画面（spec-lint のエラー）も描く
    last = max(depth.values()) + 1
    for n in lost:
        depth[n] = last
    order += lost

    size, lh, head, pad = 12, 17, 30, 9
    cols = [[n for n in order if depth[n] == d] for d in range(max(depth.values()) + 1)]
    routed = list(dict.fromkeys(b for a, _, b in edges if depth[b] != depth[a] + 1))
    gap = 36 + 5 * len(routed)

    box, ports = {}, {}
    x, bottom = (20 + 5 * len(routed) if any(depth[b] == 0 for b in routed) else 1), 0
    for col in cols:
        y = 16
        width = 76 if all(n in (sl.START_NODE, sl.END_NODE) for n in col) else 164
        for n in col:
            cy, texts = y + head, []
            for k, (cond, b) in enumerate(outs[n]):
                if n == sl.START_NODE and cond in ("", "-"):  # 行き先は線で分かる
                    ports[(n, k)] = (x + width, y + head / 2)
                    continue
                label = b if cond in ("", "-") else f"{cond} → {b}"
                ls = wrap(label, size, width - 2 * pad)
                ports[(n, k)] = (x + width, cy + lh * len(ls) / 2)
                for t in ls:
                    texts.append((x + pad, cy + 12, t))
                    cy += lh
                cy += 4
            h = max(cy - y + (4 if texts else 0), head)
            box[n] = (x, y, width, h, texts)
            y += h + 22
        bottom = max(bottom, y)
        x += width + gap
    total_w = x - gap + (20 + 5 * len(routed) if routed else 1)

    lines = []
    for a in names:
        for k, (_, b) in enumerate(outs[a]):
            x1, y1 = ports[(a, k)]
            bx, by, *_ = box[b]
            y2 = by + head / 2
            if b not in routed or depth[b] == depth[a] + 1:
                c = gap / 2
                lines.append(f'<path class="fwd" d="M{x1} {y1:.1f} C{x1 + c} {y1:.1f} {bx - c} {y2:.1f} {bx - 2} {y2:.1f}"/>')
            else:
                r = routed.index(b)
                lane, right, left = bottom + 9 * r, x1 + 8 + 5 * r, bx - 14 - 5 * r
                lines.append(f'<path class="back" d="M{x1} {y1:.1f} H{right} V{lane} H{left} V{y2:.1f} H{bx - 2}"/>')
    nodes = []
    for n, (bx, by, width, h, texts) in box.items():
        cls = "node end" if n in (sl.START_NODE, sl.END_NODE) else "node"
        title = wrap(n, 13, width - 2 * pad)
        name = title[0] + ("…" if len(title) > 1 else "")
        nodes.append(
            f'<g class="{cls}"><title>{esc(n)}</title><rect x="{bx}" y="{by}" width="{width}" height="{h}" rx="6"/>'
            f'<text class="name" x="{bx + pad}" y="{by + 20}">{esc(name)}</text>'
            + "".join(f'<text x="{tx}" y="{ty:.1f}">{esc(t)}</text>' for tx, ty, t in texts) + "</g>")
    total_h = bottom + 9 * len(routed) + 6
    marker = "".join(
        f'<marker id="{i}" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="8" markerHeight="8" '
        f'markerUnits="userSpaceOnUse" orient="auto"><path class="{i}" d="M0 0L8 4L0 8z"/></marker>'
        for i in ("arrow", "arrow-back"))
    return (f'<figure><div class="scroll"><svg role="img" aria-label="画面遷移図" style="width:100%;max-width:{total_w}px;min-width:{total_w * 0.8:.0f}px" '
            f'viewBox="0 0 {total_w} {total_h}"><defs>{marker}</defs>{"".join(lines)}{"".join(nodes)}</svg></div>'
            "<figcaption>画面遷移図（下の表から自動で作成。点線は、前の画面に戻るなど、右隣の列以外への遷移）</figcaption></figure>")


# ---------------------------------------------------------------- 冒頭のまとめ

def sections_without_ac(spec):
    """振る舞いを書く章のうち、受け入れ条件がなく、人間が確認することになる節（spec-lint の --human-list と同じ基準）。"""
    have = {a.sec for a in spec.acs.values() if not a.deleted}
    return [s for s in sl.behavior_sections(spec) if sl.has_body(spec, s) and s.num not in have]


def is_none(text):
    return sl.norm(text).lstrip("-*").rstrip("。") in ("", "なし", "特になし")


def human_marks(spec):
    return [m for m in spec.human_marks if not spec.is_deleted(m[0])]


def open_items(spec):
    """10 章のうち「なし」以外の節。人間の確認が要る 10.2 を先に出す。"""
    secs = [s for s in spec.sections.values() if s.chapter == "10" and not spec.is_deleted(s.num)
            and not is_none("".join(spec.lines[i] for i in spec.own_lines(s)))]
    return sorted(secs, key=lambda s: not sl.anc_or_self("10.2", s.num))


def summary(spec, r):
    out = []
    r.anchors = False
    marks, no_ac, items = human_marks(spec), sections_without_ac(spec), open_items(spec)
    if marks:
        lis = []
        for num, idx, text in marks:
            if text.startswith("|"):
                text = " / ".join(c for c in sl.split_row(text) if c)
            text = re.sub(r"^(?:[-*+]|\d+[.)]|#+)\s+", "", text).replace(sl.HUMAN_MARK, "")
            lis.append(f'<li>{r.inline(text.strip())} <a class="go" href="#L{idx + 1}">{num} {esc(spec.sections[num].title)}</a></li>')
        out.append(f"<h3>感覚で決める部分（{len(marks)}）</h3><p class=\"note\">実際に遊んで、人間が良し悪しを判断します。</p><ul>{''.join(lis)}</ul>")
    if no_ac:
        lis = "".join(f'<li><a href="#s{s.num}">{s.num} {esc(s.title)}</a></li>' for s in no_ac)
        out.append(f"<h3>受け入れ条件のない節（{len(no_ac)}）</h3><p class=\"note\">自動テストの対象にならず、マイルストーンごとに人間が確認します。</p><ul class=\"cols\">{lis}</ul>")
    if items:
        body = "".join(f'<h4><a href="#s{s.num}">{s.num} {esc(s.title)}</a></h4>{r.blocks(r.rows(spec.own_lines(s)))}' for s in items)
        out.append(f"<h3>未決事項</h3>{body}")
    r.anchors = True
    if not out:
        return ""
    return f'<section class="review" id="review"><h2>確認してほしいこと</h2>{"".join(out)}</section>'


# ---------------------------------------------------------------- ページ

CSS = """
:root{--bg:#fbfbf9;--fg:#24292b;--sub:#62696c;--line:#dcdfdc;--card:#fff;--accent:#0b6b62;--soft:#e6f1ef;--warn:#8a4b00;--warnbg:#fff3df;--bad:#a52020}
@media(prefers-color-scheme:dark){:root{--bg:#171a1b;--fg:#e2e5e4;--sub:#9da5a6;--line:#363c3d;--card:#1f2324;--accent:#6cc9bd;--soft:#1e3734;--warn:#f0bd72;--warnbg:#3a2c16;--bad:#f39a9a}}
*{box-sizing:border-box}html{scroll-padding-top:1rem}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.8 system-ui,"Hiragino Sans","Noto Sans CJK JP","Noto Sans JP","Yu Gothic UI",Meiryo,sans-serif;overflow-wrap:anywhere}
.page{display:grid;grid-template-columns:16rem minmax(0,1fr);gap:3rem;max-width:76rem;margin:auto;padding:2rem 1.5rem 5rem}
nav{position:sticky;top:1rem;align-self:start;max-height:calc(100vh - 2rem);overflow:auto;font-size:.85rem;line-height:1.5}
nav ul{list-style:none;margin:0;padding:0}nav ul ul{padding-left:1rem}nav a{display:block;padding:.2rem 0;color:var(--sub);text-decoration:none}nav a:hover{color:var(--accent)}
nav>details>ul>li>a{color:var(--fg);font-weight:600;margin-top:.4rem}nav summary{cursor:pointer;font-weight:600}
a{color:var(--accent);text-underline-offset:.2em}
h1{font-size:1.8rem;line-height:1.4;margin:0}h2{font-size:1.45rem;margin:3.5rem 0 1rem;padding-bottom:.3rem;border-bottom:1px solid var(--line)}h3{font-size:1.15rem;margin:2.2rem 0 .6rem}h4{font-size:1rem;margin:1.6rem 0 .4rem}
.num{color:var(--accent);margin-right:.25rem}p{margin:.6rem 0}ul,ol{padding-left:1.5rem;margin:.6rem 0}
.meta,.note,figcaption,footer{color:var(--sub);font-size:.85rem}.note{margin:0}
.review{background:var(--card);border:1px solid var(--line);border-radius:8px;padding:1.2rem 1.5rem;margin:1.5rem 0}.review h2{margin:0;border:0;padding:0}.review h3{margin-top:1.4rem}
.cols{columns:18rem}.go{font-size:.8rem;margin-left:.4rem}
.errors{border:1px solid var(--bad);border-radius:8px;padding:.8rem 1.2rem;margin:1.5rem 0}.errors summary{color:var(--bad);font-weight:600;cursor:pointer}
.scroll{overflow-x:auto;margin:.8rem 0}table{border-collapse:collapse;font-size:.92rem;line-height:1.6}th,td{border-bottom:1px solid var(--line);padding:.45rem .8rem;text-align:left;vertical-align:top;min-width:5rem}th{color:var(--sub);font-weight:600;white-space:nowrap}
.param{background:var(--soft);border-radius:4px;padding:.05rem .35rem;text-decoration:none;font-weight:600}.param small{font-weight:400;font-size:.7rem;margin-left:.35rem;opacity:.8}
.human,.tag{font-size:.75rem;border-radius:4px;padding:.1rem .4rem;font-weight:600;white-space:nowrap}.human{background:var(--warnbg);color:var(--warn)}.tag{border:1px solid var(--line);color:var(--sub);margin-left:.6rem;vertical-align:middle}summary .human{margin-left:.5rem}
.broken{color:var(--bad);text-decoration:underline wavy}
.ac{border:1px solid var(--line);border-radius:6px;background:var(--card);margin:.4rem 0}.ac summary{cursor:pointer;padding:.45rem .9rem}.acid{color:var(--sub);font-size:.8rem;margin-right:.4rem}
.ac dl{display:grid;grid-template-columns:3rem minmax(0,1fr);gap:.3rem .8rem;margin:0;padding:.4rem .9rem .9rem 1.9rem}.ac dt{color:var(--sub);font-size:.85rem}.ac dd{margin:0}
.deleted{opacity:.55;text-decoration:line-through}
:target{outline:2px solid var(--accent);outline-offset:4px;border-radius:4px}span:target{padding:0 .15rem}
pre{overflow:auto;background:var(--card);border:1px solid var(--line);padding:.8rem 1rem;border-radius:6px;line-height:1.5}code{font-family:ui-monospace,Consolas,monospace;font-size:.9em}
blockquote{margin:.8rem 0;padding-left:1rem;border-left:1px solid var(--line);color:var(--sub)}img{max-width:100%}
button{font:inherit;font-size:.85rem;color:var(--accent);background:none;border:1px solid var(--line);border-radius:6px;padding:.25rem .8rem;cursor:pointer}
figure{margin:1rem 0}svg{display:block;font-family:inherit;font-size:12px}svg text{fill:var(--fg)}svg .name{font-size:13px;font-weight:600}
.node rect{fill:var(--card);stroke:var(--sub)}.node.end rect{fill:var(--soft);stroke:var(--accent)}
.fwd,.back{fill:none;stroke:var(--accent);stroke-width:1.5;marker-end:url(#arrow)}.back{stroke:var(--sub);stroke-width:1;stroke-dasharray:4 3;marker-end:url(#arrow-back)}.arrow{fill:var(--accent)}.arrow-back{fill:var(--sub)}
footer{margin-top:4rem;border-top:1px solid var(--line);padding-top:1rem}
@media(max-width:56rem){.page{display:block;padding:1.2rem 1rem 4rem}nav{position:static;max-height:none;margin-bottom:1.5rem}}
@media print{nav,button{display:none}.page{display:block}}
"""

JS = """
const acs=[...document.querySelectorAll('details.ac')],btn=document.getElementById('toggle');
if(btn)btn.onclick=()=>{const o=acs.some(d=>!d.open);acs.forEach(d=>d.open=o);btn.textContent=o?'受け入れ条件をすべて閉じる':'受け入れ条件をすべて開く'};
function reveal(){const t=document.getElementById(decodeURIComponent(location.hash.slice(1)));if(!t)return;const d=t.closest('details');if(d){d.open=true;t.scrollIntoView()}}
addEventListener('hashchange',reveal);reveal();
addEventListener('beforeprint',()=>acs.forEach(d=>d.open=true));
if(matchMedia('(max-width:56rem)').matches)document.querySelector('nav details').open=false;
"""


def toc(spec, has_review):
    def items(nums):
        lis = []
        for num in nums:
            s = spec.sections[num]
            sub = items(s.children) if s.children else ""
            lis.append(f'<li><a href="#s{num}">{num} {esc(s.title)}</a>{sub}</li>')
        return f"<ul>{''.join(lis)}</ul>"

    top = '<ul><li><a href="#review">確認してほしいこと</a></li></ul>' if has_review else ""
    return f"<nav><details open><summary>目次</summary>{top}{items([n for n in spec.sections if '.' not in n])}</details></nav>"


def render(text, now=None):
    """仕様書の Markdown から HTML 全体を作る。(HTML, 解析した仕様書, Lint) を返す。"""
    lint = sl.Lint()
    spec = sl.Spec(text, sl.SPEC_PATH, lint)
    sl.check_spec(spec, lint)
    r = Renderer(spec)
    first = min((s.idx for s in spec.sections.values()), default=len(spec.lines))

    title, version, preamble = "仕様書", "版の記載なし", []
    for i, line in enumerate(spec.lines[:first]):
        m = sl.HEADING_RE.match(line)
        if m and len(m.group(1)) == 1 and title == "仕様書":
            title = m.group(2)
        elif line.startswith("版:"):
            version = line.strip()
        else:
            preamble.append((i, line))
    pre = r.blocks(preamble)
    if pre:
        pre = f'<details class="meta"><summary>この仕様書の扱い</summary>{pre}</details>'

    # 5.1 の本文の直前に図を入れる
    s51 = spec.sections.get("5.1")
    cut = s51.idx + 1 if s51 and not s51.deleted else len(spec.lines)
    fig = diagram(transitions(spec)) if s51 and not s51.deleted else ""
    body = r.blocks(r.rows(range(first, cut))) + fig + r.blocks(r.rows(range(cut, len(spec.lines))))

    errors = ""
    if lint.errors:
        errors = (f'<details class="errors"><summary>書式の誤りが {len(lint.errors)} 件あります（表示が崩れている可能性があります）</summary>'
                  f"<ul>{''.join(f'<li>{esc(e)}</li>' for e in lint.errors)}</ul></details>")
    review = summary(spec, r)
    toggle = '<button type="button" id="toggle">受け入れ条件をすべて開く</button>' if spec.acs else ""
    now = now or datetime.datetime.now()
    page = f"""<!DOCTYPE html>
<html lang="ja"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{esc(title)}</title><style>{CSS}</style></head>
<body><div class="page">{toc(spec, bool(review))}<main>
<h1>{esc(title)}</h1><p class="meta">{esc(version)}</p>{pre}{errors}{review}{toggle}
{body}
<footer>docs/spec.md から {now:%Y-%m-%d %H:%M} に作成した閲覧用のページです。仕様の正は docs/spec.md です。</footer>
</main></div><script>{JS}</script></body></html>
"""
    return page, spec, lint


def run(argv=None):
    ap = argparse.ArgumentParser(description="仕様書を、人間が読みやすい HTML に変換する")
    ap.add_argument("--out", default=None, help=f"出力先（既定: {OUT_PATH}）")
    ap.add_argument("--open", action="store_true", help="作成した HTML をブラウザで開く")
    ap.add_argument("--root", default=None, help="リポジトリのルート（既定: このスクリプトのあるリポジトリ）")
    args = ap.parse_args(argv)
    root = Path(args.root) if args.root else Path(__file__).resolve().parent.parent
    src = root / sl.SPEC_PATH
    if not src.exists():
        print(f"仕様書がない: {src}", file=sys.stderr)
        return 2
    out = Path(args.out) if args.out else root / OUT_PATH
    if out.resolve() == src.resolve():
        print("出力先に仕様書そのものは指定できない", file=sys.stderr)
        return 2
    page, spec, lint = render(src.read_text(encoding="utf-8"))
    out.write_text(page, encoding="utf-8")
    print(f"作成した: {out}")
    print(f"【人間判断】 {len(human_marks(spec))} 件、受け入れ条件のない節 {len(sections_without_ac(spec))} 件、"
          f"未決事項のある節 {len(open_items(spec))} 件")
    if lint.errors:
        print(f"注意: 書式の誤りが {len(lint.errors)} 件ある。python3 scripts/spec-lint.py --spec で確かめる", file=sys.stderr)
    if args.open:
        webbrowser.open(out.resolve().as_uri())
    return 0


if __name__ == "__main__":
    sys.exit(run())
