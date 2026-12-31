#!/usr/bin/env python3
"""仕様書（docs/spec.md）と、仕様書を参照するファイルとの整合性を機械的に検査する。

使い方:
  python3 scripts/spec-lint.py                         # 仕様書の書式（--spec と同じ）
  python3 scripts/spec-lint.py --diff main             # main からの仕様書の変更が CR の手続きに沿っているか
  python3 scripts/spec-lint.py --trace                 # 参照・割り当て・受け入れ条件とテスト結果・パラメータの照合
  python3 scripts/spec-lint.py --trace --milestone M3  # M3 を「確認待ち」とみなして検査する（G3 の PR を出す前の自己点検）
  python3 scripts/spec-lint.py --human-list M3         # M3 で人間の確認に必ず載せるものの一覧（Markdown）
  python3 scripts/spec-lint.py --hook                  # Stop フック用。フェーズとブランチに応じて上の検査を選ぶ
  python3 scripts/spec-lint.py --hook --tests-skipped  # CI 用。文書だけの変更でテストを省いたとき（--trace でも使える）

終了コード: 0 = エラーなし（警告はあってもよい）、1 = エラーあり、2 = 使い方の誤り

検査の内容（詳しくは docs/PROCESS.md の「仕様と実装の整合性」）:
  --spec   必須の節、版の行、見出しと節番号、空の節、受け入れ条件（AC）とパラメータ（P）の書式と重複、
           操作表（3.1）の空欄と割り当ての重複、画面遷移表（5.1）のたどり着けない画面と抜け出せない画面、
           2〜7 章で【人間判断】の印のない、あいまいな語
  --diff   節番号・AC・P が消えていない、変わった節がすべて CR の「変更 k（spec x.x）」に含まれる、
           CR の変更前・変更後の引用が、それぞれ base とこのブランチの仕様書の記述と一致する、版の上げ方
  --tests-skipped  テストの結果報告を読まない。代わりに、AC の ID が実装かテストに書かれていれば、テストがあるとみなす
           （文書だけの変更では、テストの結果は前回から変わらないため）
  --trace  spec x.x・AC・P の参照先がある（実装・テスト・docs）、すべての節がマイルストーンに割り当てられている、
           確認待ち・完了のマイルストーンの AC が、テストの結果報告（TEST_REPORT）で通っているか人間の確認項目にある、
           パラメータが PARAMS_FILE の値と一致する、確認待ちの試験項目書が人間の確認に必要なものを載せている

ID の書式:
  AC-4.2-01  受け入れ条件。節 4.2 の 01 番。テスト名では AC_4_2_01 と書いてもよい
  P-001      パラメータ。テストや実装では P_001 と書いてもよい
  I-01       仕様の解釈。試験項目書の「仕様の解釈」の表に書く
"""
import argparse
import glob
import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

SPEC_PATH = "docs/spec.md"
MILESTONES_PATH = "docs/milestones.md"
PLANS_DIR = "docs/test-plans"
CHANGES_DIR = "docs/changes"
ENV_PATH = ".claude/project.env"

REQUIRED_SECTIONS = [
    "1", "1.1", "1.2", "1.3", "1.4", "2", "2.1", "2.2", "3", "3.1", "4", "5", "5.1", "5.2",
    "6", "7", "7.1", "7.2", "7.3", "7.4", "8", "9", "10", "10.1", "10.2",
]
BEHAVIOR_CHAPTERS = {"2", "3", "4", "5", "6", "7"}  # 振る舞いを書く章。AC と【人間判断】の対象
HUMAN_MARK = "【人間判断】"
VAGUE_WORDS = [
    "気持ちよ", "気持ち良", "心地よ", "心地良", "爽快", "適度", "適切", "ほどよ", "程よ", "いい感じ", "良い感じ",
    "すばやく", "素早く", "なめらか", "滑らか", "自然な", "直感的", "わかりやす", "分かりやす", "楽しい", "面白",
    "快適", "十分な", "ある程度", "それなりに", "違和感",
]
START_NODE, END_NODE = "（起動）", "（終了）"
PARAM_HEADER = ["ID", "名前", "初期値", "単位", "備考"]
CONTROL_HEADER = ["場面", "操作", "キーボード", "ゲームパッド", "結果"]
TRANSITION_HEADER = ["遷移元", "操作・条件", "遷移先"]
CR_STATES = {"提案中", "承認", "却下"}
# フェーズは番号ではなく名前で判定する（テンプレートの改修で番号が変わることがあるため）
PHASES = ["仕様策定", "UIデザイン", "技術選定", "GitHub機能選定", "計画", "実装ループ", "完了"]
PHASE_PLAN, PHASE_LOOP = PHASES.index("計画"), PHASES.index("実装ループ")
OPEN_STATES = {"未着手", "実装中", "修正中"}
DONE_STATES = {"確認待ち", "完了"}
# 実装・テストの参照を探すときに読まないもの
CODE_EXCLUDE_PREFIXES = ("docs/", "templates/", ".claude/", "scripts/", ".github/", "prototypes/")
CODE_EXCLUDE_SUFFIXES = (".md", ".tsv")

NUM = r"\d+(?:\.\d+)*"
HEADING_RE = re.compile(r"^(#{1,6})\s+(.*?)\s*$")
NUM_TITLE_RE = re.compile(rf"^({NUM})\.?(?:[\s　]+(.*))?$")
VERSION_RE = re.compile(r"^版:\s*(\d+)\.(\d+)（(?:(未承認)|承認:\s*(\d{4}-\d{2}-\d{2}))）\s*$")
AC_DEF_RE = re.compile(rf"^[-*]\s+AC-({NUM})-(\d{{2}})(?:[\s　]+(.*))?$")
AC_FIELD_RE = re.compile(r"^\s+[-*]\s*(前提|操作|結果)\s*[:：]\s*(.*)$")
# テスト名では、言語の習慣に合わせて小文字でも書ける（ac_4_2_01_...）
AC_REF_RE = re.compile(r"(?<![A-Za-z0-9])(?:AC|ac)[-_](\d+(?:[._]\d+)*)[-_](\d{2})(?!\d)")
P_REF_RE = re.compile(r"(?<![A-Za-z0-9])P[-_](\d{3})(?!\d)")
I_REF_RE = re.compile(r"(?<![A-Za-z0-9])I-(\d{2})(?!\d)")
SPEC_REF_RE = re.compile(rf"(?<![A-Za-z0-9])spec\s*({NUM})", re.I)
DELETED_RE = re.compile(r"[（(]\s*CR-\d{3}\s*で削除\s*[）)]")
CR_FILE_RE = re.compile(r"^docs/changes/CR-\d{3}[^/]*\.md$")


