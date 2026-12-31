# Checks the command line, standard input and the examples. The language has
# its tests in tests/language and tests/errors.
set -eu
export NO_COLOR=1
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

# Each example must be formatted and give its output from source and bytecode.
# In name.case.out the case names the input in name.case.in.
for output in $(find tests/examples -name '*.out' | sort); do
    name=${output#tests/examples/}
    name=${name%.out}
    script=examples/${name%%.*}.cau
    input=/dev/null
    if [ -f "${output%.out}.in" ]; then input=${output%.out}.in; fi
    check_case "format $name" 0 '' '' fmt --check "$script"
    check_case "compile $name" 0 '' '' "$script" -o "$work/example.cb"
    for program in "$script" "$work/example.cb"; do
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

cat > "$work/read.cau" <<'EOF'
from "std/io" import { stdin, stdout };
let fallback = "guest";
stdout.write_line(stdin.read_line().await!.or_else(fallback))!;
EOF
printf '\n' | check_case "empty line" 0 '
' '' "$work/read.cau"
check_case "fallback at EOF" 0 'guest
' '' "$work/read.cau" < /dev/null
sed 's/!.or_else(fallback)/!!/' "$work/read.cau" > "$work/strict.cau"
check_case "required line" 1 '' "$work/strict.cau:3:43: runtime error: Expected a value but found None
3 | stdout.write_line(stdin.read_line().await!!)!;
  |                                           ^
" "$work/strict.cau" < /dev/null

printf 'let x = 1;\r\nlet total = price * 3;' > "$work/price.cau"
for command in check run; do
    set -- "$work/price.cau"
    if [ "$command" = check ]; then set -- check "$@"; fi
    check_case "unknown variable ($command)" 1 '' "$work/price.cau:2:13: error[C001]: Unknown variable 'price'
2 | let total = price * 3;
  |             ^~~~~
" "$@"
done

printf 'let x = 1' > "$work/end.cau"
check_case "missing semicolon at EOF" 1 '' "$work/end.cau:1:10: error[C100]: Expected ';'
1 | let x = 1
  |          ^
" check "$work/end.cau"

echo 'let x = 9223372036854775807 + 1;' > "$work/overflow.cau"
check_case "runtime overflow" 1 '' "$work/overflow.cau:1:29: runtime error: Integer overflow
1 | let x = 9223372036854775807 + 1;
  |                             ^
" "$work/overflow.cau"
# Previously limited to 4096 bytes of code, 256 variables and 256 functions.
awk 'BEGIN {
  print "from \"std/console\" import { console };"
  for (i = 0; i < 3000; i++) printf "fn f%d(n: int) -> int { return n + %d; }\n", i, i
  for (i = 0; i < 3000; i++) printf "let v%d = f%d(1);\n", i, i
  print "console.log(v0 + v255 + v256 + v2999)!;"
}' > "$work/large.cau"
check_case "compile a large program" 0 '' '' "$work/large.cau" -o "$work/large.cb"
for script in "$work/large.cau" "$work/large.cb"; do
    check_case "run a large program $script" 0 '3514
' '' "$script"
done
for arguments in "" help --help -h; do
    "$cli" $arguments > "$work/out"
    grep -q '^  cauce test \[path...\]' "$work/out" || { echo "FAILED: help ($arguments)" >&2; exit 1; }
    echo "OK: help ($arguments)"
done
check_case "help of a command" 0 'Look for errors without running the program. Also checks its tests.

Usage: cauce check <file>
' '' help check
check_case "help option of a command" 0 "$(cat "$work/out")
" '' check --help
check_case "check without a file" 2 '' "cauce: Expected one file. See 'cauce help check'
" check
check_case "unknown command" 2 '' "cauce: Unknown command. See 'cauce help'
" foo
check_case "unknown command with arguments" 2 '' "cauce: Unknown command or too many arguments. See 'cauce help'
" chek main.cau
check_case "unknown option" 2 '' "cauce: Unknown option. See 'cauce help'
" --bad
check_case "unknown test option" 2 '' "cauce: Unknown option or wrong value. See 'cauce help test'
" test --bad
check_case "unknown help topic" 2 '' "cauce: Unknown help topic. See 'cauce help'
" help bad
check_case "missing file" 1 '' 'missing.cau: I/O: Cannot open input file
' missing.cau

