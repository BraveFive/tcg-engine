#!/usr/bin/env python3
"""試験項目書（docs/test-plans/M{n}.md）から、結果を記入する Google Sheets の中身を作る。

使い方:
  # 貼り付け用の TSV（方式 B。人間が新しいスプレッドシートの A1 に貼り付ける）
  python3 scripts/test-plan-tsv.py docs/test-plans/M3.md              # → docs/test-plans/M3.tsv
  python3 scripts/test-plan-tsv.py docs/test-plans/M3.md --retest 2   # → docs/test-plans/M3-retest2.tsv

  # Claude がコネクタで作るシート用（方式 A）。書き込む値と書式設定のリクエストを JSON で標準出力に出す
  python3 scripts/test-plan-tsv.py docs/test-plans/M3.md --sheet-json 0
  python3 scripts/test-plan-tsv.py docs/test-plans/M3.md --retest 2 --sheet-json 102

貼り付け用（paste）とシート用（sheet）の違い:
  - paste: 人間が B3 に /approve か /revise を書く。K 列に PR コメントにそのまま貼れる文面が組み立てられる
  - sheet: 判定は PR へのコメントで行うため B3 は使わない。K 列には結果の行だけが組み立てられ、Claude がそれを読む
  どちらも、記入漏れなどがあると K 列は「※」で始まる注意書きになる。

列: A ID / B 確認する内容 / C 仕様 / D 前提 / E 操作 / F コマンド / G 期待結果 / H 結果 / I 理由 / K 報告の文面

行:
  操作は 1 手順を 1 行にする。番号・確認する内容・仕様・前提は項目の最初の行に、期待結果・結果・理由は最後の手順の行に入れる
  （上から順に操作し、最後の行で判定して記入する）。期待結果のある行を、結果を記入する行として扱うため、期待結果は空にできない。
  期待結果は 1 項目に 1 つに限る（期待結果の下に箇条書きがあればエラーにする。項目を分ける）。
  ただし --retest では、以前の書式で作った試験項目書も再試験できるように、エラーにせずセル内で改行する。

記入済みの色:
  - sheet: 結果を記入すると、番号・結果・理由のセルの色が変わる（条件付き書式）。× と - の理由は、書くまで未記入の色のまま残る
  - paste: 貼り付けでは条件付き書式を渡せないため、番号の前の四角の色を数式で変える（⬜ 未記入 / 🟩 ○ / 🟥 × / 🟦 - / ⚠ 読めない記号）

コマンド列:
  項目の中のコードブロック（```）の中身を、その手順の行の F 列に入れる。人間はセルを選んで Ctrl+C でコピーし、そのまま実行する。
  複数行のセルをコピーすると Sheets が前後に " を付けるため、コマンドは 1 手順につき 1 行に限る（2 行以上はエラーにする）。
  E 列では、コードブロックの直前の行の末尾に「（→ コマンド列）」を付ける。

TSV の決まり（このスクリプトを使えない場合に手で作るときも守る）:
  - Claude が書く文字列のセルは、すべて ="..." の数式にする（"01" が 1 に、"1/2" が日付に変わるのを防ぐ）
  - セルの中にタブと改行を入れない。操作は手順ごとに行を分ける。前提などをセル内で改行したいときは、数式の中で &CHAR(10)& でつなぐ
    （例: ="・タイトル画面にいる"&CHAR(10)&"・音量は 50"）
  - 人間が記入するセル（判定・指示・感触・結果・理由）は空にする
"""
import argparse
import json
import re
import sys
from pathlib import Path

FIRST_ITEM_ROW = 8  # 項目の 1 行目（7 行目が見出し）
COLUMNS = 11  # A〜K
COLUMN_WIDTHS = [50, 200, 80, 200, 240, 240, 240, 60, 240, 20, 360]  # ピクセル
COMMAND_COL = 5  # F（0 始まり）
COMMAND_NOTE = "（→ コマンド列）"

# 結果の記号（Sheets の REGEXMATCH に渡す）
OK_RE = "^[○oO〇]$"
NG_RE = "^[×xX✕]$"
SKIP_RE = "^[\\-ー－]$"
VALID_RE = "^[○oO〇×xX✕\\-ー－]$"


