#!/usr/bin/env python3
"""変更されたファイルから、CI で実行する検査を決める（ゲームの CI の雛形 templates/github/workflows/ci.yml が使う）。

使い方:
  python3 scripts/ci-scope.py origin/main    # main との分岐点から HEAD までの変更で判定する
  python3 scripts/ci-scope.py <コミット>     # push の前のコミットからの変更で判定する

標準出力に、次の 2 行を出す（GitHub Actions の $GITHUB_OUTPUT の形式）:
  tests=true|false   ゲームのテスト（TEST_CMD）が必要か
  spec=true|false    spec-lint が必要か

判定:
  仕様書・マイルストーン・試験項目書・CR・docs/ui の直下の .md          spec だけ（spec-lint が読む文書）
  そのほかの docs/ の .md、直下の .md、.claude の skills と agents      どちらも不要
  それ以外（コード、設定、docs/ui のデザインのデータ、知らないファイル） 両方

変更を調べられないときと、変更がないときは、検査を省かず両方とする。
"""
import re
import subprocess
import sys

SPEC_RE = re.compile(r"docs/(?:spec\.md|milestones\.md|(?:test-plans|changes)/.*|ui/[^/]+\.md)")
# docs/ui の下の階層は、デザインの写しなどテストが使うデータを含むので、.md でも文書とみなさない
DOC_RE = re.compile(r"[^/]+\.md|docs/(?!ui/).*\.md|\.claude/(?:skills|agents)/.*")


def classify(files):
    """(tests, spec) を返す。"""
    files = list(files)
    if not files:
        return True, True
    tests = spec = False
    for f in files:
        if SPEC_RE.fullmatch(f):
            spec = True
        elif not DOC_RE.fullmatch(f):
            tests = spec = True
    return tests, spec


def changed_files(base):
    """base との分岐点から HEAD までに変わったファイル。調べられなければ None。"""
    if not base.strip("0"):  # 新しいブランチの push では、前のコミットが 0 の並びになる
        return None
    # 名前の変更は、変更前と変更後の両方の名前で判定する（コードを docs/ に移した場合に見落とさないため）
    p = subprocess.run(["git", "diff", "--name-only", "--no-renames", "-z", f"{base}...HEAD", "--"], capture_output=True)
    if p.returncode != 0:
        print(p.stderr.decode("utf-8", "replace").strip(), file=sys.stderr)
        return None
    return [f for f in p.stdout.decode("utf-8", "surrogateescape").split("\0") if f]


def main(argv):
    if len(argv) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    files = changed_files(argv[0])
    if files is None:
        print("変更を調べられないため、すべての検査を実行する", file=sys.stderr)
    tests, spec = classify(files or [])
    print(f"tests={str(tests).lower()}")
    print(f"spec={str(spec).lower()}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
