# Checks the command line, standard input and the examples. The language has
# its tests in tests/language and tests/errors.
set -eu
export NO_COLOR=1
mkdir -p .tmp
work=$(mktemp -d .tmp/tests.XXXXXX)
trap 'rm -rf "$work"' EXIT
cli=${PEAK:-./build/peak}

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

# Each example must be formatted and give its output from source and bytecode.
# In name.case.out the case names the input in name.case.in.
for output in $(find tests/examples -name '*.out' | sort); do
    name=${output#tests/examples/}
    name=${name%.out}
    script=examples/${name%%.*}.peak
    input=/dev/null
    if [ -f "${output%.out}.in" ]; then input=${output%.out}.in; fi
    check_case "format $name" 0 '' '' fmt --check "$script"
    check_case "compile $name" 0 '' '' "$script" -o "$work/example.peakc"
    for program in "$script" "$work/example.peakc"; do
        status=0
        "$cli" "$program" < "$input" > "$work/out" 2> /dev/null || status=$?
        if [ "$status" != 0 ] || ! cmp -s "$output" "$work/out"; then
            echo "FAILED: example $name ($program), status $status" >&2
            diff -u "$output" "$work/out" >&2 || :
            exit 1
        fi
        echo "OK: example $name ($program)"
    done
done

cat > "$work/read.peak" <<'EOF'
from "std/io" import { stdin, stdout };
let fallback = "guest";
stdout.write_line(stdin.read_line().await!.or_else(fallback))!;
EOF
printf '\n' | check_case "empty line" 0 '
' '' "$work/read.peak"
check_case "fallback at EOF" 0 'guest
' '' "$work/read.peak" < /dev/null
sed 's/!.or_else(fallback)/!!/' "$work/read.peak" > "$work/strict.peak"
check_case "required line" 1 '' "$work/strict.peak:3:43: runtime error: Expected a value but found None
3 | stdout.write_line(stdin.read_line().await!!)!;
  |                                           ^
" "$work/strict.peak" < /dev/null

cat > "$work/together.peak" <<'EOF'
from "std/io" import { stdin };
from "std/time" import { sleep };
async fn read(name: string) -> void {
  let line = stdin.read_line().await!.or_else("end");
  console.log("{name}: {line}");
}
let (first, second) = (read("first"), read("second"));
sleep(20).await;
console.log("before the line");
(first, second).await;
console.log(stdin.read_line().await!.or_else("end"));
EOF
{ sleep 0.2; printf 'a\nb\n'; } | check_case "other tasks run during a read" 0 'before the line
first: a
second: b
end
' '' "$work/together.peak"

# The arguments, and the exit status after closing what is open.
cat > "$work/exit.peak" <<'EOF'
from "std/process" import { process };
struct Plain { name: string }
impl Close for Plain { fn close(this, _: Exit) -> void { console.log("close {this.name}"); } }
using file = Plain { name: "file" };
console.log(process.args.join("|"));
for argument in process.args {
  if argument == "stop" { using b = Plain { name: "b" }; return 3; }
}
if process.args.length == 0 { return; }
console.log("end");
EOF
"$cli" "$work/exit.peak" -o "$work/exit.peakc"
for program in "$work/exit.peak" "$work/exit.peakc"; do
    check_case "exit status" 3 'a b|stop
close b
close file
' '' "$program" 'a b' stop
    check_case "options of the program" 0 '-o|x
end
close file
' '' "$program" -- -o x
done

# Reading the input and a process at the same time.
cat > "$work/both.peak" <<'EOF'
from "std/process" import { process };
from "std/io" import { stdin };
async fn run() -> void { console.log(process.run("sh", ["-c", "sleep 0.2; echo ran"]).await!.stdout.trim()); }
let t = run();
console.log("read {stdin.read_line().await!.or_else("")}");
t.await;
EOF
printf 'line\n' | check_case "input and process" 0 'read line
ran
' '' "$work/both.peak"

# Ctrl+C closes what is open. --foreground sends only one signal.
cat > "$work/leave.peak" <<'EOF'
from "std/time" import { sleep };
struct Part { name: string }
impl AsyncClose<string> for Part {
  async fn close(this, exit: Exit) -> void ! string {
    sleep(20).await;
    let word = match exit { .Done => "done", .Failed => "failed", .Cancelled => "cancelled" };
    console.log("{this.name} {word}");
  }
}
struct Plain { name: string }
impl Close for Plain { fn close(this, _: Exit) -> void { console.log("{this.name}"); } }
async fn serve(name: string) -> void ! string {
  using part = Part { name: name } {
    loop { sleep(5).await; }
  }.await?;
}
using file = Plain { name: "main closed" };
let alone = serve("alone");
serve("inside").await!;
console.log("never");
EOF
cat > "$work/closing.peak" <<'EOF'
from "std/time" import { sleep };
struct Slow { n: int }
impl AsyncClose<string> for Slow { async fn close(this, _: Exit) -> void ! string { sleep(200).await; console.log("slow closed"); } }
using a = Slow { n: 1 } { console.log("closing"); }.await!;
console.log("after");
sleep(1000).await;
console.log("never");
EOF
interrupted() {
    result=$(timeout --foreground --preserve-status -s INT 0.1 "$cli" "$work/$1.peak") && code=0 || code=$?
    if [ "$code" != 130 ] || [ "$result" != "$2" ]; then
        echo "FAILED: interrupt $1: $code $result" >&2
        exit 1
    fi
    echo "OK: interrupt $1"
}
cat > "$work/child.peak" <<'EOF'
from "std/process" import { process };
process.run("sleep", ["61.75"]).await!;
EOF
interrupted child ""
if pgrep -f "sleep 61.75" > /dev/null; then
    echo "FAILED: Ctrl+C left a process" >&2
    exit 1
fi
interrupted leave "inside cancelled
alone cancelled
main closed"
# What Docker and systemd send.
result=$(timeout --foreground --preserve-status -s TERM 0.1 "$cli" "$work/closing.peak") && code=0 || code=$?
if [ "$code" != 143 ] || [ "$result" != "closing
slow closed
after" ]; then
    echo "FAILED: SIGTERM: $code $result" >&2
    exit 1
fi
echo "OK: SIGTERM"
interrupted closing "closing
slow closed
after"

printf 'let x = 1;\r\nlet total = price * 3;' > "$work/price.peak"
for command in check run; do
    set -- "$work/price.peak"
    if [ "$command" = check ]; then set -- check "$@"; fi
    check_case "unknown variable ($command)" 1 '' "$work/price.peak:2:13: error[C001]: Unknown variable 'price'
2 | let total = price * 3;
  |             ^~~~~
" "$@"
done

for number in $(seq 1 23); do printf 'let a%s: int = "";\n' "$number"; done > "$work/many.peak"
status=0
"$cli" check "$work/many.peak" > "$work/out" 2>&1 || status=$?
if [ "$status" != 1 ] || [ "$(grep -c 'error\[C241\]' "$work/out")" != 20 ] || [ "$(tail -n 2 "$work/out")" != '... and 3 more
23 errors' ]; then
    cat "$work/out" >&2
    echo "FAILED: many errors" >&2
    exit 1
fi
echo "OK: many errors"
printf 'struct A { age: int }\nlet a = A { agee: 1 };\nlet b = c;\n' > "$work/json.peak"
check_case "check as JSON, with a limit" 1 '{
  "errors": 2,
  "warnings": 0,
  "problems": [
    {
      "severity": "error",
      "code": "C251",
      "message": "Unknown field '"'agee' of 'A'. Did you mean 'age'"'?",
      "path": "'"$work/json.peak"'",
      "line": 2,
      "column": 13,
      "length": 4,
      "source": "let a = A { agee: 1 };"
    }
  ]
}
' '' check --format json --max-errors 1 "$work/json.peak"
check_case "check as JSON what has no place" 1 '{
  "errors": 1,
  "warnings": 0,
  "problems": [
    {
      "severity": "error",
      "code": "I/O",
      "message": "Cannot open input file",
      "path": "none.peak"
    }
  ]
}
' '' check none.peak --format json
printf '/** @deprecated Use b. */\nfn a() -> void {}\na();\n' > "$work/warning.peak"
"$cli" check "$work/warning.peak" 2> /dev/null || { echo "FAILED: a warning is not an error" >&2; exit 1; }
if "$cli" check --deny-warnings "$work/warning.peak" 2> /dev/null; then echo "FAILED: --deny-warnings" >&2; exit 1; fi
printf 'let x = 1' > "$work/end.peak"
check_case "missing semicolon at EOF" 1 '' "$work/end.peak:1:10: error[C100]: Expected ';'
1 | let x = 1
  |          ^
" check "$work/end.peak"

echo 'let x = 9223372036854775807 + 1;' > "$work/overflow.peak"
check_case "runtime overflow" 1 '' "$work/overflow.peak:1:29: runtime error: Integer overflow
1 | let x = 9223372036854775807 + 1;
  |                             ^
" "$work/overflow.peak"
# Previously limited to 4096 bytes of code, 256 variables and 256 functions.
awk 'BEGIN {
  for (i = 0; i < 3000; i++) printf "fn f%d(n: int) -> int { return n + %d; }\n", i, i
  for (i = 0; i < 3000; i++) printf "let v%d = f%d(1);\n", i, i
  print "console.log(v0 + v255 + v256 + v2999);"
}' > "$work/large.peak"
check_case "compile a large program" 0 '' '' "$work/large.peak" -o "$work/large.peakc"
for script in "$work/large.peak" "$work/large.peakc"; do
    check_case "run a large program $script" 0 '3514