# ---------------------------------------------------------------- 共通

class Lint:
    def __init__(self):
        self.errors = []
        self.warnings = []

    def error(self, path, line, msg):
        self.errors.append(_fmt(path, line, msg))

    def warn(self, path, line, msg):
        self.warnings.append(_fmt(path, line, msg))


def _fmt(path, line, msg):
    return f"{path}:{line}: {msg}" if line else f"{path}: {msg}"


def strip_comments(text):
    """HTML コメントを取り除く。行番号がずれないよう、コメント中の改行は残す。"""
    return re.sub(r"<!--.*?-->", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)


def norm(s):
    """照合用に、空白をすべて取り除く。"""
    return re.sub(r"\s+", "", s)


def ac_id(sec, nn):
    return f"AC-{sec.replace('_', '.')}-{nn}"


def anc_or_self(a, b):
    """節 a が節 b 自身か、その祖先か。"""
    return b == a or b.startswith(a + ".")


def split_row(line):
    s = line.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|"):
        s = s[:-1]
    return [c.strip() for c in s.split("|")]


def is_separator(cells):
    return bool(cells) and all(re.fullmatch(r":?-{2,}:?", c) for c in cells)


def git(root, *args):
    try:
        p = subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True)
    except FileNotFoundError:
        return 1, ""
    return p.returncode, p.stdout


def load_env(root):
    """project.env の KEY=VALUE を読む（bash で評価はしない）。"""
    env = {}
    path = Path(root) / ENV_PATH
    if not path.exists():
        return env
    for line in path.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^\s*([A-Z_][A-Z0-9_]*)=(.*)$", line)
        if not m:
            continue
        v = m.group(2).strip()
        if len(v) >= 2 and v[0] == v[-1] and v[0] in "\"'":
            v = v[1:-1]
        else:
            v = re.sub(r"\s+#.*$", "", v)
        env[m.group(1)] = v
    return env


# ---------------------------------------------------------------- 仕様書

class Section:
    def __init__(self, num, title, level, idx):
        self.num, self.title, self.level, self.idx = num, title, level, idx
        self.deleted = bool(DELETED_RE.search(title))
        self.own_end = self.end = idx + 1
        self.children = []

    @property
    def chapter(self):
        return self.num.split(".")[0]

    @property
    def line(self):
        return self.idx + 1


class AC:
    def __init__(self, id_, sec, title, idx, deleted):
        self.id, self.sec, self.title, self.idx, self.deleted = id_, sec, title, idx, deleted
        self.fields = {}


class Param:
    def __init__(self, id_, sec, name, value, unit, idx, deleted):
        self.id, self.sec, self.name, self.value, self.unit = id_, sec, name, value, unit
        self.idx, self.deleted = idx, deleted


