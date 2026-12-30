#!/usr/bin/env bash
# Stop フック: テストか仕様書の検査が通っていない状態で作業を終えようとしたら差し戻す。
#
# 検査は 2 つ。TEST_CMD（ゲームのテスト）と、scripts/spec-lint.py --hook（仕様書と実装の整合性）。
# spec-lint はフェーズとブランチに応じて検査を選ぶ（仕様策定中は何もしない）。python3 がなければ実行しない。
#
# 作業の終了を許可する条件（上から順に判定する）
#   1. TEST_CMD が未設定で、spec-lint も実行できない
#   2. 現在のブランチにゲート PR がある（人間の確認待ちで止まるのは正しい動作）
#   3. 前回検査が通ったときから、作業ツリーが変わっていない
#   4. 検査が通った（TEST_CMD を先に実行する。spec-lint が TEST_REPORT を読むため）
#   5. 差し戻しの回数が MAX_STOP_RETRIES を超えた（無限ループの防止。人間に警告を出す）
#
# exit 2 + stderr で、Claude に理由を返して作業を続けさせる。
set -u

INPUT="$(cat)"
PROJECT_DIR="${CLAUDE_PROJECT_DIR:-$(pwd)}"
cd "$PROJECT_DIR" || exit 0

STATE_DIR=".claude/.state"
mkdir -p "$STATE_DIR"
RETRY_FILE="$STATE_DIR/stop-retries"
GREEN_FILE="$STATE_DIR/last-green"
LOG_FILE="$STATE_DIR/last-test.log"

TEST_CMD=""
MAX_STOP_RETRIES=5
# shellcheck source=/dev/null
[ -f .claude/project.env ] && . .claude/project.env

LINT_CMD=""
if [ -f scripts/spec-lint.py ] && command -v python3 >/dev/null 2>&1; then
  LINT_CMD="python3 scripts/spec-lint.py --hook"
fi

# 1. 実行する検査がない
[ -z "$TEST_CMD" ] && [ -z "$LINT_CMD" ] && exit 0

# Stop フックの差し戻しで続行中かどうか
if command -v jq >/dev/null 2>&1; then
  ACTIVE="$(printf '%s' "$INPUT" | jq -r '.stop_hook_active // false' 2>/dev/null)"
else
  ACTIVE="false"
  printf '%s' "$INPUT" | grep -Eq '"stop_hook_active"[[:space:]]*:[[:space:]]*true' && ACTIVE="true"
fi
[ "$ACTIVE" != "true" ] && echo 0 > "$RETRY_FILE"
RETRIES="$(cat "$RETRY_FILE" 2>/dev/null || echo 0)"

# 2. 現在のブランチにゲート PR がある
if command -v gh >/dev/null 2>&1; then
  if gh pr view --json labels,state -q 'select(.state=="OPEN") | .labels[].name' 2>/dev/null | grep -q '^gate:'; then
    exit 0
  fi
fi

# 3. 前回検査が通ったときから、作業ツリーが変わっていない
fingerprint() {
  git rev-parse HEAD 2>/dev/null
  git diff HEAD 2>/dev/null
  git ls-files -o --exclude-standard -z 2>/dev/null | xargs -0 -r sha1sum 2>/dev/null
}
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  FP="$(fingerprint | sha1sum | cut -d' ' -f1)"
  if [ -f "$GREEN_FILE" ] && [ "$(cat "$GREEN_FILE")" = "$FP" ]; then
    exit 0
  fi
else
  FP=""
fi

# 4. 検査を実行する
FAILED_CMD=""
if [ -n "$TEST_CMD" ] && ! bash -c "$TEST_CMD" >"$LOG_FILE" 2>&1; then
  FAILED_CMD="$TEST_CMD"
elif [ -n "$LINT_CMD" ] && ! $LINT_CMD >"$LOG_FILE" 2>&1; then
  FAILED_CMD="$LINT_CMD"
fi
if [ -z "$FAILED_CMD" ]; then
  [ -n "$FP" ] && echo "$FP" > "$GREEN_FILE"
  echo 0 > "$RETRY_FILE"
  exit 0
fi

# 5. 失敗。差し戻し回数を確認する
RETRIES=$((RETRIES + 1))
echo "$RETRIES" > "$RETRY_FILE"
if [ "$RETRIES" -gt "$MAX_STOP_RETRIES" ]; then
  echo 0 > "$RETRY_FILE"
  MSG="テストか仕様書の検査が ${MAX_STOP_RETRIES} 回続けて修正できなかったため、作業を止めました。ログ: ${LOG_FILE}"
  if command -v jq >/dev/null 2>&1; then
    jq -n --arg m "$MSG" '{systemMessage: $m}'
  else
    printf '{"systemMessage": "%s"}\n' "$MSG"
  fi
  exit 0
fi

{
  if [ "$FAILED_CMD" = "$LINT_CMD" ]; then
    echo "仕様書と実装の整合性の検査（spec-lint）が失敗しています（${RETRIES}/${MAX_STOP_RETRIES} 回目）。修正してから作業を終えてください。"
    echo "仕様書の変更が必要なら、仕様書を直接直さず CR（gate:change）を起案してください。"
  else
    echo "テストが失敗しています（${RETRIES}/${MAX_STOP_RETRIES} 回目）。修正してから作業を終えてください。"
  fi
  echo "修正できない原因（仕様の矛盾、環境の問題など）であれば、ゲート PR を作成して人間の判断を仰いでください。"
  echo "--- ${FAILED_CMD} の出力（末尾 40 行）---"
  tail -n 40 "$LOG_FILE"
} >&2
exit 2