' '' "$script"
done
for arguments in "" help --help -h; do
    "$cli" $arguments > "$work/out"
    grep -q '^  peak test \[path...\]' "$work/out" || { echo "FAILED: help ($arguments)" >&2; exit 1; }
    echo "OK: help ($arguments)"
done
"$cli" help check > "$work/out"
grep -q '^  peak check main.peakc$' "$work/out" || { echo "FAILED: help of a command" >&2; exit 1; }
check_case "help option of a command" 0 "$(cat "$work/out")
" '' check --help
check_case "format a folder without --check" 2 '' "peak: A folder needs '--check'. See 'peak help fmt'
" fmt tests

mkdir -p "$work/tree/sub" "$work/tree/vendor" "$work/tree/.hidden" "$work/empty"
cat > "$work/tree/main.peak" <<'EOF'
from "./sub/wrong.peak" import { b };

console.log("not run", b);
EOF
printf 'export let b = missing;\n' > "$work/tree/sub/wrong.peak"
cp "$work/tree/sub/wrong.peak" "$work/tree/vendor"
cp "$work/tree/sub/wrong.peak" "$work/tree/.hidden"
printf 'let _a=1;' > "$work/tree/sub/plain.peak"
check_case "check a folder, with each error once" 1 '' "$work/tree/sub/wrong.peak:1:16: error[C001]: Unknown variable 'missing'
1 | export let b = missing;
  |                ^~~~~~~