class Spec:
    """仕様書を読み、節・版・AC・パラメータ・表・【人間判断】の行を取り出す。書式の誤りは lint に記録する。"""

    def __init__(self, text, path, lint):
        self.path = path
        self.lines = strip_comments(text).split("\n")
        self.sections = {}
        self.version = None  # (major, minor)
        self.approved = False
        self.acs = {}
        self.params = {}
        self.tables = []  # (section_num, header, rows[(idx, cells)], header_idx)
        self.human_marks = []  # (section_num, idx, text)
        self._parse(lint)

    # 節の本文の行（子の節を含まない）
    def own_lines(self, sec):
        return range(sec.idx + 1, sec.own_end)

    def subtree_text(self, sec):
        return "\n".join(self.lines[sec.idx:sec.end])

    def own_text(self, sec):
        return "\n".join([sec.title] + [self.lines[i] for i in self.own_lines(sec)])

    def section_of(self, num):
        return self.sections.get(num)

    def exists(self, num):
        return num in self.sections

    def is_deleted(self, num):
        """節 num かその祖先が削除されているか。"""
        parts = num.split(".")
        return any(
            (s := self.sections.get(".".join(parts[:k]))) is not None and s.deleted
            for k in range(1, len(parts) + 1)
        )

    def _parse(self, lint):
        p = self.path
        heads = []
        in_fence = False
        for i, line in enumerate(self.lines):
            if re.match(r"^\s*(`{3,}|~{3,})", line):
                in_fence = not in_fence
                continue
            if in_fence:
                continue
            m = HEADING_RE.match(line)
            if not m:
                continue
            level = len(m.group(1))
            if level == 1:
                heads.append((i, None))
                continue
            nm = NUM_TITLE_RE.match(m.group(2))
            if not nm:
                lint.error(p, i + 1, f"節番号のない見出し: {line.strip()}")
                heads.append((i, None))
                continue
            num, title = nm.group(1), (nm.group(2) or "").strip()
            if level != num.count(".") + 2:
                lint.error(p, i + 1, f"見出しの深さと節番号が合わない（## は 1、### は 1.1、#### は 1.1.1）: {line.strip()}")
            if num in self.sections:
                lint.error(p, i + 1, f"節番号 {num} が重複している")
                heads.append((i, None))
                continue
            sec = Section(num, title, level, i)
            parent = num.rsplit(".", 1)[0] if "." in num else None
            if parent:
                if parent in self.sections:
                    self.sections[parent].children.append(num)
                else:
                    lint.error(p, i + 1, f"節 {num} の親の節 {parent} がない")
            self.sections[num] = sec
            heads.append((i, sec))

        # 本文の範囲
        for k, (i, sec) in enumerate(heads):
            if sec is None:
                continue
            sec.own_end = heads[k + 1][0] if k + 1 < len(heads) else len(self.lines)
            sec.end = len(self.lines)
            for j, other in heads[k + 1:]:
                if other is not None and other.level <= sec.level:
                    sec.end = j
                    break
                if other is None and j > i:  # 番号のない見出しでも区切る
                    lvl = len(HEADING_RE.match(self.lines[j]).group(1))
                    if lvl <= sec.level:
                        sec.end = j
                        break

        # 版
        first_sec = min((s.idx for s in self.sections.values()), default=len(self.lines))
        for i in range(min(first_sec, len(self.lines))):
            if self.lines[i].startswith("版:"):
                m = VERSION_RE.match(self.lines[i].strip())
                if not m:
                    lint.error(p, i + 1, "版の行の書式が違う（例: 版: 0.1（未承認） / 版: 1.0（承認: 2027-01-05））")
                else:
                    self.version = (int(m.group(1)), int(m.group(2)))
                    self.approved = m.group(4) is not None
                    if self.approved and self.version[0] < 1:
                        lint.error(p, i + 1, "承認済みの版は 1.0 以上にする")
                    if not self.approved and self.version[0] >= 1:
                        lint.error(p, i + 1, "未承認の版は 0.x にする")
                break
        else:
            lint.error(p, 0, "版の行（版: 0.1（未承認））がない")

        # 本文: 表・AC・【人間判断】
        for sec in self.sections.values():
            self._parse_body(sec, lint)

    def _parse_body(self, sec, lint):
        p = self.path
        idxs = list(self.own_lines(sec))
        k = 0
        while k < len(idxs):
            i = idxs[k]
            line = self.lines[i]
            if HUMAN_MARK in line:
                self.human_marks.append((sec.num, i, line.strip()))
            if line.strip().startswith("|"):
                block = []
                while k < len(idxs) and self.lines[idxs[k]].strip().startswith("|"):
                    block.append((idxs[k], split_row(self.lines[idxs[k]])))
                    k += 1
                self._table(sec, block, lint)
                continue
            m = AC_DEF_RE.match(line)
            if m:
                k = self._ac(sec, m, idxs, k, lint)
                continue
            if re.match(r"^\s*[-*]\s+AC[-_]", line):
                lint.error(p, i + 1, "受け入れ条件の書式が違う（例: - AC-4.2-01　ジャンプの高さ）。字下げせず、番号は 2 桁にする")
            k += 1

    def _ac(self, sec, m, idxs, k, lint):
        p = self.path
        i = idxs[k]
        id_ = ac_id(m.group(1), m.group(2))
        title = (m.group(3) or "").strip()
        ac = AC(id_, sec.num, title, i, bool(DELETED_RE.search(title)))
        k += 1
        while k < len(idxs):
            line = self.lines[idxs[k]]
            if not line.strip():
                k += 1
                continue
            if not line[:1].isspace():
                break
            fm = AC_FIELD_RE.match(line)
            if fm:
                if fm.group(1) in ac.fields:
                    lint.error(p, idxs[k] + 1, f"{id_} の「{fm.group(1)}」が 2 つある")
                ac.fields[fm.group(1)] = fm.group(2).strip()
                last = fm.group(1)
            elif ac.fields:
                # 字下げした続きの行は、直前の欄の続きとする
                ac.fields[last] = (ac.fields[last] + "\n" + line.strip()).strip()
            if HUMAN_MARK in line:
                self.human_marks.append((sec.num, idxs[k], line.strip()))
            k += 1
        if m.group(1) != sec.num:
            lint.error(p, i + 1, f"{id_} は節 {sec.num} に書かれている。ID の節番号を {sec.num} にする")
        if id_ in self.acs:
            lint.error(p, i + 1, f"{id_} が重複している（{self.acs[id_].idx + 1} 行目）")
            return k
        if not ac.deleted:
            if not title:
                lint.error(p, i + 1, f"{id_} に題名がない")
            for f in ("前提", "操作", "結果"):
                if not ac.fields.get(f):
                    lint.error(p, i + 1, f"{id_} に「{f}」がない（字下げした - {f}: … の行で書く）")
        self.acs[id_] = ac
        return k

    def _table(self, sec, block, lint):
        p = self.path
        header_idx, header = block[0]
        rows = block[1:]
        if rows and is_separator(rows[0][1]):
            rows = rows[1:]
        self.tables.append((sec.num, header, rows, header_idx))
        if header == PARAM_HEADER:
            for i, cells in rows:
                if len(cells) != len(PARAM_HEADER):
                    lint.error(p, i + 1, f"パラメータ表の列の数が {len(PARAM_HEADER)} でない")
                    continue
                pid, name, value, unit, note = cells
                if not re.fullmatch(r"P-\d{3}", pid):
                    lint.error(p, i + 1, f"パラメータの ID の書式が違う（P-001 の形）: {pid}")
                    continue
                deleted = bool(DELETED_RE.search(name) or DELETED_RE.search(note))
                if pid in self.params:
                    lint.error(p, i + 1, f"{pid} が重複している（{self.params[pid].idx + 1} 行目）")
                    continue
                if not deleted:
                    if not name or not value or not unit:
                        lint.error(p, i + 1, f"{pid} の名前・初期値・単位に空欄がある（単位がなければ - と書く）")
                    elif re.search(r"\s|[〜~～、,]", value):
                        lint.error(p, i + 1, f"{pid} の初期値は 1 つの値にする（範囲や複数の値は、パラメータを分ける）: {value}")
                self.params[pid] = Param(pid, sec.num, name, value, unit, i, deleted)
        elif header and header[0] == "ID" and any(re.match(r"P-\d", c[0]) for _, c in rows if c):
            lint.error(p, header_idx + 1, "パラメータ表の見出しは | ID | 名前 | 初期値 | 単位 | 備考 | にする")