def text(s):
    """文字列を、Sheets がそのまま文字として表示する数式にする。

    s の中の改行は、セル内の改行（CHAR(10)）になる。TSV のセルに改行そのものは入れない。
    """
    lines = [re.sub(r"[\t\r]+", " ", l).strip() for l in s.split("\n")]
    lines = [l for l in lines if l]
    if not lines:
        return ""
    return "=" + "&CHAR(10)&".join('"' + l.replace('"', '""') + '"' for l in lines)


def step_line(line):
    """字下げされた箇条書きの 1 行を、セル内の 1 行にする。番号付きは番号を残し、それ以外は「・」を付ける。"""
    s = line.strip()
    m = re.match(r"^(\d+)[.)．]\s*(.*)$", s)
    if m:
        return f"{m.group(1)}. {m.group(2).strip()}"
    return "・" + re.sub(r"^[-*+・]\s*", "", s)


def section(lines, title_prefix):
    """`## {title_prefix}` で始まる節の本文の行を返す。"""
    out, inside = [], False
    for line in lines:
        if line.startswith("## "):
            inside = line[3:].startswith(title_prefix)
            continue
        if inside:
            out.append(line)
    return out


def strip_comments(lines):
    joined = re.sub(r"<!--.*?-->", "", "\n".join(lines), flags=re.S)
    return joined.split("\n")


def parse_items(lines, allow_many_results=False):
    """「人間が確認する項目」の各項目を {id, title, spec, 前提, 手順, 期待結果} で返す。

    手順は {text, コマンド} の一覧で、必ず 1 つ以上ある。
    """
    items, cur, key, fence, indent = [], None, None, None, None
    many_results = []

    def add_step(s):
        cur["手順"].append({"text": s, "コマンド": []})

    for line in strip_comments(section(lines, "人間が確認する項目")):
        # コードブロックの中身はコマンド列に入れ、欄にはその位置を示す 1 行だけを残す
        fm = re.match(r"^\s*(`{3,}|~{3,})", line)
        if fence is not None:
            if fm and fm.group(1)[0] == fence[0] and len(fm.group(1)) >= len(fence):
                fence = None
            elif cur is not None and line.strip():
                # 手順の外（前提など）のコマンドは、項目の最初の行に入れる
                target = cur["手順"][-1] if key == "操作" else cur
                target["コマンド"].append(line.strip())
            continue
        if fm and cur is not None:
            fence = fm.group(1)
            if key == "操作":
                if not cur["手順"]:
                    add_step("")
                cur["手順"][-1]["text"] += COMMAND_NOTE
            elif key:
                cur[key] += COMMAND_NOTE
            continue
        m = re.match(r"^###\s*(\d+)[\s　]+(.*)$", line)
        if m:
            title = m.group(2).strip()
            spec = ""
            sm = re.match(r"^(.*?)[（(]\s*(spec[^）)]*)[）)]\s*$", title)
            if sm:
                title, spec = sm.group(1).strip(), sm.group(2).strip()
            cur = {"id": m.group(1).zfill(2), "title": title, "spec": spec,
                   "前提": "", "手順": [], "期待結果": "", "コマンド": []}
            items.append(cur)
            key = None
            continue
        if cur is None:
            continue
        m = re.match(r"^-\s*(前提|操作|期待結果|結果|コメント)\s*[:：]\s*(.*)$", line)
        if m:
            key = m.group(1) if m.group(1) in ("前提", "操作", "期待結果") else None
            indent = None
            if key == "操作":
                if m.group(2).strip():
                    add_step(m.group(2).strip())
            elif key:
                cur[key] = m.group(2).strip()
            continue
        # 箇条書きの続き（字下げされた行）。操作は 1 行を 1 手順とし、ほかの欄はセル内で改行する
        if key and line.startswith((" ", "\t")) and line.strip():
            if key == "操作":
                width = len(line) - len(line.lstrip())
                if indent is None:
                    indent = width
                if width > indent and cur["手順"]:  # 手順の下の補足は、その手順のセルに入れる
                    cur["手順"][-1]["text"] += "\n" + step_line(line)
                else:
                    add_step(step_line(line))
                continue
            cur[key] = (cur[key] + "\n" + step_line(line)).strip("\n")
            if key == "期待結果" and "\n" in cur[key] and cur["id"] not in many_results:
                many_results.append(cur["id"])
    if many_results and not allow_many_results:
        sys.exit("期待結果は 1 項目につき 1 つにしてください（結果ごとに項目を分ける）: " + ", ".join(many_results))
    too_many = []
    for it in items:
        if not it["手順"]:
            it["手順"].append({"text": "", "コマンド": []})
        it["手順"][0]["コマンド"][:0] = it.pop("コマンド")
        if any(len(st["コマンド"]) > 1 for st in it["手順"]):
            too_many.append(it["id"])
        for st in it["手順"]:
            st["コマンド"] = "".join(st["コマンド"][:1])
    no_result = [it["id"] for it in items if not it["期待結果"]]
    if no_result:
        sys.exit("期待結果が空の項目があります: " + ", ".join(no_result))
    if too_many:
        sys.exit("コマンドは 1 手順につき 1 行にしてください（シートのセルからそのままコピーできるようにするため）: "
                 + ", ".join(too_many))
    return items


