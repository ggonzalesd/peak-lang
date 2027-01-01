#!/bin/sh
# Tests the Tree-sitter grammar: its own cases, the queries of the editors, and
# every program of the project that has no errors on purpose.
set -eu

if ! command -v tree-sitter > /dev/null; then
    echo "SKIPPED: tree-sitter is not installed"
    exit 0
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
grammar=$root/editors/tree-sitter-peak
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() {
    echo "FAILED: $1"
    exit 1
}
cd "$grammar"
# The common cache can have the parser of another copy of the project.
export TREE_SITTER_LIBDIR="$work/lib"
mkdir "$work/lib"

cp grammar.js tree-sitter.json "$work/"
mkdir "$work/src"
(cd "$work" && tree-sitter generate > out 2>&1) || fail "$(cat "$work/out")"
cmp -s "$work/src/parser.c" src/parser.c || fail "src/parser.c is old. Run tree-sitter generate"
tree-sitter test > "$work/out" 2>&1 || fail "$(cat "$work/out")"

# Without what is not written in Peak of today, or has errors that a test expects.
find "$root" \( -path "$root/build" -o -path '*/.tmp' -o -path '*/tests/errors' -o -name .git \) -prune \
    -o -name '*.peak' -print > "$work/files"
tree-sitter parse -q --stat --paths "$work/files" > "$work/out" 2> /dev/null || fail "$(cat "$work/out")"

head -1 "$work/files" > "$work/one"
for query in queries/*.scm "$root"/editors/zed/languages/peak/*.scm; do
    tree-sitter query -q --paths "$work/one" "$query" > "$work/out" 2>&1 || fail "$query: $(cat "$work/out")"
done
echo "OK: grammar, $(wc -l < "$work/files") files"