def check_spec(spec, lint):
    p = spec.path
    for num in REQUIRED_SECTIONS:
        if num not in spec.sections:
            lint.error(p, 0, f"必須の節 {num} がない（テンプレートの節は消さない。不要なら本文に「なし」と書く）")

    for sec in spec.sections.values():
        if sec.deleted or sec.children:
            continue
        if not any(spec.lines[i].strip() for i in spec.own_lines(sec)):
            lint.error(p, sec.line, f"節 {sec.num} {sec.title} が空（書くことがなければ「なし」と書く）")

    for ac in spec.acs.values():
        if spec.sections[ac.sec].chapter not in BEHAVIOR_CHAPTERS:
            lint.warn(p, ac.idx + 1, f"{ac.id}: 受け入れ条件は 2〜7 章に書く")
        if spec.sections[ac.sec].deleted and not ac.deleted:
            lint.error(p, ac.idx + 1, f"{ac.id}: 削除した節の受け入れ条件は「（CR-nnn で削除）」にする")
        res = ac.fields.get("結果", "")
        rest = P_REF_RE.sub("", AC_REF_RE.sub("", SPEC_REF_RE.sub("", res)))
        if not ac.deleted and re.search(r"\d", rest):
            lint.warn(p, ac.idx + 1, f"{ac.id}: 結果に数値がある。調整対象の値ならパラメータ表に置き、P-nnn で参照する")

    # 仕様書の中の参照
    for i, line in enumerate(spec.lines):
        if AC_DEF_RE.match(line) or line.strip().startswith("| P-"):
            continue
        for m in SPEC_REF_RE.finditer(line):
            if not spec.exists(m.group(1)):
                lint.error(p, i + 1, f"spec {m.group(1)} という節はない")
        for m in AC_REF_RE.finditer(line):
            if ac_id(m.group(1), m.group(2)) not in spec.acs:
                lint.error(p, i + 1, f"{ac_id(m.group(1), m.group(2))} という受け入れ条件はない")
        for m in P_REF_RE.finditer(line):
            if f"P-{m.group(1)}" not in spec.params:
                lint.error(p, i + 1, f"P-{m.group(1)} というパラメータはない")

    _check_controls(spec, lint)
    _check_transitions(spec, lint)

    # あいまいな語と、4 章の数値
    for sec in spec.sections.values():
        if sec.chapter not in BEHAVIOR_CHAPTERS or spec.is_deleted(sec.num):
            continue
        for i in [sec.idx, *spec.own_lines(sec)]:
            line = spec.lines[i]
            if HUMAN_MARK in line:
                continue
            words = [w for w in VAGUE_WORDS if w in line]
            if words:
                lint.error(p, i + 1, f"あいまいな語（{'、'.join(words)}）がある。観察できる形に書き直すか、行に {HUMAN_MARK} を付ける")
            if sec.chapter == "4" and i != sec.idx and not line.strip().startswith("|") and not AC_FIELD_RE.match(line):
                rest = P_REF_RE.sub("", AC_REF_RE.sub("", SPEC_REF_RE.sub("", line)))
                if re.search(r"\d", rest) and not AC_DEF_RE.match(line):
                    lint.warn(p, i + 1, "4 章の本文に数値がある。調整対象の値ならパラメータ表に置き、P-nnn で参照する")


def _tables_in(spec, num, header):
    return [t for t in spec.tables if t[0] == num and t[1] == header]


def _check_controls(spec, lint):
    p = spec.path
    sec = spec.sections.get("3.1")
    if sec is None or sec.deleted:
        return
    tables = _tables_in(spec, "3.1", CONTROL_HEADER)
    if not tables:
        lint.error(p, sec.line, "3.1 に操作表（| 場面 | 操作 | キーボード | ゲームパッド | 結果 |）がない")
        return
    seen = {}
    for _, _, rows, _ in tables:
        for i, cells in rows:
            if len(cells) != len(CONTROL_HEADER):
                lint.error(p, i + 1, f"操作表の列の数が {len(CONTROL_HEADER)} でない")
                continue
            if any(not c for c in cells):
                lint.error(p, i + 1, "操作表に空欄がある（対応しない入力は - と書く）")
            scene = cells[0]
            for col, device in ((2, "キーボード"), (3, "ゲームパッド")):
                for key in cells[col].split("/"):
                    k = key.strip().casefold()
                    if not k or k == "-":
                        continue
                    dup = seen.get((scene, device, k))
                    if dup:
                        lint.error(p, i + 1, f"場面「{scene}」で {device} の {key.strip()} が重複している（{dup} 行目）")
                    else:
                        seen[(scene, device, k)] = i + 1


def _check_transitions(spec, lint):
    p = spec.path
    sec = spec.sections.get("5.1")
    if sec is None or sec.deleted:
        return
    tables = _tables_in(spec, "5.1", TRANSITION_HEADER)
    if not tables:
        lint.error(p, sec.line, "5.1 に画面遷移表（| 遷移元 | 操作・条件 | 遷移先 |）がない")
        return
    edges, first_line = {}, {}

    def node(s):
        return s.replace("(", "（").replace(")", "）").strip()

    for _, _, rows, _ in tables:
        for i, cells in rows:
            if len(cells) != len(TRANSITION_HEADER) or any(not c for c in cells):
                lint.error(p, i + 1, "画面遷移表の行は 3 列で、空欄にしない（条件がなければ - と書く）")
                continue
            a, b = node(cells[0]), node(cells[2])
            if b == START_NODE or a == END_NODE:
                lint.error(p, i + 1, f"{START_NODE} は遷移元に、{END_NODE} は遷移先にだけ書く")
                continue
            edges.setdefault(a, set()).add(b)
            for n in (a, b):
                first_line.setdefault(n, i + 1)
    if START_NODE not in edges:
        lint.error(p, sec.line, f"画面遷移表に遷移元が {START_NODE} の行がない")
        return
    screens = {n for n in first_line if n not in (START_NODE, END_NODE)}

    def reach(start):
        seen, todo = {start}, [start]
        while todo:
            for b in edges.get(todo.pop(), ()):
                if b not in seen:
                    seen.add(b)
                    todo.append(b)
        return seen

    from_start = reach(START_NODE)
    for s in sorted(screens):
        if s not in from_start:
            lint.error(p, first_line[s], f"画面「{s}」に {START_NODE} からたどり着けない")
        if not edges.get(s):
            lint.error(p, first_line[s], f"画面「{s}」から出る遷移がない（抜け出せない画面）")
        elif END_NODE in first_line and END_NODE not in reach(s):
            lint.warn(p, first_line[s], f"画面「{s}」から {END_NODE} にたどり着けない")


def load_spec(root, lint):
    path = Path(root) / SPEC_PATH
    if not path.exists():
        lint.error(SPEC_PATH, 0, "仕様書がない")
        return None
    return Spec(path.read_text(encoding="utf-8"), SPEC_PATH, lint)


# ---------------------------------------------------------------- --diff

class CR:
    def __init__(self, path, text):
        self.path = path
        self.status = None
        self.status_line = 0
        self.changes = []  # dict(num, line, before, after)
        lines = strip_comments(text).split("\n")
        cur, part = None, None
        for i, line in enumerate(lines):
            m = re.match(r"^-\s*状態\s*[:：]\s*(.*)$", line)
            if m and self.status is None:
                self.status, self.status_line = m.group(1).strip(), i + 1
                continue
            m = re.match(rf"^###\s*変更\s*\d+\s*[（(]\s*spec\s*({NUM})\s*[）)]", line)
            if m:
                cur = {"num": m.group(1), "line": i + 1, "before": None, "after": None}
                self.changes.append(cur)
                part = None
                continue
            if line.startswith("## ") or (line.startswith("### ") and not line.startswith("####")):
                cur, part = None, None
                continue
            m = re.match(r"^####\s*(変更前|変更後)", line)
            if m and cur is not None:
                part = "before" if m.group(1) == "変更前" else "after"
                cur[part] = ""
                continue
            if cur is not None and part and line.startswith(">"):
                cur[part] += re.sub(r"^>\s?", "", line) + "\n"


