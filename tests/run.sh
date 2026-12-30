set -eu
mkdir -p .tmp
work=$(mktemp -d .tmp/tests.XXXXXX)
trap 'rm -rf "$work"' EXIT
cli=./build/cauce

check_case() {
    name=$1
    expected_status=$2
    expected_out=$3
    expected_err=$4
    shift 4
    status=0
    "$cli" "$@" > "$work/out" 2> "$work/err" || status=$?
    printf '%s' "$expected_out" > "$work/expected_out"
    printf '%s' "$expected_err" > "$work/expected_err"
    if [ "$status" != "$expected_status" ] ||
       ! cmp -s "$work/expected_out" "$work/out" ||
       ! cmp -s "$work/expected_err" "$work/err"; then
        echo "FAILED: $name ($*) — expected status $expected_status, got $status" >&2
        diff -u "$work/expected_out" "$work/out" >&2 || :
        diff -u "$work/expected_err" "$work/err" >&2 || :
        exit 1
    fi
    echo "OK: $name"
}

invalid() {
    printf '%s\n' "$1" > "$work/error.cau"
    check_case "$1" 1 '' "$work/error.cau$2
" check "$work/error.cau"
}

check_case "example" 0 '42
' '' examples/example.cau
check_case "compile stack example" 0 '' '' examples/example.cau -o "$work/test.cb"
check_case "run stack example" 0 '42
' '' "$work/test.cb"
echo ':double 2 * ; 4 double double ! -5 double !' > "$work/usage.cau"
check_case "definitions" 0 '16
-10
' '' "$work/usage.cau"

check_case "compile greeting" 0 '' '' examples/greeting.cau -o "$work/greeting.cb"
for script in examples/greeting.cau "$work/greeting.cb"; do
    check_case "check without I/O $script" 0 '' '' check "$script" < /dev/null
    printf 'Ana\r\n' | check_case "greeting $script" 0 'What is your name?
Ana
14
' 'Done
' "$script"
    check_case "end of input $script" 1 'What is your name?
' "$script: runtime (byte 21): Expected Some, reached end of input
" "$script" < /dev/null
done

invalid '+' ': verify (byte 0): Stack underflow'
invalid 'unknown' ': compile: Invalid input'
invalid 'let x = "a" + 2;' ':1: compile: Expected integer operands'
invalid 'let x = y;' ':1: compile: Unknown variable'
invalid 'let x = 1 + ;' ':1: compile: Expected an identifier'
invalid 'let x = 1;
let x = 2;' ':2: compile: Duplicate variable'
invalid 'import { stdout } from "std/io";' ': compile: Invalid input'
invalid 'from "std/io" import { console };' ':1: compile: Symbol belongs to a different module'

echo '2147483647 1 +' > "$work/overflow.cau"
check_case "runtime overflow" 1 '' "$work/overflow.cau: runtime (byte 10): Integer overflow
" "$work/overflow.cau"
printf 'CAU1N' > "$work/bad.cb"
check_case "truncated operand" 1 '' "$work/bad.cb: verify (byte 0): Truncated integer
" check "$work/bad.cb"
printf 'CAU1Swords\000WL\001' > "$work/bad.cb"
check_case "verify before printing" 1 '' "$work/bad.cb: verify (byte 8): Uninitialized variable
" "$work/bad.cb"
check_case "invalid usage" 2 '' 'Usage: cauce [check] file | cauce source -o output
' check
