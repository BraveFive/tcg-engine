#!/usr/bin/env bash
# SessionStart フック: 現在のフェーズと確認待ちのゲートを Claude のコンテキストに渡す。
# 標準出力の内容が、セッション開始時のコンテキストとして Claude に渡される。
set -u
PROJECT_DIR="${CLAUDE_PROJECT_DIR:-$(pwd)}"
cd "$PROJECT_DIR" || exit 0

M=docs/milestones.md
PHASE="$(grep -m1 -E '^- フェーズ:' "$M" 2>/dev/null | sed -E 's/^- フェーズ:[[:space:]]*//')"
CURRENT="$(grep -m1 -E '^- 現在のマイルストーン:' "$M" 2>/dev/null | sed -E 's/^- 現在のマイルストーン:[[:space:]]*//')"

echo "## 開発プロセスの現在の状態"
echo "- フェーズ: ${PHASE:-不明（docs/milestones.md を確認すること）}"
echo "- 現在のマイルストーン: ${CURRENT:-不明}"
echo "- ブランチ: $(git branch --show-current 2>/dev/null || echo 不明)"

if command -v gh >/dev/null 2>&1; then
  GATES="$(gh pr list --state open --json number,title,labels \
    -q '.[] | select([.labels[].name] | any(startswith("gate:"))) | "- #\(.number) [\([.labels[].name | select(startswith("gate:"))] | join(","))] \(.title)"' 2>/dev/null)"
  if [ -n "$GATES" ]; then
    echo "- 確認待ちのゲート PR:"
    # shellcheck disable=SC2001  # 複数行の各行頭に字下げを付けるため sed を使う
    echo "$GATES" | sed 's/^/  /'
  else
    echo "- 確認待ちのゲート PR: なし"
  fi
fi

echo
echo "作業の指示がない場合や、何をすべきか迷う場合は /resume の手順に従うこと。"