def changed_files(root, base):
    files = set()
    rc, out = git(root, "diff", "--name-only", base, "--")
    if rc == 0:
        files.update(out.split())
    rc, out = git(root, "ls-files", "-o", "--exclude-standard")
    if rc == 0:
        files.update(out.split())
    return files


def check_diff(root, base, lint):
    rc, mb = git(root, "merge-base", base, "HEAD")
    if rc != 0:
        lint.error("--diff", 0, f"{base} との分岐点が見つからない")
        return
    mb = mb.strip()
    rc, old_text = git(root, "show", f"{mb}:{SPEC_PATH}")
    if rc != 0:
        lint.warn("--diff", 0, f"{base} に仕様書がないため、変更の検査をしない")
        return
    old = Spec(old_text, f"{base}:{SPEC_PATH}", Lint())
    new = load_spec(root, Lint())
    if new is None:
        lint.error(SPEC_PATH, 0, "仕様書がない")
        return
    if not old.approved:
        return  # 承認前（/kickoff の途中）は、CR の手続きの対象外
    p = SPEC_PATH
    pr = phase_rank(load_milestones(root)[0])
    dialogue = pr is not None and pr < PHASE_LOOP  # 対話フェーズは、人間の承認を得て直接書き換えてよい（CR は不要）

    # 番号と ID が消えていない
    for num, osec in old.sections.items():
        nsec = new.sections.get(num)
        if nsec is None:
            lint.error(p, 0, f"節 {num} が消えている。削除するときは見出しを残して「（CR-nnn で削除）」と書く")
        elif osec.deleted and not nsec.deleted:
            lint.error(p, nsec.line, f"削除済みの節 {num} を復活させている。新しい番号で節を立てる")
    for kind, olds, news in (("受け入れ条件", old.acs, new.acs), ("パラメータ", old.params, new.params)):
        for id_, o in olds.items():
            n = news.get(id_)
            if n is None:
                lint.error(p, 0, f"{kind} {id_} が消えている。削除するときは行を残して「（CR-nnn で削除）」と書く")
            elif o.deleted and not n.deleted:
                lint.error(p, n.idx + 1, f"削除済みの {id_} を復活させている。新しい ID を使う")

    changed = [
        num for num, sec in new.sections.items()
        if num not in old.sections or norm(old.own_text(old.sections[num])) != norm(new.own_text(sec))
    ]

    crs = []
    for f in sorted(changed_files(root, mb)):
        if CR_FILE_RE.match(f) and (Path(root) / f).exists():
            crs.append(CR(f, (Path(root) / f).read_text(encoding="utf-8")))
    active = []
    for cr in crs:
        if cr.status not in CR_STATES:
            lint.error(cr.path, cr.status_line, "状態は 提案中 / 承認 / 却下 のどれか 1 つにする")
            continue
        if cr.status == "却下":
            continue
        active.append(cr)
        for ch in cr.changes:
            _check_change(cr, ch, old, new, lint)

    if changed and dialogue and not active:
        if old.version and new.version and not new.version > old.version:
            lint.warn(p, 0, "対話フェーズで仕様書を書き換えたら、人間の承認を得て版を上げる（例: 1.1（承認: YYYY-MM-DD））")
        return
    if changed and not active:
        lint.error(p, 0, f"仕様書が変わっている（spec {', '.join(changed)}）のに、このブランチに CR（{CHANGES_DIR}/CR-nnn-*.md）がない")
    elif changed:
        targets = [ch["num"] for cr in active for ch in cr.changes]
        for num in changed:
            if not any(anc_or_self(t, num) for t in targets):
                lint.error(p, new.sections[num].line, f"節 {num} が変わっているが、どの CR の変更にも含まれていない")

    if old.version and new.version:
        if new.version < old.version:
            lint.error(p, 0, "版が下がっている")
        if any(cr.status == "承認" for cr in active):
            if not (new.version > old.version and new.approved):
                lint.error(p, 0, "承認した CR がある。版を上げ、「（承認: YYYY-MM-DD）」にする")
        elif changed and new.version != old.version:
            lint.warn(p, 0, "版は CR の承認時（/after-approval）に上げる")


def _check_change(cr, ch, old, new, lint):
    num = ch["num"]
    for part in ("before", "after"):
        if ch[part] is None or not norm(ch[part]):
            lint.error(cr.path, ch["line"], f"変更（spec {num}）に「#### {'変更前' if part == 'before' else '変更後'}」の引用（> ）がない")
            return
    before, after = norm(ch["before"]), norm(ch["after"])
    osec, nsec = old.sections.get(num), new.sections.get(num)
    if before in ("（新設）", "(新設)"):
        if osec is not None:
            lint.error(cr.path, ch["line"], f"spec {num} は新設ではない（base にある）")
    elif osec is None:
        lint.error(cr.path, ch["line"], f"spec {num} は base の仕様書にない（新設なら変更前を「> （新設）」にする）")
    elif before not in norm(old.subtree_text(osec)):
        lint.error(cr.path, ch["line"], f"変更前の引用が、base の仕様書の spec {num} の記述と一致しない（言い換えず、そのまま写す）")
    if after in ("（削除）", "(削除)"):
        if nsec is None or not nsec.deleted:
            lint.error(cr.path, ch["line"], f"spec {num} を削除するなら、見出しを残して「（{Path(cr.path).stem[:6]} で削除）」と書く")
    elif nsec is None:
        lint.error(cr.path, ch["line"], f"spec {num} がこのブランチの仕様書にない")
    elif after not in norm(new.subtree_text(nsec)):
        lint.error(cr.path, ch["line"], f"変更後の引用が、このブランチの仕様書の spec {num} の記述と一致しない")


# ---------------------------------------------------------------- --trace

class Milestone:
    def __init__(self, id_, cell, state, line):
        self.id, self.state, self.line = id_, state, line
        self.targets = SPEC_REF_RE.findall(cell)
        self.explicit_acs = {ac_id(a, b) for a, b in AC_REF_RE.findall(cell)}


def load_milestones(root):
    path = Path(root) / MILESTONES_PATH
    if not path.exists():
        return None, []
    lines = strip_comments(path.read_text(encoding="utf-8")).split("\n")
    phase = None
    for line in lines:
        m = re.match(r"^-\s*フェーズ:\s*(\S+)", line)
        if m:
            phase = m.group(1)
            break
    ms, cols = [], None
    for i, line in enumerate(lines):
        if not line.strip().startswith("|"):
            cols = None
            continue
        cells = split_row(line)
        if cols is None:
            if "ID" in cells and "対象仕様" in cells and "状態" in cells:
                cols = {c: k for k, c in enumerate(cells)}
            continue
        if is_separator(cells) or len(cells) <= max(cols.values()):
            continue
        if re.fullmatch(r"M\d+", cells[cols["ID"]]):
            ms.append(Milestone(cells[cols["ID"]], cells[cols["対象仕様"]], cells[cols["状態"]], i + 1))
    return phase, ms


