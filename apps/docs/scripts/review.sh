#!/bin/sh
set -eu

if [ "${1:-}" = "--help" ]; then
  cat <<'HELP'
Run bun run --cwd apps/docs review from a checkout with full history.
Each report shows the article, its last reviewed commit and changed sources.
Use git diff <reviewedAt> -- <source> to inspect a change. Check the examples
with the current compiler and compare the article with the tests. Update
sources and reviewedAt in each language only after checking that translation.
An empty report means that the listed files match the reviewed revision.
HELP
  exit 0
fi

cd "$(git rev-parse --show-toplevel)"
for article in apps/docs/src/content/docs/*/*/*.md*; do
  revision=$(sed -n "2,/^---$/s/^reviewedAt: '\\([0-9a-f]*\\)'$/\\1/p" "$article")
  if [ -z "$revision" ]; then
    echo "Missing reviewedAt in $article" >&2
    exit 1
  fi
  set --
  while read -r source; do
    git cat-file -e "$revision:$source"
    set -- "$@" "$source"
  done <<PATHS
$(sed -n '/^sources:$/,/^---$/s/^  - //p' "$article")
PATHS
  changes=$(git diff --name-only --no-renames "$revision" -- "$@")
  if [ -n "$changes" ]; then
    printf '%s (since %.12s)\n%s\n' "$article" "$revision" "$changes"
  fi
done