def item_rows(items):
    """各項目の (最初の行, 最後の行) の行番号（1 始まり）を返す。"""
    out, row = [], FIRST_ITEM_ROW
    for it in items:
        out.append((row, row + len(it["手順"]) - 1))
        row += len(it["手順"])
    return out


def id_formula(item_id, row):
    """paste 用の番号のセル。row 行目（項目の最後の行）に結果を記入すると、番号の前の四角の色が変わる。"""
    h = f"TRIM(H{row})"
    return (f'=IF({h}="","⬜",IF(REGEXMATCH({h},"{OK_RE}"),"🟩",IF(REGEXMATCH({h},"{NG_RE}"),"🟥",'
            f'IF(REGEXMATCH({h},"{SKIP_RE}"),"🟦","⚠"))))&" {item_id}"')


def parse_feel(lines):
    out = []
    for line in strip_comments(section(lines, "感触の確認")):
        s = line.strip().lstrip("-*").strip()
        if s:
            out.append(s)
    return out


def parse_retest(lines, round_no):
    """「再試験の記録」の第 N 回の対象を {id: 修正内容} で返す。"""
    targets, inside = {}, False
    for line in strip_comments(section(lines, "再試験の記録")):
        m = re.match(r"^###\s*第\s*(\d+)\s*回", line)
        if m:
            inside = int(m.group(1)) == round_no
            continue
        if not inside:
            continue
        m = re.match(r"^-\s*(?:M\d+-)?(\d+)[\s　]+修正内容\s*[:：]\s*(.*)$", line)
        if m:
            targets[m.group(1).zfill(2)] = m.group(2).strip()
    return targets