def phase_rank(phase):
    """フェーズの順位（PHASES の位置）。不明なら None。"""
    name = re.sub(r"^\d+-", "", phase or "")
    return PHASES.index(name) if name in PHASES else None


class Plan:
    """試験項目書から、人間の確認項目の見出し・感触の確認・仕様の解釈を取り出す。"""

    def __init__(self, path, text):
        self.path = path
        self.items = []  # (line, heading)
        self.feel = ""
        self.interpretations = []  # (I-ID, line)
        cur = None
        for i, line in enumerate(strip_comments(text).split("\n")):
            if line.startswith("## "):
                cur = line[3:].strip()
                continue
            if cur is None:
                continue
            if cur.startswith("人間が確認する項目") and re.match(r"^###\s*\d+[\s　]", line):
                self.items.append((i + 1, line))
            elif cur.startswith("感触の確認"):
                self.feel += line + "\n"
            elif cur.startswith("仕様の解釈") and line.strip().startswith("|"):
                cells = split_row(line)
                if cells and re.fullmatch(r"I-\d{2}", cells[0]):
                    self.interpretations.append((cells[0], i + 1))

    def heading_refs(self):
        specs, acs, ids = set(), set(), set()
        for _, h in self.items:
            specs.update(SPEC_REF_RE.findall(h))
            acs.update(ac_id(a, b) for a, b in AC_REF_RE.findall(h))
            ids.update(f"I-{x}" for x in I_REF_RE.findall(h))
        return specs, acs, ids


def load_plan(root, mid):
    path = Path(root) / PLANS_DIR / f"{mid}.md"
    if not path.exists():
        return None
    return Plan(f"{PLANS_DIR}/{mid}.md", path.read_text(encoding="utf-8"))


def load_report(root, env, lint):
    """TEST_REPORT（JUnit XML。空白区切りで複数、glob 可）から、AC ごとの結果を返す。未設定なら None。"""
    patterns = env.get("TEST_REPORT", "").split()
    if not patterns:
        return None
    files = sorted({f for pat in patterns for f in glob.glob(os.path.join(str(root), pat), recursive=True)})
    if not files:
        lint.error(ENV_PATH, 0, f"TEST_REPORT（{' '.join(patterns)}）のファイルがない。TEST_CMD が結果報告を書き出しているか確かめる")
        return {}
    rank = {"failed": 3, "passed": 2, "skipped": 1}
    result = {}
    for f in files:
        try:
            tree = ET.parse(f)
        except (ET.ParseError, OSError) as e:
            lint.error(os.path.relpath(f, root), 0, f"テストの結果報告を読めない: {e}")
            continue
        for tc in tree.iter("testcase"):
            name = f"{tc.get('classname', '')}.{tc.get('name', '')}"
            if tc.find("failure") is not None or tc.find("error") is not None:
                st = "failed"
            elif tc.find("skipped") is not None:
                st = "skipped"
            else:
                st = "passed"
            for a, b in AC_REF_RE.findall(name):
                id_ = ac_id(a, b)
                if rank[st] > rank.get(result.get(id_), 0):
                    result[id_] = st
    return result


def assumed_report(root, lint):
    """テストを省いたときに load_report の代わりに使う。ID が実装・テストにある AC を、通っているとみなす。"""
    lint.warn("--tests-skipped", 0, "テストを省いたため、受け入れ条件は ID が実装・テストに書かれているかだけを確かめた")
    result = {}
    for f in code_files(root):
        for a, b in AC_REF_RE.findall(read_text(Path(root) / f) or ""):
            result[ac_id(a, b)] = "passed"
    return result


def code_files(root):
    rc, out = git(root, "ls-files", "-co", "--exclude-standard")
    if rc == 0:
        files = out.split("\n")
    else:
        files = []
        for d, dirs, names in os.walk(root):
            dirs[:] = [x for x in dirs if x != ".git"]
            files += [os.path.relpath(os.path.join(d, n), root) for n in names]
    for f in files:
        f = f.replace(os.sep, "/")
        if not f or f.startswith(CODE_EXCLUDE_PREFIXES) or f.endswith(CODE_EXCLUDE_SUFFIXES):
            continue
        yield f


def read_text(path, limit=2_000_000):
    try:
        if path.stat().st_size > limit:
            return None
        data = path.read_bytes()
    except OSError:
        return None
    if b"\0" in data[:8192]:
        return None
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


def check_refs(root, spec, lint):
    """実装・テスト・docs の中の spec x.x・AC・P の参照先があるかを確かめる。"""
    docs = [MILESTONES_PATH]
    docs += sorted(f"{PLANS_DIR}/{p.name}" for p in (Path(root) / PLANS_DIR).glob("M*.md"))
    docs += sorted(f"{CHANGES_DIR}/{p.name}" for p in (Path(root) / CHANGES_DIR).glob("CR-*.md"))
    docs += sorted(f"docs/ui/{p.name}" for p in (Path(root) / "docs/ui").glob("*.md"))
    targets = [(f, "docs") for f in docs] + [(f, "code") for f in code_files(root)]
    for f, kind in targets:
        text = read_text(Path(root) / f)
        if text is None:
            continue
        if kind == "docs":
            text = strip_comments(text)
        report = lint.error if kind == "code" else lint.warn
        for i, line in enumerate(text.split("\n")):
            for m in SPEC_REF_RE.finditer(line):
                num = m.group(1)
                if not spec.exists(num):
                    if kind == "code" or not f.startswith(CHANGES_DIR):
                        lint.error(f, i + 1, f"spec {num} という節はない")
                elif spec.is_deleted(num):
                    report(f, i + 1, f"spec {num} は削除された節")
            for m in AC_REF_RE.finditer(line):
                id_ = ac_id(m.group(1), m.group(2))
                if id_ not in spec.acs:
                    if not f.startswith(CHANGES_DIR):
                        lint.error(f, i + 1, f"{id_} という受け入れ条件はない")
                elif spec.acs[id_].deleted:
                    report(f, i + 1, f"{id_} は削除された受け入れ条件")
            for m in P_REF_RE.finditer(line):
                id_ = f"P-{m.group(1)}"
                if id_ not in spec.params:
                    if not f.startswith(CHANGES_DIR):
                        lint.error(f, i + 1, f"{id_} というパラメータはない")
                elif spec.params[id_].deleted:
                    report(f, i + 1, f"{id_} は削除されたパラメータ")


