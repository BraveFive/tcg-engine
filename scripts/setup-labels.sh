#!/usr/bin/env bash
# templates/github/labels.json のラベルを、現在のリポジトリに作成（または更新）する。
# G2 でラベルの利用が承認された後に実行する。
set -euo pipefail
cd "$(dirname "$0")/.."

command -v gh >/dev/null || { echo "gh (GitHub CLI) が必要です" >&2; exit 1; }
command -v jq >/dev/null || { echo "jq が必要です" >&2; exit 1; }

jq -c '.[]' templates/github/labels.json | while read -r label; do
  name="$(jq -r .name <<<"$label")"
  gh label create "$name" \
    --color "$(jq -r .color <<<"$label")" \
    --description "$(jq -r .description <<<"$label")" \
    --force
  echo "ラベルを作成しました: $name"
done