def report_formula(last_row, layout):
    """K1 に置く、報告の文面を組み立てる数式。

    記入漏れや読めない記号があるときは、「※」の行だけを出す。
    paste では、そのまま貼られても /approve か /revise で始まらないため、Claude は承認や差し戻しとして扱わない。
    """
    rng = lambda col: f"{col}{FIRST_ITEM_ROW}:{col}{last_row}"
    paste = layout == "paste"
    cmd_check = 'IF(OR(cmd="/approve",cmd="/revise"),"","※ B3 に /approve か /revise を書いてください"),' if paste else ""
    cmd_line = "cmd," if paste else ""
    return (
        "=ARRAYFORMULA(LET("
        # 番号は項目の最初の行にあるため下の行へ引き継ぎ、期待結果のある行（結果を記入する行）だけに残す。
        # paste では番号の前に四角が付くため、数字だけを取り出す
        f'num,SCAN("",{rng("A")},LAMBDA(a,v,IF(v="",a,REGEXREPLACE(v,"[^0-9]","")))),'
        f'id,IF({rng("G")}="","",num),'
        f"r,TRIM({rng('H')}),"
        f'why,TRIM(SUBSTITUTE({rng("I")},CHAR(10)," ")),'
        "cmd,TRIM(B3),"
        'ok,REGEXMATCH(r,"' + OK_RE + '"),'
        'valid,REGEXMATCH(r,"' + VALID_RE + '"),'
        'blank,(id<>"")*(r="")=1,'
        'unreadable,(id<>"")*(NOT(valid))*(r<>"")=1,'
        'nowhy,(id<>"")*(NOT(ok))*valid*(why="")=1,'
        'stray,(id="")*((r<>"")+(why<>"")>0)=1,'
        "errs,VSTACK("
        f"{cmd_check}"
        'IF(COUNTIF(blank,TRUE)=0,"","※ 結果が空の項目: "&TEXTJOIN(", ",TRUE,IFERROR(FILTER(id,blank),""))),'
        'IF(COUNTIF(unreadable,TRUE)=0,"","※ 結果の記号が読めない項目: "&TEXTJOIN(", ",TRUE,IFERROR(FILTER(id,unreadable),""))),'
        'IF(COUNTIF(nowhy,TRUE)=0,"","※ 理由が空の項目: "&TEXTJOIN(", ",TRUE,IFERROR(FILTER(id,nowhy),""))),'
        'IF(COUNTIF(stray,TRUE)=0,"","※ 期待結果のない行に記入がある（期待結果と同じ行の H・I 列に書いてください）: "'
        f'&TEXTJOIN(", ",TRUE,IFERROR(FILTER(ROW({rng("A")})&" 行目",stray),"")))'
        "),"
        'nerr,COUNTIF(errs,"※*"),'
        "body,VSTACK("
        f"{cmd_line}"
        'TRIM(SUBSTITUTE(B4,CHAR(10)," ")),'
        'IFERROR(FILTER(id&" "&r&" "&why,(id<>"")*NOT(ok)),""),'
        '"他は○",'
        'IF(TRIM(B5)="","","感触: "&TRIM(SUBSTITUTE(B5,CHAR(10)," ")))'
        "),"
        "all,VSTACK(errs,body),"
        "keep,VSTACK(IF(LEN(errs)>=0,nerr>0),IF(LEN(body)>=0,nerr=0)),"
        'FILTER(all,keep,all<>"")'
        "))"
    )


def build_rows(title, items, feel, layout, retest_round=None, fixes=None):
    spans = item_rows(items)
    last_row = spans[-1][1]
    if layout == "paste":
        howto = "記入方法: B3〜B5 と、期待結果と同じ行の H・I 列を記入する（記入すると番号の前の四角の色が変わる）。K1 を選び Ctrl+Shift+↓ で K 列の文面を選択してコピーし、PR にコメントとして貼り付ける。F 列のコマンドは、セルを選んで Ctrl+C でコピーする"
        judge = [text("判定"), "", text("← /approve（承認）か /revise（差し戻し）を書く")]
    else:
        howto = "記入方法: B4・B5 と、期待結果と同じ行の H・I 列を記入し（記入すると番号と結果の色が変わる）、PR に /approve か /revise をコメントする。K 列は Claude が読む内容で、コピーは不要。F 列のコマンドは、セルを選んで Ctrl+C でコピーする"
        judge = [text("判定"), "", text("PR へのコメントで行う（/approve か /revise）")]
    rows = [
        [text(title), "", "", "", "", "", "", "", "", "", report_formula(last_row, layout)],
        [text(howto)],
        judge,
        [text("指示"), "", text("← /revise のとき、直してほしいことを書く（任意）")],
        [text("感触"), "", text("← 手触り・テンポ・見た目の感想（任意。下の「感触の確認」の問いも参考に）")],
        [],
        [text(h) for h in ("ID", "確認する内容", "仕様", "前提", "操作", "コマンド", "期待結果", "結果", "理由")],
    ]
    for it, (_, result_row) in zip(items, spans):
        content = it["title"]
        if fixes and it["id"] in fixes:
            content += f"（修正: {fixes[it['id']]}）"
        item_id = id_formula(it["id"], result_row) if layout == "paste" else text(it["id"])
        block = [["", "", "", "", text(st["text"]), text(st["コマンド"]), "", "", ""] for st in it["手順"]]
        block[0][:4] = [item_id, text(content), text(it["spec"]), text(it["前提"])]
        block[-1][6] = text(it["期待結果"])
        rows.extend(block)
    rows.append([])
    rows.append([text("結果の記号: ○ 期待結果のとおり / × 期待結果と違った / - 確認できなかった（試さなかったときは - にして理由に「未実施」）")])
    rows.append([text("× と - には理由を書く。期待結果と違っても良いと感じたら × にして「こちらの方が良い」と書く")])
    if feel and retest_round is None:
        rows.append([])
        rows.append([text("感触の確認（答えは B5 に書く）")])
        rows.extend([[text(q)] for q in feel])
    return rows