def behavior_sections(spec):
    """振る舞いを書いた、削除されていない節（本文があるもの）。"""
    for sec in spec.sections.values():
        if sec.chapter in BEHAVIOR_CHAPTERS and not spec.is_deleted(sec.num):
            yield sec


def has_body(spec, sec):
    return any(spec.lines[i].strip() for i in spec.own_lines(sec))


def covering(ms, num, ac=None):
    """節 num（または AC）を扱うマイルストーン。AC を明示したマイルストーンがあれば、それだけを返す。"""
    if ac is not None:
        explicit = [m for m in ms if ac in m.explicit_acs]
        if explicit:
            return explicit
    return [m for m in ms if any(anc_or_self(t, num) for t in m.targets)]


def is_due(cov):
    return bool(cov) and all(m.state in DONE_STATES for m in cov)


def check_trace(root, spec, lint, focus=None, tests_skipped=False):
    env = load_env(root)
    phase, ms = load_milestones(root)
    pr = phase_rank(phase)
    check_refs(root, spec, lint)
    ids = {m.id for m in ms}
    if focus:
        if focus not in ids:
            lint.error(MILESTONES_PATH, 0, f"{focus} が一覧にない")
            return
        for m in ms:
            if m.id == focus:
                m.state = "確認待ち"
    for m in ms:
        if m.state not in OPEN_STATES | DONE_STATES:
            lint.error(MILESTONES_PATH, m.line, f"{m.id} の状態「{m.state}」は決められた値ではない")
        for a in m.explicit_acs:
            if a in spec.acs and not any(anc_or_self(t, spec.acs[a].sec) for t in m.targets):
                lint.warn(MILESTONES_PATH, m.line, f"{m.id} の {a} は、対象仕様の節に含まれていない")

    # 割り当て
    if ms and (pr is None or pr >= PHASE_PLAN):
        for sec in behavior_sections(spec):
            if sec.children:
                continue
            if not covering(ms, sec.num):
                lint.error(SPEC_PATH, sec.line, f"spec {sec.num} がどのマイルストーンにも割り当てられていない（{MILESTONES_PATH} の対象仕様）")

    if not ms:
        return
    report = assumed_report(root, lint) if tests_skipped else load_report(root, env, lint)

    # 受け入れ条件
    human_acs = _human_acs(root, ms)
    for ac in spec.acs.values():
        if ac.deleted or spec.is_deleted(ac.sec):
            continue
        st = (report or {}).get(ac.id)
        if st == "failed":
            lint.error(SPEC_PATH, ac.idx + 1, f"{ac.id} のテストが失敗している")
        if not is_due(covering(ms, ac.sec, ac.id)):
            continue
        if st == "passed" or ac.id in human_acs:
            continue
        where = "実装・テストに ID がない" if tests_skipped else "TEST_REPORT が未設定" if report is None else ("テストが skipped" if st == "skipped" else "テストの結果報告にない")
        lint.error(SPEC_PATH, ac.idx + 1, f"{ac.id} が確認されていない（{where}。人間の確認項目にもない）")

    # パラメータ
    _check_params(root, spec, ms, env, lint)

    # 確認待ちの試験項目書
    for m in ms:
        if m.state != "確認待ち":
            continue
        plan = load_plan(root, m.id)
        if plan is None:
            lint.error(f"{PLANS_DIR}/{m.id}.md", 0, f"{m.id} は確認待ちだが、試験項目書がない")
            continue
        _check_plan(spec, ms, m, plan, report, lint)


def _human_acs(root, ms):
    """確認待ち・完了のマイルストーンの試験項目書で、人間の確認項目の見出しにある AC。"""
    acs = set()
    for m in ms:
        if m.state in DONE_STATES and (plan := load_plan(root, m.id)) is not None:
            acs |= plan.heading_refs()[1]
    return acs


def _param_value_eq(spec_value, v):
    if isinstance(v, bool):
        return spec_value.lower() == str(v).lower()
    if isinstance(v, (int, float)):
        try:
            return float(spec_value) == float(v)
        except ValueError:
            return False
    return spec_value == str(v)


def _check_params(root, spec, ms, env, lint):
    live = {pid: p for pid, p in spec.params.items() if not p.deleted and not spec.is_deleted(p.sec)}
    due = [p for p in live.values() if is_due(covering(ms, p.sec))]
    pf = env.get("PARAMS_FILE", "")
    if not pf:
        if due:
            lint.error(ENV_PATH, 0, f"PARAMS_FILE が未設定のため、パラメータ（{', '.join(p.id for p in due)}）を照合できない")
        return
    path = Path(root) / pf
    if not path.exists():
        if live:
            lint.error(pf, 0, "PARAMS_FILE のファイルがない")
        return
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, OSError) as e:
        lint.error(pf, 0, f"JSON として読めない: {e}")
        return
    if not isinstance(data, dict):
        lint.error(pf, 0, '{"P-001": 4.0, ...} の形の JSON にする')
        return
    for k, v in data.items():
        if isinstance(v, dict) and "value" in v:
            v = v["value"]
        if k not in spec.params:
            lint.error(pf, 0, f"{k} は仕様書にないパラメータ")
        elif k not in live:
            lint.error(pf, 0, f"{k} は削除されたパラメータ")
        elif not _param_value_eq(live[k].value, v):
            lint.error(pf, 0, f"{k}（{live[k].name}）の値 {v!r} が、仕様書の初期値 {live[k].value} と違う（値の変更は CR を経る）")
    for p in due:
        if p.id not in data:
            lint.error(pf, 0, f"{p.id}（{p.name}）がない")


def human_list(spec, ms, m, report, plan):
    """マイルストーン m で、人間の確認に必ず載せるもの。"""
    in_scope = [s for s in behavior_sections(spec) if any(anc_or_self(t, s.num) for t in m.targets)]
    no_ac, marks, acs = [], [], []
    for sec in in_scope:
        if not has_body(spec, sec):
            continue
        if not any(a.sec == sec.num and not a.deleted for a in spec.acs.values()):
            no_ac.append(sec)
    scope_nums = {s.num for s in in_scope}
    for num, idx, text in spec.human_marks:
        if num in scope_nums:
            marks.append((num, idx, text))
    for ac in spec.acs.values():
        if ac.deleted or spec.is_deleted(ac.sec):
            continue
        if m in covering(ms, ac.sec, ac.id) and (report or {}).get(ac.id) != "passed":
            acs.append(ac)
    interp = plan.interpretations if plan else []
    return no_ac, marks, acs, interp