printf 'let cost = price * 3;' > "$work/color.cau"
unset NO_COLOR
export CLICOLOR_FORCE=1
check_case "colored source" 1 '' "$(printf '%s:1:12: \033[1;31merror[C001]\033[0m: Unknown variable '\''price'\''
1 | \033[1;35mlet\033[0m cost \033[36m=\033[0m \033[1;31mprice\033[0m \033[36m*\033[0m \033[33m3\033[0m;
  |            \033[1;31m^~~~~\033[0m' "$work/color.cau")
" check "$work/color.cau"
export NO_COLOR=1
check_case "NO_COLOR overrides forced color" 1 '' "$work/color.cau:1:12: error[C001]: Unknown variable 'price'
1 | let cost = price * 3;
  |            ^~~~~
" check "$work/color.cau"

printf 'from"std/console"import{console};\r\n\r\n\r\nlet x=007+2*(3-1);console . log ("a  b") !;console.log(x)!;' > "$work/raw.cau"
check_case "detect formatting differences" 1 '' "$work/raw.cau: fmt: Formatting required
" fmt --check "$work/raw.cau"
check_case "format a script" 0 'from "std/console" import { console };

let x = 007 + 2 * (3 - 1);
console.log("a  b")!;
console.log(x)!;
' '' fmt "$work/raw.cau"
cp "$work/out" "$work/formatted.cau"
check_case "format twice" 0 '' '' fmt --check "$work/formatted.cau"
check_case "formatted program" 0 'a  b
11
' '' "$work/formatted.cau"
check_case "original file preserved" 0 'a  b
11
' '' "$work/raw.cau"
cat > "$work/input.cau" <<'EOF'
from "std/io" import { stdin };
from "std/console" import { console as out };
fn find_line() -> string {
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
  out.log("read")!;
}
out.log(find_line())!;
EOF
printf 'one\ntwo\n\n\nlast\n' | check_case "condition reevaluation and loop return" 0 'read
read
last
' '' "$work/input.cau"

echo 'fn f(n: int) -> int { return f(n + 1); } let x = f(0);' > "$work/deep.cau"
check_case "unbounded recursion" 1 '' "$work/deep.cau:1:31: runtime error: Call depth exceeded
1 | fn f(n: int) -> int { return f(n + 1); } let x = f(0);
  |                               ^
  called from $work/deep.cau:1:31
  called from $work/deep.cau:1:31
  called from $work/deep.cau:1:31
  called from $work/deep.cau:1:31
  called from $work/deep.cau:1:31
  and 1995 more calls
" "$work/deep.cau"
printf '// top\nlet a=-1; // side\nif !true||a!=-2{ // open\na-=-(3);\n// own\n}\nfn f()->void{}\n' > "$work/comments.cau"
check_case "format comments and prefix operators" 0 '// top
let a = -1; // side
if !true || a != -2 { // open
  a -= -(3);
  // own
}
fn f() -> void {}
' '' fmt "$work/comments.cau"

printf 'let a = [\n1, 2, // two\n  // three\n3]; let b = [1,\n2];\n' > "$work/table.cau"
check_case "format a list with a value per line" 0 'let a = [
  1,
  2, // two
  // three
  3
];
let b = [1, 2];
' '' fmt "$work/table.cau"

cat > "$work/a.cau" <<'EOF'
from "./b.cau" import { x };
export let y = 1;
EOF
cat > "$work/b.cau" <<'EOF'
from "./a.cau" import { y };
export let x = 1;
EOF
cat > "$work/bad.cau" <<'EOF'
export let v = 1;
let z = v + w;
EOF
check_case "import cycle" 1 '' "$work/b.cau:1:6: error[C309]: Import cycle: './a.cau' already imports this file
1 | from \"./a.cau\" import { y };
  |      ^~~~~~~~~
" "$work/a.cau"
printf 'from "./bad.cau" import { v };\n' > "$work/error.cau"
check_case "error inside an import" 1 '' "$work/bad.cau:2:13: error[C001]: Unknown variable 'w'
2 | let z = v + w;
  |             ^
" "$work/error.cau"

cat > "$work/half.cau" <<'EOF'
export fn half(n: int) -> int {
  return 100 / n;
}
EOF
echo 'from "./half.cau" import { half }; half(4); half(0);' > "$work/error.cau"
check_case "runtime error inside an import" 1 '' "$work/half.cau:2:14: runtime error: Division by zero
2 |   return 100 / n;
  |              ^
  called from $work/error.cau:1:49
" "$work/error.cau"
check_case "compile a runtime error" 0 '' '' "$work/error.cau" -o "$work/error.cb"
check_case "position from bytecode" 1 '' "$work/half.cau:2:14: runtime error: Division by zero
  called from $work/error.cau:1:49
" "$work/error.cb"
printf 'CAU2\000\000\000N\002N\000/D' > "$work/bad.cb"
check_case "bytecode without positions" 1 '' "$work/bad.cb: runtime error (byte 7): Division by zero
" "$work/bad.cb"
printf 'CAU2\000\000\000N\002N\000/D\005\001\000\000\000CAUP' > "$work/bad.cb"
check_case "damaged position table" 1 '' "$work/bad.cb: runtime error (byte 7): Division by zero
" "$work/bad.cb"
printf 'CAU2\000\000\000N\002\377\000\000\000CAUP' > "$work/bad.cb"
check_case "position table longer than the file" 1 '' "$work/bad.cb: bytecode: Invalid position table
" "$work/bad.cb"

mkdir "$work/interfaces"
cat > "$work/interfaces/show.cau" <<'EOF'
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
cat > "$work/interfaces/user.cau" <<'EOF'
from "./show.cau" import { Show as Text };
export struct User { private name: string }
impl User { static fn new(name: string) -> Self { return Self { name: name }; } }
impl Text for User { fn show(this) -> string { return this.name; } }
EOF
cat > "$work/interfaces/leak.cau" <<'EOF'
from "./user.cau" import { User };
interface Leak { fn leak(this) -> string; }
impl Leak for User { fn leak(this) -> string { return this.name; } }
EOF
cat > "$work/interfaces/orphan.cau" <<'EOF'
from "./user.cau" import { User };
from "./show.cau" import { Show };
impl Show for string { fn show(this) -> string { return this; } }
EOF
cat > "$work/interfaces/own.cau" <<'EOF'
from "./user.cau" import { User };
impl User { fn more(this) -> int { return 1; } }
EOF
check_case "interfaces: leak" 1 '' "$work/interfaces/leak.cau:3:60: error[C267]: Field 'name' is private to 'User'
3 | impl Leak for User { fn leak(this) -> string { return this.name; } }
  |                                                            ^~~~
" "$work/interfaces/leak.cau"
check_case "interfaces: orphan" 1 '' "$work/interfaces/orphan.cau:3:15: error[C326]: This impl must be in the file that declares 'Show'
3 | impl Show for string { fn show(this) -> string { return this; } }
  |               ^~~~~~
" "$work/interfaces/orphan.cau"
check_case "interfaces: own" 1 '' "$work/interfaces/own.cau:2:6: error[C258]: 'impl' must be in the file that declares 'User'
2 | impl User { fn more(this) -> int { return 1; } }
  |      ^~~~
" "$work/interfaces/own.cau"

mkdir "$work/suite"
cat > "$work/suite/cart.cau" <<'E'
from "std/console" import { console };
export fn price(count: int) -> int { return count * 3; }
test "next to the code" { assert(price(2) == 6); }
console.log(price(1))!;
E
cat > "$work/suite/cart.test.cau" <<'E'
from "./cart.cau" import { price };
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
check_case "test files next to the code" 0 "$work/suite/cart.cau
  ✓ next to the code

1 passed
" '' test "$work/suite/cart.cau"
check_case "run ignores tests" 0 '3
' '' "$work/suite/cart.cau"
sed -i 's/^console.*//; s/^from "std.*//' "$work/suite/cart.cau"
check_case "test report" 1 "$work/suite/cart.cau
  ✓ next to the code
$work/suite/cart.test.cau
  Cart
    ✓ adds
    again
      ✓ starts over
      ✗ fails
$work/suite/cart.test.cau:9:20: assert failed: price of 3
9 |     test \"fails\" { assert(price(1) > total, \"price of {total}\"); }
  |                    ^
  left:  3
  right: 3
  ✗ propagates
$work/suite/cart.test.cau:12:44: runtime error: '4x' is not a valid int
12 | test \"propagates\" { let n = int.parse(\"4x\")?; }
   |                                            ^
  ✓ divides
  ✗ keeps going: expected it to stop with \"Division\"
  ✗ assert is not a stop
$work/suite/cart.test.cau:15:46: assert failed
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
$work/suite/cart.test.cau:22:61: assert failed
22 | test \"reads {text}\" for (text, n) in [(\"1\", 1), (\"2\", 3)] { assert(int.parse(text)! == n); }
   |                                                             ^
  left:  2
  right: 3
  ✗ empty: it has no cases

6 passed, 7 failed, 1 known failure, 2 skipped, 1 todo
" '' test "$work/suite"
check_case "test filter" 0 "$work/suite/cart.test.cau
  Cart
    again
      ✓ starts over

1 passed
" '' test --filter 'again starts' "$work/suite"
check_case "test filter without matches" 1 'No tests found
' '' test "$work/suite" --filter zzz
printf 'test "a" { }\ndescribe "g" { test.only "b" { } }\n' > "$work/only.cau"
check_case "test only" 0 "$work/only.cau
  g
    ✓ b

1 passed, 1 not run because of .only
" '' test "$work/only.cau"
check_case "test only in CI" 1 "$work/only.cau
  g
    ✓ b

1 passed, 1 not run because of .only
Remove .only before publishing the tests
" '' test --ci "$work/only.cau"
printf 'let x = y;\ntest "a" { }\n' > "$work/broken.cau"
check_case "test with a compile error" 1 "$work/broken.cau:1:9: error[C001]: Unknown variable 'y'
1 | let x = y;
  |         ^
0 passed, 1 file with errors
" '' test "$work/broken.cau"
cat > "$work/names.cau" <<'E'
struct A { only: int }
let test = A { only: 1 };
let describe = 2;
test.only = describe;
for (a, b) in [(1, "x"), (2, "y")] {
  assert(a < test.only, "second {b}");
}
E
check_case "test is a normal name" 1 '' "$work/names.cau:6:3: assert failed: second y
6 |   assert(a < test.only, \"second {b}\");
  |   ^
  left:  2
  right: 2
" "$work/names.cau"
printf 'fn assert(x: int) -> int { return x; }\nlet y = assert(4);\nassert(3);\n' > "$work/own.cau"
check_case "own assert" 0 '' '' "$work/own.cau"
printf 'test "a {b}" for (b, c) in [(1, 2)] {\n  assert(b < c);\n}\ntest.skip_if(true, "why") "x" stops "y" {}\ntest.todo "z";\n' > "$work/format.cau"
cat > "$work/input.cau" <<'EOF'
from "std/io" import { stdin };
from "std/console" import { console };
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
console.log("{lines} {size}")!;
EOF
# More input than fits in any fixed space, and one very long line.
if ! awk 'BEGIN { for (i = 0; i < 20000; i++) print "line of text"; for (i = 0; i < 100000; i++) printf "abc"; }' |
    "$cli" "$work/input.cau" | grep -qx '20001 540000'; then
    echo "FAILED: read a long input" >&2
    exit 1
fi
echo "OK: read a long input"

cat > "$work/log.cau" <<'EOF'
from "std/log" import { log };
log.debug("one");
log.warn("two", [("id", "7")]);
EOF
# The time changes, so only the shape of the line is checked.
check_log() {
    env $2 "$cli" "$work/log.cau" 2>&1 > "$work/out" |
        sed -E 's/^[0-9]{2}:[0-9]{2}:[0-9]{2} /TIME /; s/"20[0-9]{2}-[0-9]{2}-[0-9]{2}T[0-9:]{8}\.[0-9]{3}Z"/"TIME"/' > "$work/err"
    printf '%s\n' "$3" > "$work/expected_err"
    if [ -s "$work/out" ] || ! cmp -s "$work/expected_err" "$work/err"; then
        echo "FAILED: $1" >&2
        diff -u "$work/expected_err" "$work/err" >&2 || :
        exit 1
    fi
    echo "OK: $1"
}
check_log "log by default" "CAUCE_LOG= CAUCE_LOG_FORMAT=" 'TIME WARN  two id=7'
check_log "log every level" "CAUCE_LOG=debug CAUCE_LOG_FORMAT=text" 'TIME DEBUG one
TIME WARN  two id=7'
check_log "log as JSON" "CAUCE_LOG=warn CAUCE_LOG_FORMAT=json" '{"time":"TIME","level":"warn","message":"two","fields":{"id":"7"}}'
check_log "reject an unknown level" "CAUCE_LOG=all CAUCE_LOG_FORMAT=" 'TIME WARN  CAUCE_LOG has to be debug, info, warn, error or off
TIME WARN  two id=7'

cat > "$work/shift.cau" <<'EOF'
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
check_case "format a shift and fields named as keywords" 0 '' '' fmt --check "$work/shift.cau"

printf 'let a:int="x";\n' > "$work/types.cau"
check_case "format without checking the types" 0 'let a: int = "x";
' '' fmt "$work/types.cau"

check_case "format tests" 0 '' '' fmt --check "$work/format.cau"
cat > "$work/asserts.cau" <<'E'
from "std/console" import { console };
struct User { name: string, age: int }
impl User { fn adult(this) -> bool { return this.age >= 18; } }
let user = User { name: "Ana", age: 7 };
fn odd(n: int) -> int ! string { if n % 2 == 0 { fail "{n} is even"; } return n; }
fn greet() -> void { console.log("hi")!; }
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
check_case "failed asserts" 1 "$work/asserts.cau
  ✗ call
$work/asserts.cau:8:32: assert failed: part
8 | test \"call\" { let part = \"zz\"; assert(user.name.contains(part) || user.adult(), \"part\"); }
  |                                ^
  user.name: \"Ana\"
  part: \"zz\"
  user: User { name: \"Ana\", age: 7 }
  ✗ second part
$work/asserts.cau:9:51: assert failed
9 | test \"second part\" { assert(user.name == \"Ana\" && user.age > 10 && user.adult()); }
  |                                                   ^
  left:  7
  right: 10
  ✗ not
$work/asserts.cau:10:14: assert failed
10 | test \"not\" { assert(!(user.name.length > 2)); }
   |              ^
  user.name.length: 3
  ✗ close
$work/asserts.cau:11:16: assert failed
11 | test \"close\" { assert.close(0.5, 0.3, 0.1); }
   |                ^
  value:    0.5
  expected: 0.3
  margin:   0.1
  ✗ NaN is not close
$work/asserts.cau:12:27: assert failed
12 | test \"NaN is not close\" { assert.close(0.0 / 0, 1, 5); }
   |                           ^
  value:    NaN
  expected: 1.0
  margin:   5.0
  ✗ no error
$work/asserts.cau:13:19: assert failed: it returned a value instead of an error
13 | test \"no error\" { assert.fails(odd(3), \"is even\"); }
   |                   ^
  expected: \"is even\"
  ✗ another error
$work/asserts.cau:14:24: assert failed: it returned another error
14 | test \"another error\" { assert.fails(odd(2), \"is odd\"); }
   |                        ^
  expected: \"is odd\"
  actual:   \"2 is even\"
  ✗ no stop
$work/asserts.cau:15:18: assert failed: it did not stop
15 | test \"no stop\" { assert.stops(\"Division\") { divide(1, 1); } }
   |                  ^
  expected: \"Division\"
  ✗ another stop
$work/asserts.cau:16:23: assert failed: it stopped with another error
16 | test \"another stop\" { assert.stops(\"Overflow\") { divide(1, 0); } }
   |                       ^
  expected: \"Overflow\"
  actual:   \"Division by zero\"
  ✗ assert inside stops
$work/asserts.cau:17:50: assert failed
17 | test \"assert inside stops\" { assert.stops(\"x\") { assert(1 == 2); } }
   |                                                  ^
  left:  1
  right: 2
  ✗ prints
$work/asserts.cau:18:17: assert failed
18 | test \"prints\" { assert.prints(\"hello\") { greet(); } }
   |                 ^
  printed:  \"hi\\n\"
  expected: \"hello\"
  ✗ endless
$work/asserts.cau:19:30: runtime error: it took more than 50 ms
19 | test.timeout(50) \"endless\" { loop { } }
   |                              ^
  ✗ endless inside stops
$work/asserts.cau:20:60: runtime error: it took more than 50 ms
20 | test.timeout(50) \"endless inside stops\" { assert.stops() { loop { } } }
   |                                                            ^
  ✓ goes on

1 passed, 13 failed
" '' test "$work/asserts.cau"
cat > "$work/mocks.cau" <<'E'
interface Mailer { fn send(this, to: string) -> bool; fn close(this) -> void; }
fn twice<M: Mailer>(m: M) -> void { m.send("ana"); m.send("luis"); m.close(); }
test "no response" { let m = mock Mailer { }; twice(m); }
test "one response" { let m = mock Mailer { send: mock.each([true]) }; twice(m); }
test "count" { let m = mock Mailer { send: true }; twice(m); assert(m.send.calls.length == 1); }
test "no arguments" { let m = mock Mailer { send: true }; twice(m); assert(m.close.calls.length == 2); }
E
check_case "failed mocks" 1 "$work/mocks.cau
  ✗ no response
$work/mocks.cau:1:23: assert failed: Mailer.send was called without a response
1 | interface Mailer { fn send(this, to: string) -> bool; fn close(this) -> void; }
  |                       ^
  called from $work/mocks.cau:2:43
  called from $work/mocks.cau:3:52
  ✗ one response
$work/mocks.cau:1:23: assert failed: Mailer.send was called 2 times, but has 1 response
1 | interface Mailer { fn send(this, to: string) -> bool; fn close(this) -> void; }
  |                       ^
  called from $work/mocks.cau:2:58
  called from $work/mocks.cau:4:77
  ✗ count
$work/mocks.cau:5:62: assert failed
5 | test \"count\" { let m = mock Mailer { send: true }; twice(m); assert(m.send.calls.length == 1); }
  |                                                              ^
  left:  2
  right: 1
  m.send.calls: [{ to: \"ana\" }, { to: \"luis\" }]
  ✗ no arguments
$work/mocks.cau:6:69: assert failed
6 | test \"no arguments\" { let m = mock Mailer { send: true }; twice(m); assert(m.close.calls.length == 2); }
  |                                                                     ^
  left:  1
  right: 2
  m.close.calls: [{}]

0 passed, 4 failed
" '' test "$work/mocks.cau"
echo 'test "a" { loop { } }' > "$work/endless.cau"
check_case "timeout option" 1 "$work/endless.cau
  ✗ a
$work/endless.cau:1:12: runtime error: it took more than 40 ms
1 | test \"a\" { loop { } }
  |            ^

0 passed, 1 failed
" '' test --timeout 40 "$work/endless.cau"
cat > "$work/waits.cau" <<'E'
from "std/io" import { stdin };
test.timeout(50) "waits" { let line = stdin.read_line().await; }
test "reads" { assert(stdin.read_line().await!.or_else("end") == "hello"); }
E
{ sleep 0.4; echo hello; } | "$cli" test "$work/waits.cau" > "$work/out" && exit 1
if ! grep -q 'it took more than 50 ms' "$work/out" || ! grep -q '^1 passed, 1 failed' "$work/out"; then
    cat "$work/out" >&2
    echo "FAILED: timeout while reading" >&2
    exit 1
fi
echo "OK: timeout while reading"
cat > "$work/differences.cau" <<'E'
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
check_case "differences between values" 1 "$work/differences.cau
  ✗ field
$work/differences.cau:4:16: assert failed
4 | test \"field\" { assert([user(\"a\"), user(\"b\")] == [user(\"a\"), user(\"c\")]); }
  |                ^
  [1].name: \"b\" != \"c\"
  ✗ length
$work/differences.cau:5:17: assert failed
5 | test \"length\" { assert([1, 2] == [1]); }
  |                 ^
  .length: 2 != 1
  ✗ variant
$work/differences.cau:6:18: assert failed
6 | test \"variant\" { assert(Shape.Rect(1, 2) == Shape.Rect(1, 3)); }
  |                  ^
  .Rect.1: 2 != 3
  ✗ other variant
$work/differences.cau:7:24: assert failed
7 | test \"other variant\" { assert(Shape.Empty == Shape.Circle(1)); }
  |                        ^
  left:  Shape.Empty
  right: Shape.Circle(1.0)
  ✗ option
$work/differences.cau:8:17: assert failed
8 | test \"option\" { assert([1][0] == None); }
  |                 ^
  left:  Some(1)
  right: None
  ✗ equal
$work/differences.cau:9:16: assert failed
9 | test \"equal\" { assert(user(\"a\\n\") != user(\"a\\n\")); }
  |                ^
  left:  User { name: \"a\\n\", tags: [\"a\"] }
  right: User { name: \"a\\n\", tags: [\"a\"] }
  ✗ contains
$work/differences.cau:10:42: assert failed
10 | test \"contains\" { let list = [(1, 'x')]; assert(list.contains((2, 'x'))); }
   |                                          ^
  list: [(1, 'x')]

0 passed, 7 failed
" '' test "$work/differences.cau"