def grid(sheet_id, r0, r1, c0, c1):
    """0 始まり・終わりを含まない範囲。"""
    return {"sheetId": sheet_id, "startRowIndex": r0, "endRowIndex": r1,
            "startColumnIndex": c0, "endColumnIndex": c1}


def format_requests(sheet_id, tab_title, items):
    """update_spreadsheet に渡す書式設定のリクエスト。"""
    head = FIRST_ITEM_ROW - 2  # 見出し行（0 始まり）
    first, end = FIRST_ITEM_ROW - 1, item_rows(items)[-1][1]
    input_bg = {"red": 1, "green": 0.97, "blue": 0.8}
    reqs = [
        {"updateSheetProperties": {
            "properties": {"sheetId": sheet_id, "title": tab_title,
                           "gridProperties": {"frozenRowCount": FIRST_ITEM_ROW - 1}},
            "fields": "title,gridProperties.frozenRowCount"}},
        {"repeatCell": {"range": grid(sheet_id, 0, 1, 0, 1),
                        "cell": {"userEnteredFormat": {"textFormat": {"bold": True, "fontSize": 12}}},
                        "fields": "userEnteredFormat.textFormat.bold,userEnteredFormat.textFormat.fontSize"}},
        {"repeatCell": {"range": grid(sheet_id, head, head + 1, 0, 9),
                        "cell": {"userEnteredFormat": {"textFormat": {"bold": True},
                                                       "backgroundColor": {"red": 0.9, "green": 0.9, "blue": 0.9}}},
                        "fields": "userEnteredFormat.textFormat.bold,userEnteredFormat.backgroundColor"}},
        {"repeatCell": {"range": grid(sheet_id, first, end, 0, 9),
                        "cell": {"userEnteredFormat": {"wrapStrategy": "WRAP", "verticalAlignment": "TOP"}},
                        "fields": "userEnteredFormat.wrapStrategy,userEnteredFormat.verticalAlignment"}},
        # コマンド列は等幅フォントにする（紛らわしい文字を見分けやすくするため）
        {"repeatCell": {"range": grid(sheet_id, first, end, COMMAND_COL, COMMAND_COL + 1),
                        "cell": {"userEnteredFormat": {"textFormat": {"fontFamily": "Roboto Mono"}}},
                        "fields": "userEnteredFormat.textFormat.fontFamily"}},
        # 人間が記入するセルに色を付ける
        {"repeatCell": {"range": grid(sheet_id, 3, 5, 1, 2),
                        "cell": {"userEnteredFormat": {"backgroundColor": input_bg}},
                        "fields": "userEnteredFormat.backgroundColor"}},
    ]
    line = {"style": "SOLID", "colorStyle": {"rgbColor": {"red": 0.6, "green": 0.6, "blue": 0.6}}}
    for start, last in item_rows(items):
        top, row = start - 1, last - 1  # 項目の最初の行と、結果を記入する行（0 始まり）
        reqs += [
            {"repeatCell": {"range": grid(sheet_id, row, row + 1, 7, 9),
                            "cell": {"userEnteredFormat": {"backgroundColor": input_bg}},
                            "fields": "userEnteredFormat.backgroundColor"}},
            {"setDataValidation": {
                "range": grid(sheet_id, row, row + 1, 7, 8),
                "rule": {"condition": {"type": "ONE_OF_LIST",
                                       "values": [{"userEnteredValue": v} for v in ("○", "×", "-")]},
                         "strict": True, "showCustomUi": True}}},
            # 項目の境目が分かるように、最初の行の上に線を引く
            {"updateBorders": {"range": grid(sheet_id, top, top + 1, 0, 9), "top": line}},
        ]
    # 結果を記入したら、番号・結果・理由のセルの色を変える。
    # 番号の列は、その行から下で最初に期待結果がある行の結果を見る（項目のすべての行に色が付く）
    f, e = FIRST_ITEM_ROW, end
    item_h = f'TRIM(INDEX($H{f}:$H${e},MATCH("?*",$G{f}:$G${e},0)))'
    h, why = f"TRIM($H{FIRST_ITEM_ROW})", f"TRIM($I{FIRST_ITEM_ROW})"
    for regex, (red, green, blue) in ((OK_RE, (0.72, 0.88, 0.72)), (NG_RE, (0.96, 0.7, 0.7)), (SKIP_RE, (0.74, 0.84, 0.97))):
        filled = f'REGEXMATCH({h},"{regex}")'
        # × と - の理由は、書くまで未記入の色のまま残す
        reason = filled if regex == OK_RE else f'AND({filled},{why}<>"")'
        for col, cond in ((0, f'REGEXMATCH({item_h},"{regex}")'), (7, filled), (8, reason)):
            reqs.append({"addConditionalFormatRule": {"index": 0, "rule": {
                "ranges": [grid(sheet_id, first, end, col, col + 1)],
                "booleanRule": {
                    "condition": {"type": "CUSTOM_FORMULA", "values": [{"userEnteredValue": "=" + cond}]},
                    "format": {"backgroundColor": {"red": red, "green": green, "blue": blue}}}}}})
    for i, w in enumerate(COLUMN_WIDTHS):
        reqs.append({"updateDimensionProperties": {
            "range": {"sheetId": sheet_id, "dimension": "COLUMNS", "startIndex": i, "endIndex": i + 1},
            "properties": {"pixelSize": w}, "fields": "pixelSize"}})
    return reqs


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("plan", type=Path, help="docs/test-plans/M{n}.md")
    ap.add_argument("--retest", type=int, metavar="N", help="再試験の第 N 回の対象だけを出力する")
    ap.add_argument("--sheet-json", type=int, metavar="SHEET_ID",
                    help="Claude が作るシート用に、タブ名・書き込む値・書式設定のリクエストを JSON で出力する")
    args = ap.parse_args()

    lines = args.plan.read_text(encoding="utf-8").splitlines()
    heading = next((l[2:].strip() for l in lines if l.startswith("# ")), args.plan.stem)
    items = parse_items(lines, allow_many_results=args.retest is not None)
    if not items:
        sys.exit(f"{args.plan}: 「人間が確認する項目」に項目が見つかりません")

    fixes = None
    title = heading
    tab = args.plan.stem
    out = args.plan.with_suffix(".tsv")
    if args.retest is not None:
        fixes = parse_retest(lines, args.retest)
        if not fixes:
            sys.exit(f"{args.plan}: 再試験の第 {args.retest} 回に対象の項目が見つかりません")
        missing = sorted(set(fixes) - {it["id"] for it in items})
        if missing:
            sys.exit(f"{args.plan}: 再試験の対象 {', '.join(missing)} が項目にありません")
        items = [it for it in items if it["id"] in fixes]
        title = f"{heading}（再試験 第 {args.retest} 回）"
        tab = f"{args.plan.stem}-再試験{args.retest}"
        out = args.plan.with_name(f"{args.plan.stem}-retest{args.retest}.tsv")

    layout = "paste" if args.sheet_json is None else "sheet"
    rows = build_rows(title, items, parse_feel(lines), layout, args.retest, fixes)

    if args.sheet_json is not None:
        values = [(row + [""] * COLUMNS)[:COLUMNS] for row in rows]
        json.dump({
            "tab": tab,
            "range": f"'{tab}'!A1:K{len(values)}",
            "report_range": f"'{tab}'!K1:K",
            "values": values,
            "requests": format_requests(args.sheet_json, tab, items),
        }, sys.stdout, ensure_ascii=False)
        print()
        return

    with out.open("w", encoding="utf-8", newline="\n") as f:
        for row in rows:
            f.write("\t".join(row).rstrip("\t") + "\n")
    print(out)


if __name__ == "__main__":
    main()