" check "$work/tree"
check_case "files of a folder that need formatting" 1 '' "$work/tree/sub/plain.peak: fmt: Formatting required
" fmt --check "$work/tree"
printf 'let a = ;' > "$work/tree/sub/plain.peak"
check_case "wrong syntax is not wrong format" 1 '' "$work/tree/sub/plain.peak:1:9: error[C104]: Expected an expression, found ';'
1 | let a = ;
  |         ^
" fmt --check "$work/tree"
printf 'console.log("not run");\n' > "$work/tree/sub/plain.peak"
printf 'export let b = 1;\n' > "$work/tree/sub/wrong.peak"
check_case "check a folder without running it" 0 '' '' check "$work/tree"
check_case "check the format of a folder" 0 '' '' fmt --check "$work/tree"
(cd "$work/tree" && "$OLDPWD/$cli" check && "$OLDPWD/$cli" fmt --check) || { echo "FAILED: current folder" >&2; exit 1; }
printf 'test "wrong" { assert(missing); }\n' > "$work/tree/sub/wrong.test.peak"
check_case "check the tests of a folder" 1 '' "$work/tree/sub/wrong.test.peak:1:23: error[C001]: Unknown variable 'missing'
1 | test \"wrong\" { assert(missing); }
  |                       ^~~~~~~
" check "$work/tree"
check_case "a folder without files" 1 '' "$work/empty: I/O: No .peak files found
" check "$work/empty"

cat > "$work/used.peak" <<'EOF'
struct Point { x: int }
fn make() -> Point { let x = 1; return Point { x }; }
let (left, _) = (make(), 2);
let count = 0;
let add = () => { count += 1; };
let text = "{left.x}";
let _later = 3;
test "a" { let limit = 3; for i in 0..limit { assert(i < limit); } }
add();
console.log("{text}");
EOF
check_case "no warning for what is used" 0 '' '' check "$work/used.peak"

printf 'fn f() -> void { let a = 1; missing(a); }\nlet b = 2;\n' > "$work/partial.peak"
check_case "errors hide the variables without use" 1 '' "$work/partial.peak:1:29: error[C001]: Unknown function 'missing'
1 | fn f() -> void { let a = 1; missing(a); }
  |                             ^~~~~~~
" check "$work/partial.peak"

cat > "$work/values.peak" <<'EOF'
struct Point { x: int }
impl Display for Point { fn to_string(this) -> string { return "at {this.x}"; } }
console.log("a", 1, true, 'c', 2.5, Point { x: 3 });
console.error("bad", 2);
console.error("one");
console.warn("two");
console.log(console.debug([1, 2]).length);
EOF
check_case "several values, and the error output" 0 'a 1 true c 2.5 at 3
2
' "bad 2
one
two
$work/values.peak:7: [1, 2]
" "$work/values.peak"

check_case "code in the command line" 0 "hi
" '' -e 'console.log("hi")'
check_case "its arguments" 0 "[a, -o]
" '' -e 'from "std/process" import { process }; console.log(process.args);' a -o
check_case "its imports start at the current folder" 1 '' \
  "[eval]:1:6: error[C307]: Cannot open './none.peak'
1 | from \"./none.peak\" import { a }; a()
  |      ^~~~~~~~~~~~~
" -e 'from "./none.peak" import { a }; a()'
check_case "the line of its error" 1 '' "[eval]:2:15: runtime error: Division by zero
2 | console.log(1 / zero)
  |               ^
" -e 'let zero = 0;
console.log(1 / zero)'
printf 'console.log("hi")\n' > "$work/code"
check_case "code in the standard input" 0 "hi
" '' - < "$work/code"

cat > "$work/timer.test.peak" <<'EOF'
from "std/time" import { sleep };
test "waits" { using _ = console.timer("load"); sleep(20).await; }
EOF
"$cli" test "$work/timer.test.peak" 2>&1 | grep -qx 'load: 20.0 ms' || { echo "FAILED: the time of a block" >&2; exit 1; }
echo "OK: the time of a block"

awk 'BEGIN { printf "let x = "; for (i = 0; i < 100000; i++) printf "9999999999"; print ";" }' > "$work/long.peak"
"$cli" check "$work/long.peak" 2> "$work/err" && { echo "FAILED: long number" >&2; exit 1; }
if [ "$(wc -c < "$work/err")" -gt 1000 ] || ! grep -q 'Invalid number' "$work/err"; then
    echo "FAILED: the error of a long line is long" >&2
    exit 1
fi
echo "OK: short error of a long line"

check_case "unknown command" 2 '' "peak: Unknown command. See 'peak help'
" foo
check_case "unknown command with arguments" 2 '' "peak: Unknown command. See 'peak help'
" chek main.peak
check_case "unknown option" 2 '' "peak: Unknown option. See 'peak help'
" --bad
check_case "unknown test option" 2 '' "peak: Unknown option or wrong value. See 'peak help test'
" test --bad
check_case "unknown help topic" 2 '' "peak: Unknown help topic. See 'peak help'
" help bad
check_case "missing file" 1 '' 'missing.peak: I/O: Cannot open input file
' missing.peak