def _check_plan(spec, ms, m, plan, report, lint):
    no_ac, marks, acs, interp = human_list(spec, ms, m, report, plan)
    specs, ac_refs, i_refs = plan.heading_refs()
    feel_specs = set(SPEC_REF_RE.findall(plan.feel))

    def covered(num, pool):
        return any(anc_or_self(num, r) for r in pool)

    for sec in no_ac:
        if not covered(sec.num, specs):
            lint.error(plan.path, 0, f"spec {sec.num}（受け入れ条件のない節）を確認する項目がない。見出しに（spec {sec.num}）を書く")
    for num, idx, _ in marks:
        if not covered(num, specs | feel_specs):
            lint.error(plan.path, 0, f"spec {num} の {HUMAN_MARK}（仕様書 {idx + 1} 行目）が、確認項目にも「感触の確認」にもない")
    for ac in acs:
        if ac.id not in ac_refs:
            lint.error(plan.path, 0, f"{ac.id}（自動テストで確認されていない受け入れ条件）を確認する項目がない。見出しに {ac.id} を書く")
    for iid, line in interp:
        if iid not in i_refs:
            lint.error(plan.path, line, f"仕様の解釈 {iid} を確認する項目がない。見出しに {iid} を書く")


def print_human_list(root, spec, mid, lint):
    env = load_env(root)
    _, ms = load_milestones(root)
    m = next((x for x in ms if x.id == mid), None)
    if m is None:
        lint.error(MILESTONES_PATH, 0, f"{mid} が一覧にない")
        return
    report = load_report(root, env, lint)
    plan = load_plan(root, mid)
    no_ac, marks, acs, interp = human_list(spec, ms, m, report, plan)
    out = [f"## {mid} で人間の確認に必ず載せるもの（spec-lint --human-list）", ""]
    out.append("### 受け入れ条件のない節（確認項目にし、見出しに spec x.x を書く）")
    out += [f"- spec {s.num} {s.title}" for s in no_ac] or ["- なし"]
    out += ["", f"### {HUMAN_MARK} の記述（「感触の確認」に問いの形で載せるか、確認項目にする。spec x.x を書く）"]
    out += [f"- spec {num}: {text}" for num, _, text in marks] or ["- なし"]
    out += ["", "### 自動テストで確認されていない受け入れ条件（確認項目にし、見出しに AC の ID を書く）"]
    if report is None and acs:
        out.append("（TEST_REPORT が未設定のため、すべての受け入れ条件を載せている）")
    out += [f"- {a.id} {a.title}（{'テストが失敗' if (report or {}).get(a.id) == 'failed' else 'テストの結果報告にない'}）" for a in acs] or ["- なし"]
    out += ["", "### 仕様の解釈（確認項目にし、見出しに I-nn を書く）"]
    if plan is None:
        out.append("（試験項目書がまだないため、/next-milestone で控えた仕様の解釈をすべて載せる）")
    else:
        out += [f"- {iid}" for iid, _ in interp] or ["- なし"]
    print("\n".join(out))


# ---------------------------------------------------------------- 実行

def run(argv=None):
    ap = argparse.ArgumentParser(description="仕様書と、仕様書を参照するファイルの整合性を検査する")
    ap.add_argument("--spec", action="store_true", help="仕様書の書式を検査する（既定）")
    ap.add_argument("--diff", metavar="BASE", help="BASE からの仕様書の変更が CR の手続きに沿っているかを検査する")
    ap.add_argument("--trace", action="store_true", help="参照・割り当て・受け入れ条件・パラメータ・試験項目書を照合する")
    ap.add_argument("--milestone", metavar="M{n}", help="--trace で、このマイルストーンを確認待ちとみなす")
    ap.add_argument("--human-list", metavar="M{n}", help="人間の確認に必ず載せるものの一覧を出す")
    ap.add_argument("--hook", action="store_true", help="Stop フック用。フェーズとブランチに応じて検査を選ぶ")
    ap.add_argument("--tests-skipped", action="store_true",
                    help="CI がテストを省いたとき用。テストの結果報告を読まず、AC の ID が実装・テストにあるかだけを見る")
    ap.add_argument("--root", default=None, help="リポジトリのルート（既定: git のルートか、現在のフォルダ）")
    args = ap.parse_args(argv)

    root = args.root
    if root is None:
        rc, out = git(".", "rev-parse", "--show-toplevel")
        root = out.strip() if rc == 0 and out.strip() else "."
    root = Path(root)

    lint = Lint()
    if args.hook:
        phase, _ = load_milestones(root)
        pr = phase_rank(phase)
        if pr is None or pr == 0:
            return 0  # 仕様策定中は /kickoff が明示的に実行する
        spec = load_spec(root, lint)
        if spec is not None:
            check_spec(spec, lint)
            rc, branch = git(root, "branch", "--show-current")
            if branch.strip() not in ("", "main") and git(root, "rev-parse", "--verify", "-q", "main")[0] == 0:
                check_diff(root, "main", lint)
            if pr >= PHASE_PLAN:
                check_trace(root, spec, lint, tests_skipped=args.tests_skipped)
        return _finish(lint)

    spec = load_spec(root, lint)
    if spec is None:
        return _finish(lint)
    if args.human_list:
        print_human_list(root, spec, args.human_list, lint)
        return _finish(lint, quiet_ok=True)
    if args.spec or not (args.diff or args.trace):
        check_spec(spec, lint)
    if args.diff:
        check_diff(root, args.diff, lint)
    if args.trace or args.milestone:
        check_trace(root, spec, lint, focus=args.milestone, tests_skipped=args.tests_skipped)
    return _finish(lint)


def _finish(lint, quiet_ok=False):
    out = sys.stderr if quiet_ok else sys.stdout
    for e in lint.errors:
        print(f"エラー  {e}", file=out)
    for w in lint.warnings:
        print(f"警告    {w}", file=out)
    if lint.errors:
        print(f"spec-lint: エラー {len(lint.errors)} 件、警告 {len(lint.warnings)} 件", file=out)
        return 1
    if not quiet_ok:
        print(f"spec-lint: エラーなし（警告 {len(lint.warnings)} 件）", file=out)
    return 0


if __name__ == "__main__":
    sys.exit(run())