printf 'let cost = price * 3;' > "$work/color.peak"
unset NO_COLOR
export CLICOLOR_FORCE=1
check_case "colored source" 1 '' "$(printf '%s:1:12: \033[1;31merror[C001]\033[0m: Unknown variable '\''price'\''
1 | \033[1;35mlet\033[0m cost \033[36m=\033[0m \033[1;31mprice\033[0m \033[36m*\033[0m \033[33m3\033[0m;
  |            \033[1;31m^~~~~\033[0m' "$work/color.peak")
" check "$work/color.peak"
export NO_COLOR=1
check_case "NO_COLOR overrides forced color" 1 '' "$work/color.peak:1:12: error[C001]: Unknown variable 'price'
1 | let cost = price * 3;
  |            ^~~~~
" check "$work/color.peak"

printf 'from"std/console"import{console};\r\n\r\n\r\nlet x=007+2*(3-1);console . log ("a  b") ;console.log(x);' > "$work/raw.peak"
check_case "detect formatting differences" 1 '' "$work/raw.peak: fmt: Formatting required
" fmt --check "$work/raw.peak"
check_case "format a script" 0 'from "std/console" import { console };

let x = 007 + 2 * (3 - 1);
console.log("a  b");
console.log(x);
' '' fmt "$work/raw.peak"
cp "$work/out" "$work/formatted.peak"
check_case "format twice" 0 '' '' fmt --check "$work/formatted.peak"
check_case "formatted program" 0 'a  b
11
' '' "$work/formatted.peak"
check_case "original file preserved" 0 'a  b
11
' '' "$work/raw.peak"
cat > "$work/input.peak" <<'EOF'
from "std/io" import { stdin };
from "std/console" import { console as out };
async fn find_line() -> string {
  loop {
    if let Some(line) = stdin.read_line().await! {
      if line == "" {
        continue;
      }
      return line;
    } else {
      return "EOF";
    }
  }
}
for stdin.read_line().await!.or_else("") != "" {
  out.log("read");
}
out.log(find_line().await);
EOF
printf 'one\ntwo\n\n\nlast\n' | check_case "condition reevaluation and loop return" 0 'read
read
last
' '' "$work/input.peak"

echo 'fn f(n: int) -> int { return f(n + 1); } let x = f(0);' > "$work/deep.peak"
check_case "unbounded recursion" 1 '' "$work/deep.peak:1:31: runtime error: Call depth exceeded
1 | fn f(n: int) -> int { return f(n + 1); } let x = f(0);
  |                               ^
  called from $work/deep.peak:1:31
  called from $work/deep.peak:1:31
  called from $work/deep.peak:1:31
  called from $work/deep.peak:1:31
  called from $work/deep.peak:1:31
  and 1995 more calls
" "$work/deep.peak"
printf 'from "std/time" import { sleep };
async fn last(n: int) -> int { sleep(1).await; 1 / n }
async gen fn values() yield int { yield last(0).await; }
async fn first() -> void { for n.await in values() { console.log(n); } }
first().await;
' > "$work/waits.peak"
check_case "an error shows who waited for it" 1 '' "$work/waits.peak:2:50: runtime error: Division by zero
2 | async fn last(n: int) -> int { sleep(1).await; 1 / n }
  |                                                  ^
  called from $work/waits.peak:3:48
  called from $work/waits.peak:4:28
  called from $work/waits.peak:5:8
" "$work/waits.peak"
printf '// top\nlet a=-1; // side\nif !true||a!=-2{ // open\na-=-(3);\n// own\n}\nfn f()->void{}\n' > "$work/comments.peak"
check_case "format comments and prefix operators" 0 '// top
let a = -1; // side
if !true || a != -2 { // open
  a -= -(3);
  // own
}
fn f() -> void {}
' '' fmt "$work/comments.peak"

printf 'let a = [\n1, 2, // two\n  // three\n3]; let b = [1,\n2];\n' > "$work/table.peak"
check_case "format a list with a value per line" 0 'let a = [
  1,
  2, // two
  // three
  3
];
let b = [1, 2];
' '' fmt "$work/table.peak"

cat > "$work/a.peak" <<'EOF'
from "./b.peak" import { x };
export let y = 1;
EOF
cat > "$work/b.peak" <<'EOF'
from "./a.peak" import { y };
export let x = 1;
EOF
cat > "$work/bad.peak" <<'EOF'
export let v = 1;
let z = v + w;
EOF
check_case "import cycle" 1 '' "$work/b.peak:1:6: error[C309]: Import cycle: './a.peak' already imports this file
1 | from \"./a.peak\" import { y };
  |      ^~~~~~~~~~
" "$work/a.peak"
printf 'from "./bad.peak" import { v };\n' > "$work/error.peak"
check_case "error inside an import" 1 '' "$work/bad.peak:2:13: error[C001]: Unknown variable 'w'
2 | let z = v + w;
  |             ^
" "$work/error.peak"

cat > "$work/half.peak" <<'EOF'
export fn half(n: int) -> int {
  return 100 / n;
}
EOF
echo 'from "./half.peak" import { half }; half(4); half(0);' > "$work/error.peak"
check_case "runtime error inside an import" 1 '' "$work/half.peak:2:14: runtime error: Division by zero
2 |   return 100 / n;
  |              ^
  called from $work/error.peak:1:50
" "$work/error.peak"
check_case "compile a runtime error" 0 '' '' "$work/error.peak" -o "$work/error.peakc"
check_case "position from bytecode" 1 '' "$work/half.peak:2:14: runtime error: Division by zero
  called from $work/error.peak:1:50
" "$work/error.peakc"
printf 'PEK1\000\000\000N\002N\000/D' > "$work/bad.peakc"
check_case "bytecode without positions" 1 '' "$work/bad.peakc: runtime error (byte 7): Division by zero
" "$work/bad.peakc"
printf 'PEK1\000\000\000N\002N\000/D\005\001\000\000\000PEKP' > "$work/bad.peakc"
check_case "damaged position table" 1 '' "$work/bad.peakc: runtime error (byte 7): Division by zero
" "$work/bad.peakc"
printf 'PEK1\000\000\000N\002\377\000\000\000PEKP' > "$work/bad.peakc"
check_case "position table longer than the file" 1 '' "$work/bad.peakc: bytecode: Invalid position table
" "$work/bad.peakc"

mkdir "$work/interfaces"
cat > "$work/interfaces/show.peak" <<'EOF'
struct Hidden { x: int }
export interface Show {
  fn show(this) -> string;
  fn boxed(this) -> string { return wrap(this.show()) + "{Hidden { x: total }.x}"; }
}
let total = 7;
fn wrap(text: string) -> string { return "<{text}>"; }
impl Show for int { fn show(this) -> string { return "{this}"; } }
export fn all<T: Show>(items: T[]) -> string {
  let out = "";
  for item in items { out += item.boxed(); }
  return out;
}
EOF
cat > "$work/interfaces/user.peak" <<'EOF'
from "./show.peak" import { Show as Text };
export struct User { private name: string }
impl User { static fn new(name: string) -> Self { return Self { name: name }; } }
impl Text for User { fn show(this) -> string { return this.name; } }
EOF
cat > "$work/interfaces/leak.peak" <<'EOF'
from "./user.peak" import { User };
interface Leak { fn leak(this) -> string; }
impl Leak for User { fn leak(this) -> string { return this.name; } }
EOF
cat > "$work/interfaces/orphan.peak" <<'EOF'
from "./user.peak" import { User };
from "./show.peak" import { Show };
impl Show for string { fn show(this) -> string { return this; } }
EOF
cat > "$work/interfaces/own.peak" <<'EOF'
from "./user.peak" import { User };
impl User { fn more(this) -> int { return 1; } }
EOF
check_case "interfaces: leak" 1 '' "$work/interfaces/leak.peak:3:60: error[C267]: Field 'name' is private to 'User'
3 | impl Leak for User { fn leak(this) -> string { return this.name; } }
  |                                                            ^~~~
" "$work/interfaces/leak.peak"
check_case "interfaces: orphan" 1 '' "$work/interfaces/orphan.peak:3:15: error[C326]: This impl must be in the file that declares 'Show'
3 | impl Show for string { fn show(this) -> string { return this; } }
  |               ^~~~~~
" "$work/interfaces/orphan.peak"
check_case "interfaces: own" 0 '' '' "$work/interfaces/own.peak"

mkdir "$work/suite"
cat > "$work/suite/cart.peak" <<'E'
export fn price(count: int) -> int { return count * 3; }
test "next to the code" { assert(price(2) == 6); }
console.log(price(1));
E
cat > "$work/suite/cart.test.peak" <<'E'
from "./cart.peak" import { price };
let shared = [1];
fn add() -> int { shared.push(2); return shared.length; }
describe "Cart" {
  let total = price(1);
  test "adds" { total += 1; assert(total == 4); }
  describe "again" {
    test "starts over" { assert(total == 3 && add() == 2); }
    test "fails" { assert(price(1) > total, "price of {total}"); }
  }
}
test "propagates" { let n = int.parse("4x")?; }
test "divides" stops "Division by zero" { let z = 0; let x = 1 / z; }
test "keeps going" stops "Division" { let x = 1; }
test "assert is not a stop" stops "assert" { assert("a" == "b"); }
test.skip("no API") "pays" { assert(false); }
test.skip_if(add() == 2) "conditional" { assert(false); }
test.skip_if(add() == 3) "runs" { }
test.todo "returns";
test.failing "known" { assert(false); }
test.failing "fixed" { }
test "reads {text}" for (text, n) in [("1", 1), ("2", 3)] { assert(int.parse(text)! == n); }
test "empty" for i in 0..0 { }
E
check_case "test files next to the code" 0 "$work/suite/cart.peak
  ✓ next to the code

1 passed
" '' test "$work/suite/cart.peak"
check_case "run ignores tests" 0 '3
' '' "$work/suite/cart.peak"
sed -i 's/^console.*//; s/^from "std.*//' "$work/suite/cart.peak"
check_case "test report" 1 "$work/suite/cart.peak
  ✓ next to the code
$work/suite/cart.test.peak
  Cart
    ✓ adds
    again
      ✓ starts over
      ✗ fails
$work/suite/cart.test.peak:9:20: assert failed: price of 3
9 |     test \"fails\" { assert(price(1) > total, \"price of {total}\"); }
  |                    ^
  left:  3
  right: 3
  ✗ propagates
$work/suite/cart.test.peak:12:44: runtime error: '4x' is not a valid int
12 | test \"propagates\" { let n = int.parse(\"4x\")?; }
   |                                            ^
  ✓ divides
  ✗ keeps going: expected it to stop with \"Division\"
  ✗ assert is not a stop
$work/suite/cart.test.peak:15:46: assert failed
15 | test \"assert is not a stop\" stops \"assert\" { assert(\"a\" == \"b\"); }
   |                                              ^
  left:  \"a\"
  right: \"b\"
  - pays (skip: no API)
  - conditional (skip)
  ✓ runs
  - returns (todo)
  ! known (known failure)
  ✗ fixed: it passes now, remove .failing
  ✓ reads 1
  ✗ reads 2
$work/suite/cart.test.peak:22:61: assert failed
22 | test \"reads {text}\" for (text, n) in [(\"1\", 1), (\"2\", 3)] { assert(int.parse(text)! == n); }
   |                                                             ^
  left:  2
  right: 3
  ✗ empty: it has no cases

6 passed, 7 failed, 1 known failure, 2 skipped, 1 todo
" '' test "$work/suite"
check_case "test filter" 0 "$work/suite/cart.test.peak
  Cart
    again
      ✓ starts over

1 passed
" '' test --filter 'again starts' "$work/suite"
check_case "test filter without matches" 1 'No tests found
' '' test "$work/suite" --filter zzz
printf 'test "a" { }\ndescribe "g" { test.only "b" { } }\n' > "$work/only.peak"
check_case "test only" 0 "$work/only.peak
  g
    ✓ b

1 passed, 1 not run because of .only
" '' test "$work/only.peak"
check_case "test only in CI" 1 "$work/only.peak
  g
    ✓ b

1 passed, 1 not run because of .only
Remove .only before publishing the tests
" '' test --ci "$work/only.peak"
printf 'let x = y;\ntest "a" { }\n' > "$work/broken.peak"
check_case "test with a compile error" 1 "$work/broken.peak:1:9: error[C001]: Unknown variable 'y'
1 | let x = y;
  |         ^
0 passed, 1 file with errors
" '' test "$work/broken.peak"
cat > "$work/names.peak" <<'E'
struct A { only: int }
let test = A { only: 1 };
let describe = 2;
test.only = describe;
for (a, b) in [(1, "x"), (2, "y")] {
  assert(a < test.only, "second {b}");
}
E
printf 'from "std/collections" import { TypeMap };\nlet values = TypeMap.new();\nvalues.set("a");\nassert(values.has<int>());\n' > "$work/values.peak"
check_case "assert with a TypeMap" 1 '' "$work/values.peak:4:1: assert failed
4 | assert(values.has<int>());
  | ^
  values: TypeMap { .. }
" "$work/values.peak"
check_case "test is a normal name" 1 '' "$work/names.peak:6:3: assert failed: second y
6 |   assert(a < test.only, \"second {b}\");
  |   ^
  left:  2
  right: 2
" "$work/names.peak"
printf 'fn assert(x: int) -> int { return x; }\nlet y = assert(4);\nassert(3);\n' > "$work/own.peak"
check_case "own assert" 0 '' '' "$work/own.peak"
printf 'test "a {b}" for (b, c) in [(1, 2)] {\n  assert(b < c);\n}\ntest.skip_if(true, "why") "x" stops "y" {}\ntest.todo "z";\n' > "$work/format.peak"
cat > "$work/input.peak" <<'EOF'
from "std/io" import { stdin };
let lines = 0;
let size = 0;
loop {
  if let Some(line) = stdin.read_line().await! {
    lines += 1;
    size += line.length;
  } else {
    break;
  }
}
console.log("{lines} {size}");
EOF
# More input than fits in any fixed space, and one very long line.
if ! awk 'BEGIN { for (i = 0; i < 20000; i++) print "line of text"; for (i = 0; i < 100000; i++) printf "abc"; }' |
    "$cli" "$work/input.peak" | grep -qx '20001 540000'; then
    echo "FAILED: read a long input" >&2
    exit 1
fi
echo "OK: read a long input"

cat > "$work/log.peak" <<'EOF'
from "std/json" import { json };
from "std/log" import { log };
log.debug("one");
log.warn("two", #json { id: 7 });
EOF
# The time changes, so only the shape of the line is checked.
check_log() {
    env $2 "$cli" "$work/log.peak" 2>&1 > "$work/out" |
        sed -E 's/^[0-9]{2}:[0-9]{2}:[0-9]{2} /TIME /; s/"20[0-9]{2}-[0-9]{2}-[0-9]{2}T[0-9:]{8}\.[0-9]{3}Z"/"TIME"/' > "$work/err"
    printf '%s\n' "$3" > "$work/expected_err"
    if [ -s "$work/out" ] || ! cmp -s "$work/expected_err" "$work/err"; then
        echo "FAILED: $1" >&2
        diff -u "$work/expected_err" "$work/err" >&2 || :
        exit 1
    fi
    echo "OK: $1"
}
check_log "log by default" "PEAK_LOG= PEAK_LOG_FORMAT=" 'TIME WARN  two id=7'
check_log "log every level" "PEAK_LOG=debug PEAK_LOG_FORMAT=text" 'TIME DEBUG one
TIME WARN  two id=7'
check_log "log as JSON" "PEAK_LOG=warn PEAK_LOG_FORMAT=json" '{"time":"TIME","level":"warn","message":"two","fields":{"id":7}}'
check_log "reject an unknown level" "PEAK_LOG=all PEAK_LOG_FORMAT=" 'TIME WARN  PEAK_LOG has to be debug, info, warn, error or off
TIME WARN  two id=7'

cat > "$work/shift.peak" <<'EOF'
let i = 1;
let a = i < i >> 2 && i < i >> (2);
let b: Option<Option<int>> = None;
struct Range {
  in: Option<int>,
  match: int
}
fn inside(range: Range) -> bool {
  return range.in! == 1 && range.match - 1 == 1;
}
match i {
  1 | 2 => {},
  _ => {}
}
EOF
check_case "format a shift and fields named as keywords" 0 '' '' fmt --check "$work/shift.peak"

printf 'let a:int="x";\n' > "$work/types.peak"
check_case "format without checking the types" 0 'let a: int = "x";
' '' fmt "$work/types.peak"

check_case "format tests" 0 '' '' fmt --check "$work/format.peak"
cat > "$work/asserts.peak" <<'E'
// The expected errors have the lines of this file.
struct User { name: string, age: int }
impl User { fn adult(this) -> bool { return this.age >= 18; } }
let user = User { name: "Ana", age: 7 };
fn odd(n: int) -> int ! string { if n % 2 == 0 { fail "{n} is even"; } return n; }
fn greet() -> void { console.log("hi"); }
fn divide(a: int, b: int) -> int { return a / b; }
test "call" { let part = "zz"; assert(user.name.contains(part) || user.adult(), "part"); }
test "second part" { assert(user.name == "Ana" && user.age > 10 && user.adult()); }
test "not" { assert(!(user.name.length > 2)); }
test "close" { assert.close(0.5, 0.3, 0.1); }
test "NaN is not close" { assert.close(0.0 / 0, 1, 5); }
test "no error" { assert.fails(odd(3), "is even"); }
test "another error" { assert.fails(odd(2), "is odd"); }
test "no stop" { assert.stops("Division") { divide(1, 1); } }
test "another stop" { assert.stops("Overflow") { divide(1, 0); } }
test "assert inside stops" { assert.stops("x") { assert(1 == 2); } }
test "prints" { assert.prints("hello") { greet(); } }
test.timeout(50) "endless" { loop { } }
test.timeout(50) "endless inside stops" { assert.stops() { loop { } } }
test "goes on" { }
E
check_case "failed asserts" 1 "$work/asserts.peak
  ✗ call
$work/asserts.peak:8:32: assert failed: part
8 | test \"call\" { let part = \"zz\"; assert(user.name.contains(part) || user.adult(), \"part\"); }
  |                                ^
  user.name: \"Ana\"
  part: \"zz\"
  user: User { name: \"Ana\", age: 7 }
  ✗ second part
$work/asserts.peak:9:51: assert failed
9 | test \"second part\" { assert(user.name == \"Ana\" && user.age > 10 && user.adult()); }
  |                                                   ^
  left:  7
  right: 10
  ✗ not
$work/asserts.peak:10:14: assert failed
10 | test \"not\" { assert(!(user.name.length > 2)); }
   |              ^
  user.name.length: 3
  ✗ close
$work/asserts.peak:11:16: assert failed
11 | test \"close\" { assert.close(0.5, 0.3, 0.1); }
   |                ^
  value:    0.5
  expected: 0.3
  margin:   0.1
  ✗ NaN is not close
$work/asserts.peak:12:27: assert failed
12 | test \"NaN is not close\" { assert.close(0.0 / 0, 1, 5); }
   |                           ^
  value:    NaN
  expected: 1.0
  margin:   5.0
  ✗ no error
$work/asserts.peak:13:19: assert failed: it returned a value instead of an error
13 | test \"no error\" { assert.fails(odd(3), \"is even\"); }
   |                   ^
  expected: \"is even\"
  ✗ another error
$work/asserts.peak:14:24: assert failed: it returned another error
14 | test \"another error\" { assert.fails(odd(2), \"is odd\"); }
   |                        ^
  expected: \"is odd\"
  actual:   \"2 is even\"
  ✗ no stop
$work/asserts.peak:15:18: assert failed: it did not stop
15 | test \"no stop\" { assert.stops(\"Division\") { divide(1, 1); } }
   |                  ^
  expected: \"Division\"
  ✗ another stop
$work/asserts.peak:16:23: assert failed: it stopped with another error
16 | test \"another stop\" { assert.stops(\"Overflow\") { divide(1, 0); } }
   |                       ^
  expected: \"Overflow\"
  actual:   \"Division by zero\"
  ✗ assert inside stops
$work/asserts.peak:17:50: assert failed
17 | test \"assert inside stops\" { assert.stops(\"x\") { assert(1 == 2); } }
   |                                                  ^
  left:  1
  right: 2
  ✗ prints
$work/asserts.peak:18:17: assert failed
18 | test \"prints\" { assert.prints(\"hello\") { greet(); } }
   |                 ^
  printed:  \"hi\\n\"
  expected: \"hello\"
  ✗ endless
$work/asserts.peak:19:30: runtime error: it took more than 50 ms
19 | test.timeout(50) \"endless\" { loop { } }
   |                              ^
  ✗ endless inside stops
$work/asserts.peak:20:60: runtime error: it took more than 50 ms
20 | test.timeout(50) \"endless inside stops\" { assert.stops() { loop { } } }
   |                                                            ^
  ✓ goes on

1 passed, 13 failed
" '' test "$work/asserts.peak"
cat > "$work/mocks.peak" <<'E'
interface Mailer { fn send(this, to: string) -> bool; fn close(this) -> void; }
fn twice<M: Mailer>(m: M) -> void { m.send("ana"); m.send("luis"); m.close(); }
test "no response" { let m = mock Mailer { }; twice(m); }
test "one response" { let m = mock Mailer { send: mock.each([true]) }; twice(m); }
test "count" { let m = mock Mailer { send: true }; twice(m); assert(m.send.calls.length == 1); }
test "no arguments" { let m = mock Mailer { send: true }; twice(m); assert(m.close.calls.length == 2); }
E
check_case "failed mocks" 1 "$work/mocks.peak
  ✗ no response
$work/mocks.peak:1:23: assert failed: Mailer.send was called without a response
1 | interface Mailer { fn send(this, to: string) -> bool; fn close(this) -> void; }
  |                       ^
  called from $work/mocks.peak:2:43
  called from $work/mocks.peak:3:52
  ✗ one response
$work/mocks.peak:1:23: assert failed: Mailer.send was called 2 times, but has 1 response
1 | interface Mailer { fn send(this, to: string) -> bool; fn close(this) -> void; }
  |                       ^
  called from $work/mocks.peak:2:58
  called from $work/mocks.peak:4:77
  ✗ count
$work/mocks.peak:5:62: assert failed
5 | test \"count\" { let m = mock Mailer { send: true }; twice(m); assert(m.send.calls.length == 1); }
  |                                                              ^
  left:  2
  right: 1
  m.send.calls: [{ to: \"ana\" }, { to: \"luis\" }]
  ✗ no arguments
$work/mocks.peak:6:69: assert failed
6 | test \"no arguments\" { let m = mock Mailer { send: true }; twice(m); assert(m.close.calls.length == 2); }
  |                                                                     ^
  left:  1
  right: 2
  m.close.calls: [()]

0 passed, 4 failed
" '' test "$work/mocks.peak"
echo 'test "a" { loop { } }' > "$work/endless.peak"
check_case "timeout option" 1 "$work/endless.peak
  ✗ a
$work/endless.peak:1:12: runtime error: it took more than 40 ms
1 | test \"a\" { loop { } }
  |            ^

0 passed, 1 failed
" '' test --timeout 40 "$work/endless.peak"
cat > "$work/waits.peak" <<'E'
from "std/io" import { stdin };
test.timeout(50) "waits" { let line = stdin.read_line().await; }
test "reads" { assert(stdin.read_line().await!.or_else("end") == "hello"); }
E
{ sleep 0.4; echo hello; } | "$cli" test "$work/waits.peak" > "$work/out" && exit 1
if ! grep -q 'it took more than 50 ms' "$work/out" || ! grep -q '^1 passed, 1 failed' "$work/out"; then
    cat "$work/out" >&2
    echo "FAILED: timeout while reading" >&2
    exit 1
fi
echo "OK: timeout while reading"
cat > "$work/differences.peak" <<'E'
struct User { name: string, tags: string[] }
enum Shape { Empty, Circle(float), Rect(int, int) }
fn user(name: string) -> User { return User { name: name, tags: ["a"] }; }
test "field" { assert([user("a"), user("b")] == [user("a"), user("c")]); }
test "length" { assert([1, 2] == [1]); }
test "variant" { assert(Shape.Rect(1, 2) == Shape.Rect(1, 3)); }
test "other variant" { assert(Shape.Empty == Shape.Circle(1)); }
test "option" { assert([1][0] == None); }
test "equal" { assert(user("a\n") != user("a\n")); }
test "contains" { let list = [(1, 'x')]; assert(list.contains((2, 'x'))); }
E
check_case "differences between values" 1 "$work/differences.peak
  ✗ field
$work/differences.peak:4:16: assert failed
4 | test \"field\" { assert([user(\"a\"), user(\"b\")] == [user(\"a\"), user(\"c\")]); }
  |                ^
  [1].name: \"b\" != \"c\"
  ✗ length
$work/differences.peak:5:17: assert failed
5 | test \"length\" { assert([1, 2] == [1]); }
  |                 ^
  .length: 2 != 1
  ✗ variant
$work/differences.peak:6:18: assert failed
6 | test \"variant\" { assert(Shape.Rect(1, 2) == Shape.Rect(1, 3)); }
  |                  ^
  .Rect.1: 2 != 3
  ✗ other variant
$work/differences.peak:7:24: assert failed
7 | test \"other variant\" { assert(Shape.Empty == Shape.Circle(1)); }
  |                        ^
  left:  Shape.Empty
  right: Shape.Circle(1.0)
  ✗ option
$work/differences.peak:8:17: assert failed
8 | test \"option\" { assert([1][0] == None); }
  |                 ^
  left:  Some(1)
  right: None
  ✗ equal
$work/differences.peak:9:16: assert failed
9 | test \"equal\" { assert(user(\"a\\n\") != user(\"a\\n\")); }
  |                ^
  left:  User { name: \"a\\n\", tags: [\"a\"] }
  right: User { name: \"a\\n\", tags: [\"a\"] }
  ✗ contains
$work/differences.peak:10:42: assert failed
10 | test \"contains\" { let list = [(1, 'x')]; assert(list.contains((2, 'x'))); }
   |                                          ^
  list: [(1, 'x')]

0 passed, 7 failed
" '' test "$work/differences.peak"

# The client only sees a cut connection, so the reason has to be in the log.
cat > "$work/cut.peak" <<'PEAK'
from "std/http" import { http, HttpError, Request, Response };
from "std/net" import { TcpListener, TcpStream };
async gen fn broken() yield string! string { yield "a"; fail "disk"; }
async fn handle(request: Request) -> Response ! HttpError { return Response.stream_text(broken()); }
using listener = TcpListener.bind("127.0.0.1", 0).await!;
let server = http.serve(listener, handle);
using stream = TcpStream.connect("127.0.0.1", listener.local.port).await!;
stream.write_text("GET /notes HTTP/1.1\r\nHost: x\r\n\r\n").await!;
const _ = stream.read_text().await;
listener.close();
server.await!;
PEAK
"$cli" "$work/cut.peak" 2> "$work/err"
grep -q 'ERROR GET /notes: The response was cut: disk$' "$work/err" || { cat "$work/err" >&2; exit 1; }
echo "OK: the log of a response that was cut"
