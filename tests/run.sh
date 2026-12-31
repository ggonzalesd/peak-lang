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

invalid() {
    printf '%s\n' "$1" > "$work/error.cau"
    check_case "$1" 1 '' "$work/error.cau$2
" check "$work/error.cau"
}

check_case "example" 0 '42
' '' examples/example.cau
check_case "compile example" 0 '' '' examples/example.cau -o "$work/test.cb"
check_case "run example" 0 '42
' '' "$work/test.cb"
check_case "compile greeting" 0 '' '' examples/greeting.cau -o "$work/greeting.cb"
for script in examples/greeting.cau "$work/greeting.cb"; do
    check_case "check without I/O $script" 0 '' '' check "$script" < /dev/null
    printf 'Ana\r\n' | check_case "greeting $script" 0 'What is your name?
Ana
14
' 'Done
' "$script"
    check_case "end of input $script" 0 'What is your name?

14
' 'Done
' "$script" < /dev/null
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

invalid '123;' ':1:1: error[C286]: This expression has no effect
1 | 123;
  | ^~~'
invalid 'let x = "a" + 2;' ":1:13: error[C204]: Operator '+' expects two numbers or two strings
1 | let x = \"a\" + 2;
  |             ^"
invalid 'let x = y;' ":1:9: error[C001]: Unknown variable 'y'
1 | let x = y;
  |         ^"
invalid 'let x = 1 + ;' ':1:13: error[C104]: Expected an expression
1 | let x = 1 + ;
  |             ^'
invalid 'import { stdout } from "std/io";' ":1:1: error[C207]: Write imports as from \"module\" import { name };
1 | import { stdout } from \"std/io\";
  | ^~~~~~"
invalid 'from "std/io" import { console };' ":1:24: error[C203]: 'console' belongs to 'std/console'
1 | from \"std/io\" import { console };
  |                        ^~~~~~~"
invalid 'let x = 9223372036854775808;' ':1:9: error[C003]: Integer out of range
1 | let x = 9223372036854775808;
  |         ^~~~~~~~~~~~~~~~~~~'
invalid 'let x = "oops' ':1:9: error[C004]: Unterminated string
1 | let x = "oops
  |         ^~~~~'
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
printf 'CAU2\000\000\000+' > "$work/bad.cb"
check_case "stack underflow" 1 '' "$work/bad.cb: verify (byte 3): Stack underflow
" check "$work/bad.cb"
printf 'CAU2\000\000\000N' > "$work/bad.cb"
check_case "truncated operand" 1 '' "$work/bad.cb: verify (byte 3): Truncated integer
" check "$work/bad.cb"
printf 'CAU2\004q\002\002\000Q\002\002\002d\002\040\041d\002\037\041\000\000Swords\000WDL\001' > "$work/bad.cb"
check_case "verify before printing" 1 '' "$work/bad.cb: verify (byte 28): Uninitialized variable
" "$work/bad.cb"
printf 'CAU1' > "$work/bad.cb"
check_case "reject the previous bytecode version" 1 '' "$work/bad.cb: bytecode: Unsupported bytecode version, compile the source again
" check "$work/bad.cb"
printf 'CAU2\001Q\001\040\000\000' > "$work/bad.cb"
check_case "reject an enum nested in itself without a record" 1 '' "$work/bad.cb: verify (byte 1): Enum nesting limit exceeded
" check "$work/bad.cb"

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
check_case "invalid usage" 2 '' 'Usage: cauce [check] file | cauce source -o output | cauce fmt [--check] file | cauce test [--filter text] [--ci] [path...]
' check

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
check_case "format arithmetic" 0 '' '' fmt --check examples/example.cau
check_case "formatted example" 0 '' '' fmt --check examples/greeting.cau

check_case "formatted branches" 0 '' '' fmt --check examples/branches.cau
check_case "compile branches" 0 '' '' examples/branches.cau -o "$work/branches.cb"
for script in examples/branches.cau "$work/branches.cb"; do
    printf 'Ada\n' | check_case "else if $script" 0 'Welcome back, Ada!
' '' "$script"
    printf '\n' | check_case "Some empty $script" 0 'Hello, stranger!
' '' "$script"
    printf 'Grace' | check_case "else $script" 0 'Grace
' '' "$script"
    check_case "None $script" 0 'No input
' '' "$script" < /dev/null
done

cat > "$work/calls.cau" <<'EOF'
from "std/console" import { console };
fn factorial(n: int) -> int {
  if n <= 1 {
    return 1;
  }
  return n * factorial(n - 1);
}
fn larger(a: int, b: int) -> bool {
  return a > b;
}
let n = 5;
console.log(factorial(n))!;
console.log(larger(n, 4))!;
console.log(n)!;
EOF
check_case "recursive calls and local slots" 0 '120
true
5
' '' "$work/calls.cau"

invalid 'if 1 {}' ':1:6: error[C216]: Expected a bool condition
1 | if 1 {}
  |      ^'
invalid 'if true { let x = 1; } let y = x;' ":1:32: error[C001]: Unknown variable 'x'
1 | if true { let x = 1; } let y = x;
  |                                ^"
invalid 'fn f() -> int { if true { return 1; } }
let x = 1;' ":2:1: error[C222]: Missing return in 'f'
2 | let x = 1;
  | ^~~"
check_case "formatted loops" 0 '' '' fmt --check examples/loops.cau
check_case "compile loops" 0 '' '' examples/loops.cau -o "$work/loops.cb"
for script in examples/loops.cau "$work/loops.cb"; do
    check_case "nested loop exits $script" 0 '0
2
3
12
' '' "$script"
done

cat > "$work/ranges.cau" <<'EOF'
from "std/io" import { stdin };
from "std/console" import { console };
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
let limit = 3;
for i in limit..limit {
  console.log(99)!;
}
for i in 5..=limit {
  console.log(99)!;
}
for i in 9223372036854775807..=9223372036854775807 {
  console.log(i)!;
}
for limit < 3 {
  console.log(99)!;
}
for stdin.read_line().await!.or_else("") != "" {
  console.log("read")!;
}
console.log(find_line())!;
EOF
printf 'one\ntwo\n\n\nlast\n' | check_case "condition reevaluation and loop return" 0 '9223372036854775807
read
read
last
' '' "$work/ranges.cau"
invalid 'break;' ":1:1: error[C225]: 'break' outside a loop
1 | break;
  | ^~~~~"
invalid 'loop { continue; break; }' ':1:18: error[C214]: Unreachable statement
1 | loop { continue; break; }
  |                  ^~~~~'
invalid 'for i in 0..2 {} let x = i;' ":1:26: error[C001]: Unknown variable 'i'
1 | for i in 0..2 {} let x = i;
  |                          ^"
invalid 'loop {} let x = 1;' ':1:9: error[C214]: Unreachable statement
1 | loop {} let x = 1;
  |         ^~~'

cat > "$work/labels.cau" <<'EOF'
from "std/console" import { console };

'step: for i in 1..=4 {
  loop {
    for j in 0..2 {
      if i == 2 {
        continue 'step;
      }
      if i == 4 {
        break 'step;
      }
      console.log(i)!;
      break;
    }
    break;
  }
  console.log(10 + i)!;
}

'step: loop {
  loop {
    break 'step;
  }
}
console.log(99)!;
EOF
check_case "format labels" 0 '' '' fmt --check "$work/labels.cau"
check_case "compile labels" 0 '' '' "$work/labels.cau" -o "$work/labels.cb"
for script in "$work/labels.cau" "$work/labels.cb"; do
    check_case "target outer loop $script" 0 '1
11
3
13
99
' '' "$script"
done
invalid "loop { break 'gone; }" ":1:14: error[C227]: Unknown loop label 'gone'
1 | loop { break 'gone; }
  |              ^~~~~"
invalid "'a: loop { 'a: loop {} }" ":1:12: error[C226]: Duplicate loop label 'a'
1 | 'a: loop { 'a: loop {} }
  |            ^~"
printf 'CAU2\000\000\000P\002K\001' > "$work/bad.cb"
check_case "invalid outer loop distance" 1 '' "$work/bad.cb: verify (byte 5): Invalid loop distance
" check "$work/bad.cb"

check_case "format enums" 0 '' '' fmt --check examples/enums.cau
check_case "compile enums" 0 '' '' examples/enums.cau -o "$work/enums.cb"
for script in examples/enums.cau "$work/enums.cb"; do
    check_case "enum arguments and returns $script" 0 'Hello
0
1
2
Done
Off
Bye
' '' "$script"
done

invalid 'enum E { A, A }' ":1:13: error[C231]: Duplicate variant 'A'
1 | enum E { A, A }
  |             ^"
invalid 'enum E { A } let x = E.B;' ":1:24: error[C233]: Unknown variant of 'E'
1 | enum E { A } let x = E.B;
  |                        ^"
invalid 'enum E { A(int) } let x = E.A(true);' ':1:35: error[C234]: Wrong variant payload type
1 | enum E { A(int) } let x = E.A(true);
  |                                   ^'
invalid 'enum E { A } enum F { A } if let E.A = F.A {}' ":1:44: error[C237]: Pattern expects 'E'
1 | enum E { A } enum F { A } if let E.A = F.A {}
  |                                            ^"
invalid 'enum E { A(int) } if let E.A(x) = E.A(1) {} let y = x;' ":1:53: error[C001]: Unknown variable 'x'
1 | enum E { A(int) } if let E.A(x) = E.A(1) {} let y = x;
  |                                                     ^"
printf 'CAU2\001Q\001\000\000\000Z\040\001' > "$work/bad.cb"
check_case "unknown bytecode variant" 1 '' "$work/bad.cb: verify (byte 6): Unknown enum variant
" check "$work/bad.cb"

check_case "format results" 0 '' '' fmt --check examples/results.cau
check_case "compile results" 0 '' '' examples/results.cau -o "$work/results.cb"
for script in examples/results.cau "$work/results.cb"; do
    prefix='6
Expected a positive number
42
7
'
    check_case "Ok None $script" 0 "${prefix}EOF
" '' "$script" < /dev/null
    printf '\n' | check_case "Ok Some empty $script" 0 "${prefix}
" '' "$script"
    printf '\000' | check_case "typed read error $script" 0 "${prefix}Invalid input or line too long
" '' "$script"
done

cat > "$work/propagate.cau" <<'EOF'
from "std/console" import { console };
enum Problem { Missing, Bad(int) }
fn convert(value: Result<int, Problem>) -> Result<bool, Problem> {
  loop {
    if true {
      return Ok(10 + value? > 10);
    }
  }
}
fn present(value: Option<bool>) -> Option<int> {
  let flag = value?;
  return Some(1);
}
fn fallback() -> int {
  console.log("fallback")!;
  return 77;
}
let a: Option<int> = None;
let b: Result<int, Problem> = Err(Problem.Bad(5));
let c: Result<Option<int>, string> = Ok(None);
if let None = c! {
  console.log("nested")!;
}
if let Err(problem) = convert(b) {
  if let Problem.Bad(code) = problem {
    console.log(code)!;
  }
}
console.log(convert(Ok(1))!)!;
console.log(present(None) catch 0)!;
console.log(present(Some(1 == 2))!)!;
console.log(Some(12) catch fallback())!;
console.log(a.or_else(fallback()))!;
console.log(b catch err {
  let n = 3;
  n + 1
})!;
EOF
check_case "typed propagation and lazy recovery" 0 'nested
5
true
0
1
12
fallback
77
4
' '' "$work/propagate.cau"

cat > "$work/recover.cau" <<'EOF'
from "std/console" import { console };
fn read_value(value: Result<int, string>) -> int {
  return 5 + (value catch err {
    return 81;
  });
}
console.log(1 + read_value(Err("missing")))!;
console.log(read_value(Ok(3)))!;
EOF
check_case "early return in a fallback" 0 '82
8
' '' "$work/recover.cau"
invalid 'let n = Some(1)?;' ':1:16: error[C240]: Incompatible propagation target
1 | let n = Some(1)?;
  |                ^'
invalid 'let n = Some(1) catch "no";' ':1:27: error[C209]: Fallback must match the success type
1 | let n = Some(1) catch "no";
  |                           ^'
invalid 'fn f(x: Result<int, int>) -> Result<int, string> { return Ok(x?); }' ':1:63: error[C240]: Incompatible propagation target
1 | fn f(x: Result<int, int>) -> Result<int, string> { return Ok(x?); }
  |                                                               ^'
printf 'CAU2\000\000\000r' > "$work/bad.cb"
check_case "read requires registered enum types" 1 '' "$work/bad.cb: verify (byte 3): Invalid input signature
" check "$work/bad.cb"
printf 'CAU2\001q\002\001\000\000\000Z\040\001c\000\005' > "$work/bad.cb"
check_case "reject truncated recovery" 1 '' "$work/bad.cb: verify (byte 10): Invalid fallback length
" check "$work/bad.cb"

cat > "$work/fallible.cau" <<'EOF'
from "std/console" import { console };
enum Problem { Missing, Bad(int) }
fn parse(n: int) -> Result<int, Problem> {
  if n == 0 {
    return Err(Problem.Bad(n));
  }
  return Ok(n);
}
fn compute(n: int) -> int ! Problem {
  let value = parse(n)?;
  for i in 1..=3 {
    if i == value {
      fail Problem.Missing;
    }
  }
  return value * 2;
}
fn recover(n: int) -> int ! string {
  return compute(n) catch problem {
    fail "Rejected";
  };
}
let result: Result<int, Problem> = compute(0);
if let Err(problem) = result {
  if let Problem.Bad(code) = problem {
    console.log(code)!;
  }
}
console.log(compute(4)!)!;
console.log(recover(2) catch 99)!;
EOF
check_case "compile fallible signature" 0 '' '' "$work/fallible.cau" -o "$work/fallible.cb"
for script in "$work/fallible.cau" "$work/fallible.cb"; do
    check_case "short result syntax $script" 0 '0
8
99
' '' "$script"
done
invalid 'fail 1;' ":1:1: error[C242]: Use fail inside a function declared with '-> T ! E'
1 | fail 1;
  | ^~~~"
invalid 'fn f() -> int ! string { fail 1; }' ':1:32: error[C243]: Wrong failure type
1 | fn f() -> int ! string { fail 1; }
  |                                ^'
invalid 'fn f() -> int ! int { return "x"; }' ':1:33: error[C218]: Wrong return type
1 | fn f() -> int ! int { return "x"; }
  |                                 ^'

cat > "$work/match.cau" <<'EOF'
from "std/console" import { console };

fn read_once() -> Result<Option<int>, string> {
  console.log("read")!;
  return Ok(Some(7));
}

fn parse(input: Result<Option<int>, string>) -> int ! string {
  return match input {
    .Ok(item) => match item {
      .None => 0,
      .Some(n) => {
        let twice = n * 2;
        twice
      },
    },
    .Err(message) => {
      fail message;
    },
  };
}

console.log(1 + parse(read_once())!)!;
console.log(parse(Ok(None))!)!;
console.log(parse(Err("failed")) catch 42)!;
console.log(match Some(3) {
  .Some(n) => n,
  .None => 9223372036854775807 + 1,
})!;
EOF
check_case "format nested match" 0 '' '' fmt --check "$work/match.cau"
check_case "compile match" 0 '' '' "$work/match.cau" -o "$work/match.cb"
for script in "$work/match.cau" "$work/match.cb"; do
    check_case "match dispatch $script" 0 'read
15
0
42
3
' '' "$script"
done
invalid 'let n = match Some(1) { .Some(x) => x };' ":1:39: error[C249]: Missing match arm 'None'
1 | let n = match Some(1) { .Some(x) => x };
  |                                       ^"
invalid 'let n = match Some(1) { .None => 0, .None => 1 };' ":1:37: error[C247]: Duplicate match arm 'None'
1 | let n = match Some(1) { .None => 0, .None => 1 };
  |                                     ^"
invalid 'let n = match Some(1) { .Some(x) => x, .None => "a" };' ':1:49: error[C248]: Match arms must produce the same type
1 | let n = match Some(1) { .Some(x) => x, .None => "a" };
  |                                                 ^~~'
invalid 'let x = match Some(1) { .None => 0, .Some(n) => n }; let y = n;' ":1:62: error[C001]: Unknown variable 'n'
1 | let x = match Some(1) { .None => 0, .Some(n) => n }; let y = n;
  |                                                              ^"
cat > "$work/match_loop.cau" <<'EOF'
from "std/console" import { console };
for i in 1..=3 {
  let value = 10 + match Some(i) {
    .Some(n) => {
      if n == 2 {
        continue;
      }
      n
    },
    .None => 0,
  };
  console.log(value)!;
}
EOF
check_case "match unwinds partial operands on continue" 0 '11
13
' '' "$work/match_loop.cau"
# A two-variant enum, a constructor, then two boolean arms for tag zero.
printf 'CAU2\001Q\002\000\000\000\000Z\040\000j\003\010\000\000\001T\000\000\001B' > "$work/bad.cb"
check_case "reject duplicate bytecode match tags" 1 '' "$work/bad.cb: verify (byte 16): Invalid match variant
" check "$work/bad.cb"

check_case "format nested structs" 0 '' '' fmt --check examples/structs.cau
check_case "compile nested structs" 0 '' '' examples/structs.cau -o "$work/structs.cb"
for script in examples/structs.cau "$work/structs.cb"; do
  check_case "nested struct payload $script" 0 'Hello
Hello
Hello
Bye
' '' "$script"
done

cat > "$work/fields.cau" <<'EOF'
from "std/console" import { console };

struct Pair {
  first: int,
  second: int,
}

struct Box {
  item: Option<Pair>,
}

fn trace(n: int) -> int {
  console.log(n)!;
  return n;
}

let box = Box {
  item: Some(Pair {
    second: trace(2),
    first: trace(1),
  }),
};
console.log(box.item!.first)!;
console.log(box.item!.second)!;
EOF
check_case "field evaluation order and optional struct" 0 '2
1
1
2
' '' "$work/fields.cau"
invalid 'struct P { x: int } let p = P {};' ":1:32: error[C254]: Missing field 'x'
1 | struct P { x: int } let p = P {};
  |                                ^"
invalid 'struct P { x: int } let p = P { x: 1, x: 2 };' ":1:40: error[C252]: Duplicate field 'x'
1 | struct P { x: int } let p = P { x: 1, x: 2 };
  |                                        ^"
invalid 'struct P { x: int } let p = P { y: 1 };' ":1:33: error[C251]: Unknown field 'y' of 'P'
1 | struct P { x: int } let p = P { y: 1 };
  |                                 ^"
invalid 'struct P { x: int } let p = P { x: true };' ":1:41: error[C253]: Wrong type for field 'x'
1 | struct P { x: int } let p = P { x: true };
  |                                         ^"
invalid 'struct P { x: int } let p = P { x: 1 }.y;' ":1:40: error[C251]: Unknown field 'y' of 'P'
1 | struct P { x: int } let p = P { x: 1 }.y;
  |                                        ^"

cat > "$work/collect.cau" <<'EOF'
from "std/console" import { console };

struct Item {
  value: int,
}

struct Pair {
  left: Item,
  right: Item,
}

fn churn(saved: Item) -> Item {
  for i in 0..1000000 {
    let temporary = Item {
      value: i,
    };
    let alias = temporary;
    if i == 999999 {
      console.log(alias.value)!;
    }
  }
  return saved;
}

let original = Item {
  value: 42,
};
let alias = original;
let retained = Some(Pair {
  left: original,
  right: alias,
});
let result = Pair {
  left: Item {
    value: 7,
  },
  right: churn(Item {
    value: 9,
  }),
};
console.log(result.left.value)!;
console.log(result.right.value)!;
console.log(retained!.left.value)!;
console.log(retained!.right.value)!;
EOF
check_case "collect a million temporary records while preserving aliases and operands" 0 '999999
7
9
42
42
' '' "$work/collect.cau"

check_case "format anonymous signatures" 0 '' '' fmt --check examples/anonymous.cau
check_case "compile anonymous signatures" 0 '' '' examples/anonymous.cau -o "$work/anonymous.cb"
for script in examples/anonymous.cau "$work/anonymous.cb"; do
  check_case "nested anonymous return and parameter $script" 0 'Ada
42
true
' '' "$script"
done

cat > "$work/shapes.cau" <<'EOF'
from "std/console" import { console };

fn trace(n: int) -> int {
  console.log(n)!;
  return n;
}

let a = struct {
  z: trace(2),
  a: trace(1)
};
let b = struct {
  a: 3,
  z: 4
};
let selected = match Some(a) {
  .Some(value) => value,
  .None => b
};
console.log(selected.a)!;
console.log(selected.z)!;
let typed: struct {
  maybe: Option<int>
} = struct {
  maybe: None
};
let boxed: Option<struct {
  z: int,
  a: int
}> = Some(b);
console.log(boxed!.z)!;
EOF
check_case "format generic field types" 0 '' '' fmt --check "$work/shapes.cau"
check_case "reuse layouts without reordering expressions" 0 '2
1
1
2
4
' '' "$work/shapes.cau"
invalid 'let n = struct { x: 1, x: 2 };' ":1:24: error[C252]: Duplicate field 'x'
1 | let n = struct { x: 1, x: 2 };
  |                        ^"
invalid 'let n: struct { x: int } = struct { x: "a" };' ":1:45: error[C241]: Wrong initializer type
1 | let n: struct { x: int } = struct { x: \"a\" };
  |                                             ^"
invalid 'let n: struct { x: int } = struct { x: 1, y: 2 };' ":1:49: error[C241]: Wrong initializer type
1 | let n: struct { x: int } = struct { x: 1, y: 2 };
  |                                                 ^"
invalid 'struct P { x: int } let p: P = struct { x: 1 };' ":1:47: error[C241]: Wrong initializer type
1 | struct P { x: int } let p: P = struct { x: 1 };
  |                                               ^"
invalid 'let n = struct { x: 1 }.y;' ":1:25: error[C251]: Unknown field 'y' of anonymous struct
1 | let n = struct { x: 1 }.y;
  |                         ^"

check_case "format methods" 0 '' '' fmt --check examples/methods.cau
check_case "compile methods" 0 '' '' examples/methods.cau -o "$work/methods.cb"
for script in examples/methods.cau "$work/methods.cb"; do
  check_case "bound, explicit and chained method calls $script" 0 '12
12
48
25
' '' "$script"
done

cat > "$work/owners.cau" <<'EOF'
from "std/console" import { console };

struct A { n: int }
struct B { n: int }

fn read() -> int { return 0; }
impl A {
  fn read(this) -> int { return this.n; }
  fn shadow(this, n: int) -> int { return this.n + n; }
}
impl B {
  fn read(this) -> int ! string { return this.n + 1; }
}

let a = A { n: 2 };
let b = B { n: 2 };
console.log(read())!;
console.log(a.read())!;
console.log(b.read()!)!;
console.log(a.shadow(7))!;
EOF
check_case "method namespaces, fallibility and shadowing" 0 '0
2
3
9
' '' "$work/owners.cau"
invalid 'impl Unknown {}' ":1:6: error[C258]: Expected a struct or an enum after 'impl'
1 | impl Unknown {}
  |      ^~~~~~~"
invalid 'struct A { x: int } impl A { fn x() -> int { return 0; } }' ":1:33: error[C257]: Method 'x' conflicts with a field
1 | struct A { x: int } impl A { fn x() -> int { return 0; } }
  |                                 ^"
invalid 'struct A { x: int } let v = A { x: 1 }.missing();' ":1:40: error[C256]: Unknown method 'missing' of 'A'
1 | struct A { x: int } let v = A { x: 1 }.missing();
  |                                        ^~~~~~~"
invalid 'struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let n = A.get(struct { x: 1 });' ":1:100: error[C210]: Wrong type for argument 1 of 'get'
1 | struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let n = A.get(struct { x: 1 });
  |                                                                                                    ^"
invalid 'struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let n = struct { x: 1 }.get();' ":1:95: error[C251]: Unknown field 'get' of anonymous struct
1 | struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let n = struct { x: 1 }.get();
  |                                                                                               ^~~"
invalid 'struct A { x: int } impl A { static fn read() -> int { return this.x; } }' ":1:63: error[C260]: No 'this' receiver in this function
1 | struct A { x: int } impl A { static fn read() -> int { return this.x; } }
  |                                                               ^~~~"
invalid 'struct A { x: int } impl A { static fn read() -> int { return x; } }' ":1:63: error[C001]: Unknown variable 'x'
1 | struct A { x: int } impl A { static fn read() -> int { return x; } }
  |                                                               ^"
invalid 'struct A { x: int } impl A { static fn zero() -> int { return 0; } } let n = A { x: 1 }.zero();' ":1:89: error[C259]: Call 'A.zero' on the type
1 | struct A { x: int } impl A { static fn zero() -> int { return 0; } } let n = A { x: 1 }.zero();
  |                                                                                         ^~~~"
invalid 'struct A { x: int } impl A { fn bad(this, x: int, this) -> int { return x; } }' ":1:51: error[C261]: 'this' must be the first parameter of an impl function
1 | struct A { x: int } impl A { fn bad(this, x: int, this) -> int { return x; } }
  |                                                   ^~~~"
invalid 'struct A { x: int } impl A { fn bad(this: A) -> int { return 0; } }' ":1:41: error[C262]: The type of 'this' is inferred from impl
1 | struct A { x: int } impl A { fn bad(this: A) -> int { return 0; } }
  |                                         ^"
invalid 'fn bad(this) -> int { return 0; }' ":1:8: error[C261]: 'this' must be the first parameter of an impl function
1 | fn bad(this) -> int { return 0; }
  |        ^~~~"

cat > "$work/references.cau" <<'EOF'
from "std/console" import { console };

struct Rectangle {
  width: int,
  height: int,
}

impl Rectangle {
  fn area(this) -> int {
    return this.width * this.height;
  }

  fn times(this, n: int) -> int {
    return this.area() * n;
  }
}

fn bound() -> int {
  let area = Rectangle { width: 3, height: 4 }.area;
  let copy = area;
  let times = Rectangle { width: 5, height: 2 }.times;
  for i in 0..5000 {
    let temporary = Rectangle { width: i, height: i };
    let borrowed = temporary.area;
  }
  return copy() + times(2);
}

let rect2 = Rectangle { width: 5, height: 6 };
let area = Rectangle.area;
console.log(area(rect2))!;
console.log(bound())!;
let make = Rectangle.area;
console.log(make(Rectangle { width: 2, height: 4 }))!;
EOF
check_case "compile method references" 0 '' '' "$work/references.cau" -o "$work/references.cb"
for script in "$work/references.cau" "$work/references.cb"; do
  check_case "preserve receivers across collection and copies $script" 0 '30
32
8
' '' "$script"
done
invalid 'struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let a = A { x: 1 }; let get = a.get; let n = get(a);' ":1:120: error[C263]: Bound method 'get' already has a receiver
1 | struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let a = A { x: 1 }; let get = a.get; let n = get(a);
  |                                                                                                                        ^"
invalid 'struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let get = A.get; let n = get(3);' ":1:101: error[C210]: Wrong type for argument 1 of 'get'
1 | struct A { x: int } impl A { fn get(this) -> int { return this.x; } } let get = A.get; let n = get(3);
  |                                                                                                     ^"
invalid 'struct A { x: int } impl A { fn read() -> int { return 0; } }' ":1:38: error[C264]: Expected 'this' first in 'read' or declare 'static fn'
1 | struct A { x: int } impl A { fn read() -> int { return 0; } }
  |                                      ^"
invalid 'struct A { x: int } impl A { fn read(x: int) -> int { return 0; } }' ":1:38: error[C264]: Expected 'this' first in 'read' or declare 'static fn'
1 | struct A { x: int } impl A { fn read(x: int) -> int { return 0; } }
  |                                      ^"
invalid 'struct A { x: int } impl A { static fn read(this) -> int { return 0; } }' ":1:45: error[C265]: A static function cannot receive 'this'
1 | struct A { x: int } impl A { static fn read(this) -> int { return 0; } }
  |                                             ^~~~"

cat > "$work/self.cau" <<'EOF'
from "std/console" import { console };

struct A { x: int }
struct B { x: int }

impl A {
  static fn make(x: int) -> Self { return Self { x: x }; }
  fn add(this, other: Self) -> Self { return Self.make(this.x + other.x); }
}

impl B {
  static fn make(x: int) -> Option<Self> { return Some(Self { x: x }); }
}

console.log(A.make(3).add(A.make(4)).x)!;
console.log(B.make(9)!.x)!;
EOF
check_case "resolve Self per impl and in generic arguments" 0 '7
9
' '' "$work/self.cau"
invalid 'fn bad() -> Self { return 0; }' ":1:13: error[C266]: 'Self' requires an enclosing impl
1 | fn bad() -> Self { return 0; }
  |             ^~~~"
invalid 'let v = Self.make(1);' ":1:9: error[C266]: 'Self' requires an enclosing impl
1 | let v = Self.make(1);
  |         ^~~~"
invalid 'struct A { x: int } struct B { x: int } impl A { static fn bad(v: Self) -> Self { return v; } } let n = A.bad(B { x: 1 });' ":1:121: error[C210]: Wrong type for argument 1 of 'bad'
1 | struct A { x: int } struct B { x: int } impl A { static fn bad(v: Self) -> Self { return v; } } let n = A.bad(B { x: 1 });
  |                                                                                                                         ^"

check_case "format account access" 0 '' '' fmt --check examples/account.cau
check_case "compile account access" 0 '' '' examples/account.cau -o "$work/account.cb"
for script in examples/account.cau "$work/account.cb"; do
  check_case "private construction and shared writes $script" 0 'Ada Lovelace
100
true
70
30
false
' '' "$script"
done

cat > "$work/readonly.cau" <<'EOF'
from "std/console" import { console };

struct Settings {
  dark: bool,
}

struct User {
  readonly settings: Settings,
}

let settings = Settings { dark: false };
let user = User { settings: settings };
user.settings.dark = true;
console.log(settings.dark)!;
let data = struct { n: 2 };
let alias = data;
alias.n = data.n + 3;
console.log(data.n)!;
EOF
check_case "readonly protects the slot and aliases share writable fields" 0 'true
5
' '' "$work/readonly.cau"
invalid 'struct A { readonly x: int } let a = A { x: 1 }; a.x = 3;' ":1:52: error[C271]: Cannot assign to readonly field 'x'
1 | struct A { readonly x: int } let a = A { x: 1 }; a.x = 3;
  |                                                    ^"
invalid 'struct A { readonly x: int } impl A { fn set(this) -> int { this.x = 2; return 0; } }' ":1:66: error[C271]: Cannot assign to readonly field 'x'
1 | struct A { readonly x: int } impl A { fn set(this) -> int { this.x = 2; return 0; } }
  |                                                                  ^"
invalid 'struct A { x: int } let a = A { x: 1 }; a.x = true;' ":1:51: error[C253]: Wrong type for field 'x'
1 | struct A { x: int } let a = A { x: 1 }; a.x = true;
  |                                                   ^"
invalid 'struct A { private x: int } let a = A { x: 1 };' ":1:37: error[C268]: Only impl A can construct this struct
1 | struct A { private x: int } let a = A { x: 1 };
  |                                     ^"
invalid 'struct A { private x: int } fn read(a: A) -> int { return a.x; }' ":1:61: error[C267]: Field 'x' is private to 'A'
1 | struct A { private x: int } fn read(a: A) -> int { return a.x; }
  |                                                             ^"
invalid 'struct A { private x: int } fn set(a: A) -> int { a.x = 3; return 3; }' ":1:53: error[C267]: Field 'x' is private to 'A'
1 | struct A { private x: int } fn set(a: A) -> int { a.x = 3; return 3; }
  |                                                     ^"
invalid 'struct A { x: int } impl A { private fn read(this) -> int { return this.x; } } let f = A.read;' ":1:90: error[C269]: Method 'read' is private to 'A'
1 | struct A { x: int } impl A { private fn read(this) -> int { return this.x; } } let f = A.read;
  |                                                                                          ^~~~"
invalid 'struct A { x: int } impl A { private fn read(this) -> int { return this.x; } } let a = A { x: 3 }; let n = a.read();' ":1:110: error[C269]: Method 'read' is private to 'A'
1 | struct A { x: int } impl A { private fn read(this) -> int { return this.x; } } let a = A { x: 3 }; let n = a.read();
  |                                                                                                              ^~~~"
invalid 'struct A { x: int } impl A { private static fn zero() -> int { return 0; } } let n = A.zero();' ":1:88: error[C269]: Method 'zero' is private to 'A'
1 | struct A { x: int } impl A { private static fn zero() -> int { return 0; } } let n = A.zero();
  |                                                                                        ^~~~"
invalid 'struct A { private x: int } struct B { x: int } impl B { fn get(this, a: A) -> int { return a.x; } }' ":1:95: error[C267]: Field 'x' is private to 'A'
1 | struct A { private x: int } struct B { x: int } impl B { fn get(this, a: A) -> int { return a.x; } }
  |                                                                                               ^"

printf 'CAU2\000\000\000w' > "$work/bad.cb"
check_case "reject missing field write operands" 1 '' "$work/bad.cb: verify (byte 3): Missing field assignment operands
" check "$work/bad.cb"
printf 'CAU2\001R\001\001\000\000N\000F\040\000Tw\000' > "$work/bad.cb"
check_case "reject mismatched field write bytecode" 1 '' "$work/bad.cb: verify (byte 12): Invalid field assignment
" check "$work/bad.cb"

invalid 'from "std/console" import { console }; let console = struct { n: 1 }; console.log(2)!;' ":1:79: error[C251]: Unknown field 'log' of anonymous struct
1 | from \"std/console\" import { console }; let console = struct { n: 1 }; console.log(2)!;
  |                                                                               ^~~"

check_case "format shared views" 0 '' '' fmt --check examples/shared.cau
check_case "compile shared views" 0 '' '' examples/shared.cau -o "$work/shared.cb"
for script in examples/shared.cau "$work/shared.cb"; do
  check_case "field permissions share storage $script" 0 'Lin
7
Alice
7
' '' "$script"
done

cat > "$work/nested_views.cau" <<'EOF'
from "std/console" import { console };

struct Config { enabled: bool }
struct U { id: int, name: string, config: Config }

fn wrap(u: U { readonly id }) -> Option<U { readonly id }> {
  return Some(u);
}

struct Box { item: U { readonly id } }

impl U {
  fn get(this) -> int { return this.id; }
  fn forward(this) -> int { return this.get(); }
  fn share(this) -> Self { readonly id } { return this; }
}

let u = U { id: 8, name: "Tim", config: Config { enabled: false } };
let box = Box { item: u };
let v: U { readonly config, readonly id } = box.item;
let same: U { readonly id, readonly config } = v;
same.config.enabled = true;
console.log(u.config.enabled)!;
console.log(same.forward())!;
let w = wrap(box.item)!;
w.name = "Tom";
console.log(u.name)!;
let x = match wrap(u) { .Some(value) => value, .None => box.item };
console.log(x.share().get())!;
EOF
check_case "nested views, field order, match and transitive reads" 0 'true
8
Tom
8
' '' "$work/nested_views.cau"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; v.id = 2;' ":1:89: error[C271]: Cannot assign to readonly field 'id'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; v.id = 2;
  |                                                                                         ^~"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a = v; a.id = 2;' ":1:100: error[C271]: Cannot assign to readonly field 'id'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a = v; a.id = 2;
  |                                                                                                    ^~"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U = v;' ":1:99: error[C273]: Cannot restore write access to field 'id'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U = v;
  |                                                                                                   ^"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U { readonly n } = v;' ":1:114: error[C273]: Cannot restore write access to field 'id'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U { readonly n } = v;
  |                                                                                                                  ^"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U { readonly id, readonly id } = u;' ":1:123: error[C274]: Repeated readonly field 'id'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U { readonly id, readonly id } = u;
  |                                                                                                                           ^"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U { readonly z } = u;' ":1:107: error[C251]: Unknown field 'z' of 'U'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let a: U { readonly z } = u;
  |                                                                                                           ^"
invalid 'struct U { id: int, n: int } fn bad(a: U { readonly id }) -> U { return a; }' ":1:74: error[C273]: Cannot restore write access to field 'id'
1 | struct U { id: int, n: int } fn bad(a: U { readonly id }) -> U { return a; }
  |                                                                          ^"
invalid 'struct U { id: int, n: int } fn bad(a: U { readonly id }) -> int { a.id = 0; return a.id; }' ":1:70: error[C271]: Cannot assign to readonly field 'id'
1 | struct U { id: int, n: int } fn bad(a: U { readonly id }) -> int { a.id = 0; return a.id; }
  |                                                                      ^~"
invalid 'struct U { id: int, n: int } fn write(a: U) -> int { a.id = 0; return 1; } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let x = write(v);' ":1:148: error[C273]: Cannot restore write access to field 'id'
1 | struct U { id: int, n: int } fn write(a: U) -> int { a.id = 0; return 1; } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let x = write(v);
  |                                                                                                                                                    ^"
invalid 'struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let r = v.reset();' ":1:157: error[C272]: Method 'reset' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let r = v.reset();
  |                                                                                                                                                             ^~~~~"
invalid 'struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let f = v.reset;' ":1:157: error[C272]: Method 'reset' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let f = v.reset;
  |                                                                                                                                                             ^~~~~"
invalid 'struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let f = U.reset; let r = f(v);' ":1:175: error[C272]: Method 'reset' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let f = U.reset; let r = f(v);
  |                                                                                                                                                                               ^"
invalid 'struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let r = U.reset(v);' ":1:164: error[C272]: Method 'reset' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let r = U.reset(v);
  |                                                                                                                                                                    ^"
invalid 'struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } impl U { fn wrap(this) -> int { return this.reset(); } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let r = v.wrap();' ":1:214: error[C272]: Method 'wrap' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn reset(this) -> int { this.id = 0; return 0; } } impl U { fn wrap(this) -> int { return this.reset(); } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let r = v.wrap();
  |                                                                                                                                                                                                                      ^~~~"
invalid 'struct U { id: int, n: int } impl U { fn leak(this) -> Self { return this; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let w = v.leak();' ":1:147: error[C272]: Method 'leak' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn leak(this) -> Self { return this; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let w = v.leak();
  |                                                                                                                                                   ^~~~"
invalid 'struct U { id: int, n: int } impl U { fn set(this) -> int { let a = this; a.id = 9; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let w = v.set();' ":1:166: error[C272]: Method 'set' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn set(this) -> int { let a = this; a.id = 9; return 0; } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let w = v.set();
  |                                                                                                                                                                      ^~~"
invalid 'struct U { id: int, n: int } fn write(a: U) -> int { a.id = 0; return 1; } impl U { fn set(this) -> int { return write(this); } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let w = v.set();' ":1:198: error[C272]: Method 'set' requires write access to 'id'
1 | struct U { id: int, n: int } fn write(a: U) -> int { a.id = 0; return 1; } impl U { fn set(this) -> int { return write(this); } } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let w = v.set();
  |                                                                                                                                                                                                      ^~~"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let box = Some(v); let a = box!; a.id = 1;' ":1:122: error[C271]: Cannot assign to readonly field 'id'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let box = Some(v); let a = box!; a.id = 1;
  |                                                                                                                          ^~"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let box = struct { item: v }; box.item.id = 1;' ":1:126: error[C271]: Cannot assign to readonly field 'id'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let box = struct { item: v }; box.item.id = 1;
  |                                                                                                                              ^~"
invalid 'struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let v2: U { readonly id, readonly n } = v; v2.n = 1;' ":1:133: error[C271]: Cannot assign to readonly field 'n'
1 | struct U { id: int, n: int } let u = U { id: 1, n: 2 }; let v: U { readonly id } = u; let v2: U { readonly id, readonly n } = v; v2.n = 1;
  |                                                                                                                                     ^"
invalid 'struct U { id: int, n: int } impl U { fn bad(this, a: Self { readonly id }) -> int { let f = a.bad; this.id = 0; return 1; } }' ":1:96: error[C272]: Method 'bad' requires write access to 'id'
1 | struct U { id: int, n: int } impl U { fn bad(this, a: Self { readonly id }) -> int { let f = a.bad; this.id = 0; return 1; } }
  |                                                                                                ^~~"

check_case "format ownership" 0 '' '' fmt --check examples/move.cau
check_case "compile ownership" 0 '' '' examples/move.cau -o "$work/ownership.cb"
for script in examples/move.cau "$work/ownership.cb"; do
  check_case "move after last bound and readonly uses $script" 0 '16
20
2
6
12
' '' "$script"
done

cat > "$work/ownership.cau" <<'EOF'
from "std/console" import { console };

struct P { x: int }

fn read(p: P) -> int { return p.x; }

fn make(flag: bool) -> P {
  let original = P { x: 4 };
  let alias = original;
  if flag {
    return move alias;
  }
  let n = read(original);
  return move original;
}

let p = make(false);
let first = move p;
let second = move first;
second.x = 8;
console.log(second.x)!;
console.log(make(true).x)!;
for i in 0..5 {
  let temp = P { x: i };
  let next = move temp;
  if i == 2 { continue; }
  if i == 4 { break; }
  console.log(next.x)!;
}
let same = P { x: 9 };
if true {
  let other = move same;
  console.log(other.x)!;
} else {
  console.log(same.x)!;
}
EOF
check_case "transfer across branches, returns and loop-local scopes" 0 '8
4
0
1
3
9
' '' "$work/ownership.cau"
invalid 'struct P { x: int } let p = P { x: 1 }; let q = move p; let a = p.x;' ":1:65: error[C275]: Use of moved variable 'p'
1 | struct P { x: int } let p = P { x: 1 }; let q = move p; let a = p.x;
  |                                                                 ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let q = move p; p.x = 2;' ":1:57: error[C275]: Use of moved variable 'p'
1 | struct P { x: int } let p = P { x: 1 }; let q = move p; p.x = 2;
  |                                                         ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let q = move p; let r = move p;' ":1:70: error[C275]: Use of moved variable 'p'
1 | struct P { x: int } let p = P { x: 1 }; let q = move p; let r = move p;
  |                                                                      ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let alias = p; let q = move p; let n = alias.x;' ":1:80: error[C276]: Alias 'alias' is still used after move
1 | struct P { x: int } let p = P { x: 1 }; let alias = p; let q = move p; let n = alias.x;
  |                                                                                ^~~~~"
invalid 'struct P { x: int } let p = P { x: 1 }; let alias: P { readonly x } = p; let q = move p; let n = alias.x;' ":1:98: error[C276]: Alias 'alias' is still used after move
1 | struct P { x: int } let p = P { x: 1 }; let alias: P { readonly x } = p; let q = move p; let n = alias.x;
  |                                                                                                  ^~~~~"
invalid 'struct P { x: int } let p = P { x: 1 }; let a = p; let q = move a; let x = p.x;' ":1:76: error[C276]: Alias 'p' is still used after move
1 | struct P { x: int } let p = P { x: 1 }; let a = p; let q = move a; let x = p.x;
  |                                                                            ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let wrap = Some(p); let q = move p;' ":1:74: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } let p = P { x: 1 }; let wrap = Some(p); let q = move p;
  |                                                                          ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let wrap = struct { item: p }; let q = move p;' ":1:85: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } let p = P { x: 1 }; let wrap = struct { item: p }; let q = move p;
  |                                                                                     ^"
invalid 'struct P { x: int } let p = P { x: 1 }; if true { let q = move p; } let n = p.x;' ":1:77: error[C275]: Use of moved variable 'p'
1 | struct P { x: int } let p = P { x: 1 }; if true { let q = move p; } let n = p.x;
  |                                                                             ^"
invalid 'struct P { x: int } let p = P { x: 1 }; if false {} else { let q = move p; } let n = p.x;' ":1:86: error[C275]: Use of moved variable 'p'
1 | struct P { x: int } let p = P { x: 1 }; if false {} else { let q = move p; } let n = p.x;
  |                                                                                      ^"
invalid 'struct P { x: int } let p = P { x: 1 }; for i in 0..3 { let q = move p; }' ":1:70: error[C279]: Cannot move 'p' from an outer loop scope
1 | struct P { x: int } let p = P { x: 1 }; for i in 0..3 { let q = move p; }
  |                                                                      ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let x = 1; let y = move x;' ":1:65: error[C277]: Expected a struct variable after 'move'
1 | struct P { x: int } let p = P { x: 1 }; let x = 1; let y = move x;
  |                                                                 ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let a: P { readonly x } = p; let b: P = move a;' ":1:87: error[C273]: Cannot restore write access to field 'x'
1 | struct P { x: int } let p = P { x: 1 }; let a: P { readonly x } = p; let b: P = move a;
  |                                                                                       ^"
invalid 'struct P { x: int } fn steal(p: P) -> P { return move p; }' ":1:55: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } fn steal(p: P) -> P { return move p; }
  |                                                       ^"
invalid 'struct P { x: int } impl P { fn get(this) -> int { return this.x; } } let p = P { x: 1 }; let read = p.get; let q = move p; let n = read();' ":1:133: error[C276]: Alias 'read' is still used after move
1 | struct P { x: int } impl P { fn get(this) -> int { return this.x; } } let p = P { x: 1 }; let read = p.get; let q = move p; let n = read();
  |                                                                                                                                     ^~~~"
invalid 'struct P { x: int } fn identity(p: P) -> P { return p; } let p = P { x: 1 }; let alias = identity(p); let q = move p;' ":1:116: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } fn identity(p: P) -> P { return p; } let p = P { x: 1 }; let alias = identity(p); let q = move p;
  |                                                                                                                    ^"
invalid 'struct P { x: int } struct Box { item: P } let p = P { x: 1 }; let b = Box { item: P { x: 2 } }; loop { if true { b.item = p; break; } } let n = move p;' ":1:151: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } struct Box { item: P } let p = P { x: 1 }; let b = Box { item: P { x: 2 } }; loop { if true { b.item = p; break; } } let n = move p;
  |                                                                                                                                                       ^"
invalid 'struct P { x: int } struct Box { item: P } let p = P { x: 1 }; let b = Box { item: P { x: 2 } }; b.item = p; let n = move p;' ":1:123: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } struct Box { item: P } let p = P { x: 1 }; let b = Box { item: P { x: 2 } }; b.item = p; let n = move p;
  |                                                                                                                           ^"
invalid 'struct P { x: int } let p = P { x: 1 }; let saved = p; let q = move p; saved.x = 0;' ":1:72: error[C276]: Alias 'saved' is still used after move
1 | struct P { x: int } let p = P { x: 1 }; let saved = p; let q = move p; saved.x = 0;
  |                                                                        ^~~~~"

for example in basics recursion; do
  check_case "format $example" 0 '' '' fmt --check "examples/$example.cau"
  check_case "compile $example" 0 '' '' "examples/$example.cau" -o "$work/$example.cb"
done
for script in examples/basics.cau "$work/basics.cb"; do
  check_case "variables, operators and text $script" 0 'Total: 30, half: 15, rest: -2
true
30 points
{done}
Hello Ada
Hello Lin
2
' '' "$script"
done
for script in examples/recursion.cau "$work/recursion.cb"; do
  check_case "recursive types in any order $script" 0 '3
(5 + -2) = 3
' '' "$script"
done

cat > "$work/reassign.cau" <<'EOF'
from "std/console" import { console };
struct P { x: int }
let a = P { x: 1 };
let q = move a;
a = P { x: 5 };
let r = move a;
console.log("{q.x} {r.x}")!;
fn a2(n: int) -> P { if n == 0 { return P { x: 1 }; } return b2(n - 1); }
fn b2(n: int) -> P { return a2(n); }
let p = a2(3); let m = move p; console.log(m.x)!;
let cfg = P { x: 1 };
fn peek(p: P) -> int { return p.x + cfg.x; }
let t = P { x: 2 }; let n = peek(t); let u = move t; console.log(n + u.x)!;
let s = "";
for i in 0..3 { s += "{i},"; cfg.x += i; }
console.log(s + "{cfg.x}")!;
let v = Some(3);
if true && match v { .Some(k) => k > 2, .None => false } { console.log("si")!; }
fn deep(n: int) -> int { if n == 0 { return 0; } return 1 + deep(n - 1); }
console.log(deep(1500))!;
EOF
check_case "reassignment, mutual recursion, globals and depth" 0 '1 5
1
5
0,1,2,4
si
1500
' '' "$work/reassign.cau"

cat > "$work/strings.cau" <<'EOF'
from "std/console" import { console };
struct Name { text: string }
let kept = Name { text: "" };
let last = "";
for i in 0..200000 {
  last = "{i}" + "-{i * 2}";
  if i == 7 { kept.text = last; }
}
console.log("{last} {kept.text} {"nested {1 + 1}"}")!;
console.log("a\tb \"q\" \\ \{x\} }")!;
console.log(-9223372036854775808)!;
EOF
check_case "collect strings and decode escapes" 0 '199999-399998 7-14 nested 2
a	b "q" \ {x} }
-9223372036854775808
' '' "$work/strings.cau"

cat > "$work/local_text.cau" <<'EOF'
from "std/console" import { console };
struct Tag { text: string }
let tag = Tag { text: "kept {1 + 1}" };
let moved = move tag;
let last = "";
for i in 0..20000 { last = "{i}"; }
console.log(moved.text + " " + last)!;
EOF
check_case "keep text referenced by a local struct" 0 'kept 2 19999
' '' "$work/local_text.cau"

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
echo 'let zero = 0; let x = 1 / zero;' > "$work/zero.cau"
check_case "division by zero" 1 '' "$work/zero.cau:1:25: runtime error: Division by zero
1 | let zero = 0; let x = 1 / zero;
  |                         ^
" "$work/zero.cau"
cat > "$work/message.cau" <<'EOF'
let part = "failed";
fn f() -> int ! string { fail part + "!"; }
let x = f()!;
EOF
check_case "stop with a message built at runtime" 1 '' "$work/message.cau:3:12: runtime error: failed!
3 | let x = f()!;
  |            ^
" "$work/message.cau"

printf '// top\nlet a=-1; // side\nif !true||a!=-2{ // open\na-=-(3);\n// own\n}\nfn f()->void{}\n' > "$work/comments.cau"
check_case "format comments and prefix operators" 0 '// top
let a = -1; // side
if !true || a != -2 { // open
  a -= -(3);
  // own
}
fn f() -> void {}
' '' fmt "$work/comments.cau"

invalid 'let a = 1; a = "x";' ":1:19: error[C288]: Wrong type for variable 'a'
1 | let a = 1; a = \"x\";
  |                   ^"
invalid 'const a = 1; a = 2;' ":1:14: error[C289]: Cannot reassign 'a' because it is a constant
1 | const a = 1; a = 2;
  |              ^"
invalid 'fn f(n: int) -> int { n = 2; return n; }' ":1:23: error[C289]: Cannot reassign 'n' because it is a parameter
1 | fn f(n: int) -> int { n = 2; return n; }
  |                       ^"
invalid 'for i in 0..3 { i = 2; }' ":1:17: error[C289]: Cannot reassign 'i' because it is a loop index
1 | for i in 0..3 { i = 2; }
  |                 ^"
invalid 'if let Some(n) = Some(1) { n = 2; }' ":1:28: error[C289]: Cannot reassign 'n' because it comes from a pattern
1 | if let Some(n) = Some(1) { n = 2; }
  |                            ^"
invalid 'x = 1;' ":1:1: error[C001]: Unknown variable 'x'
1 | x = 1;
  | ^"
invalid 'fn f() -> int { return 1; } f() = 2;' ":1:33: error[C294]: Cannot assign to this expression
1 | fn f() -> int { return 1; } f() = 2;
  |                                 ^"
invalid 'let a = 1; a + 1;' ":1:12: error[C286]: This expression has no effect
1 | let a = 1; a + 1;
  |            ^"
invalid 'let b = 1 && true;' ":1:11: error[C204]: Operator '&&' expects bool operands
1 | let b = 1 && true;
  |           ^~"
invalid 'let b = -true;' ":1:9: error[C204]: Operator '-' expects a signed number operand
1 | let b = -true;
  |         ^"
invalid 'let b = !1;' ":1:9: error[C204]: Operator '!' expects a bool operand
1 | let b = !1;
  |         ^"
invalid 'let s = "n: " + 5;' ":1:15: error[C204]: Operator '+' expects two numbers or two strings
1 | let s = \"n: \" + 5;
  |               ^"
invalid 'let s = "{Some(1)}";' ":1:11: error[C293]: Only numbers, bool, char and string values fit in a string
1 | let s = \"{Some(1)}\";
  |           ^~~~"
invalid 'let s = "a{1 + }";' ":1:16: error[C104]: Expected an expression
1 | let s = \"a{1 + }\";
  |                ^"
invalid 'let s = "a{1";' ":1:9: error[C004]: Unterminated string
1 | let s = \"a{1\";
  |         ^~~~~~"
invalid 'let s = "a{x}b";' ":1:12: error[C001]: Unknown variable 'x'
1 | let s = \"a{x}b\";
  |            ^"
invalid 'let s = "a\q";' ":1:11: error[C005]: Invalid string byte or unsupported escape
1 | let s = \"a\\q\";
  |           ^"
invalid 'let x = -9223372036854775809;' ":1:10: error[C003]: Integer out of range
1 | let x = -9223372036854775809;
  |          ^~~~~~~~~~~~~~~~~~~"
invalid 'fn f() -> void {} let x = f();' ":1:27: error[C292]: void has no value to store
1 | fn f() -> void {} let x = f();
  |                           ^"
invalid 'fn f(x: void) -> int { return 1; }' ":1:9: error[C292]: void has no value to store
1 | fn f(x: void) -> int { return 1; }
  |         ^~~~"
invalid 'struct A { x: void }' ":1:15: error[C292]: void has no value to store
1 | struct A { x: void }
  |               ^~~~"
invalid 'fn f() -> int { return; }' ":1:17: error[C218]: Expected a return value
1 | fn f() -> int { return; }
  |                 ^~~~~~"
invalid 'fn f() -> void { return 1; }' ":1:26: error[C218]: Wrong return type
1 | fn f() -> void { return 1; }
  |                          ^"
invalid 'fn f() -> void ! string { fail "x"; } f();' ":1:42: error[C285]: Handle this Result with '?', '!' or catch
1 | fn f() -> void ! string { fail \"x\"; } f();
  |                                          ^"
invalid 'let r = f(); fn f() -> int { return limit; } let limit = 3;' ":1:9: error[C291]: 'f' uses 'limit' before it is initialized
1 | let r = f(); fn f() -> int { return limit; } let limit = 3;
  |         ^"
invalid 'let r = f(); fn f() -> int { return g(); } fn g() -> int { return limit; } let limit = 3;' ":1:9: error[C291]: 'f' uses 'limit' before it is initialized
1 | let r = f(); fn f() -> int { return g(); } fn g() -> int { return limit; } let limit = 3;
  |         ^"
invalid 'struct A { x: int } impl A { fn get(this) -> int { return limit; } } let g = A.get; let limit = 3;' ":1:80: error[C291]: 'get' uses 'limit' before it is initialized
1 | struct A { x: int } impl A { fn get(this) -> int { return limit; } } let g = A.get; let limit = 3;
  |                                                                                ^~~"
invalid 'fn f() -> void { limit = 2; } const limit = 3;' ":1:18: error[C289]: Cannot reassign 'limit' because it is a constant
1 | fn f() -> void { limit = 2; } const limit = 3;
  |                  ^~~~~"
invalid 'console.log(1)!;' ":1:1: error[C207]: Import 'console' from \"std/console\" first
1 | console.log(1)!;
  | ^~~~~~~"
invalid 'struct Bad { inner: Bad }' ":1:8: error[C287]: Type 'Bad' always contains another 'Bad'. Use Option to end it
1 | struct Bad { inner: Bad }
  |        ^~~"
invalid 'enum Bad { One(Bad) }' ":1:6: error[C287]: Type 'Bad' always contains another 'Bad'. Use Option to end it
1 | enum Bad { One(Bad) }
  |      ^~~"
invalid 'struct A { b: B } struct B { a: A }' ":1:8: error[C287]: Type 'A' always contains another 'A'. Use Option to end it
1 | struct A { b: B } struct B { a: A }
  |        ^"
invalid 'enum E { R(int, int) } let e = E.R(1);' ":1:37: error[C290]: Variant 'R' takes 2 values
1 | enum E { R(int, int) } let e = E.R(1);
  |                                     ^"
invalid 'enum E { R(int, int) } if let E.R(a) = E.R(1, 2) {}' ":1:34: error[C290]: Variant 'R' has 2 values
1 | enum E { R(int, int) } if let E.R(a) = E.R(1, 2) {}
  |                                  ^"
invalid 'enum E { R(int, int) } if let E.R(a, a) = E.R(1, 2) {}' ":1:38: error[C206]: Duplicate variable 'a'
1 | enum E { R(int, int) } if let E.R(a, a) = E.R(1, 2) {}
  |                                      ^"
invalid 'fn f(a: int, a: int) -> int { return a; }' ":1:14: error[C206]: Duplicate variable 'a'
1 | fn f(a: int, a: int) -> int { return a; }
  |              ^"
invalid 'match Some(1) { .Some(n) => {} }' ":1:32: error[C249]: Missing match arm 'None'
1 | match Some(1) { .Some(n) => {} }
  |                                ^"
invalid 'fn f(n: Option<int>) -> int { match n { .Some(x) => { return x; }, .None => {} } }' ":2:1: error[C222]: Missing return in 'f'
2 | 
  | ^"
invalid 'struct P { x: int } let g = P { x: 1 }; fn f() -> int { return g.x; } let q = move g;' ":1:84: error[C278]: Cannot prove exclusive ownership of 'g'
1 | struct P { x: int } let g = P { x: 1 }; fn f() -> int { return g.x; } let q = move g;
  |                                                                                    ^"
invalid 'struct P { x: int } let g = P { x: 1 }; let a = g; fn f() -> int { return g.x; } let q = move a;' ":1:95: error[C278]: Cannot prove exclusive ownership of 'a'
1 | struct P { x: int } let g = P { x: 1 }; let a = g; fn f() -> int { return g.x; } let q = move a;
  |                                                                                               ^"
invalid 'struct P { x: int } let g = P { x: 1 }; fn keep(p: P) -> int { g = p; return 1; } let a = P { x: 2 }; let n = keep(a); let q = move a;' ":1:133: error[C278]: Cannot prove exclusive ownership of 'a'
1 | struct P { x: int } let g = P { x: 1 }; fn keep(p: P) -> int { g = p; return 1; } let a = P { x: 2 }; let n = keep(a); let q = move a;
  |                                                                                                                                     ^"
invalid 'struct P { x: int } struct B { p: P } let g = B { p: P { x: 1 } }; fn put(p: P) -> void { g.p = p; } fn keep(p: P) -> void { put(p); } let a = P { x: 2 }; keep(a); let q = move a;' ":1:178: error[C278]: Cannot prove exclusive ownership of 'a'
1 | struct P { x: int } struct B { p: P } let g = B { p: P { x: 1 } }; fn put(p: P) -> void { g.p = p; } fn keep(p: P) -> void { put(p); } let a = P { x: 2 }; keep(a); let q = move a;
  |                                                                                                                                                                                  ^"
invalid 'struct P { x: int } let g = P { x: 1 }; fn get() -> P { return g; } let a = get(); let q = move a;' ":1:97: error[C278]: Cannot prove exclusive ownership of 'a'
1 | struct P { x: int } let g = P { x: 1 }; fn get() -> P { return g; } let a = get(); let q = move a;
  |                                                                                                 ^"
invalid 'struct P { x: int } let g = P { x: 1 }; fn get() -> P { return in(); } fn in() -> P { return g; } let a = get(); let q = move a;' ":1:127: error[C278]: Cannot prove exclusive ownership of 'a'
1 | struct P { x: int } let g = P { x: 1 }; fn get() -> P { return in(); } fn in() -> P { return g; } let a = get(); let q = move a;
  |                                                                                                                               ^"
invalid 'struct P { x: int } let g = P { x: 1 }; fn f() -> int { let q = move g; return 1; }' ":1:70: error[C278]: Cannot move the global variable 'g'
1 | struct P { x: int } let g = P { x: 1 }; fn f() -> int { let q = move g; return 1; }
  |                                                                      ^"
invalid 'struct P { x: int } let a = P { x: 1 }; let b = P { x: 2 }; let c = a; if true { a = b; } let q = move a;' ":1:104: error[C278]: Cannot prove exclusive ownership of 'a'
1 | struct P { x: int } let a = P { x: 1 }; let b = P { x: 2 }; let c = a; if true { a = b; } let q = move a;
  |                                                                                                        ^"
invalid 'struct P { x: int } let a = P { x: 1 }; let c = a; for i in 0..2 { a = P { x: i }; } let q = move c;' ":1:99: error[C278]: Cannot prove exclusive ownership of 'c'
1 | struct P { x: int } let a = P { x: 1 }; let c = a; for i in 0..2 { a = P { x: i }; } let q = move c;
  |                                                                                                   ^"
invalid 'struct P { x: int } let a = P { x: 1 }; let q = move a; for i in 0..2 { a = P { x: i }; }' ":1:73: error[C275]: Use of moved variable 'a'
1 | struct P { x: int } let a = P { x: 1 }; let q = move a; for i in 0..2 { a = P { x: i }; }
  |                                                                         ^"
invalid 'struct P { x: int } let a = P { x: 1 }; let q = move a; if true { a = P { x: 3 }; } let n = a.x;' ":1:93: error[C275]: Use of moved variable 'a'
1 | struct P { x: int } let a = P { x: 1 }; let q = move a; if true { a = P { x: 3 }; } let n = a.x;
  |                                                                                             ^"
invalid 'struct P { x: int } let a = P { x: 1 }; let n = match Some(1) { .Some(k) => { a = P { x: 2 }; 1 }, .None => 0 }; let q = move a;' ":1:127: error[C278]: Cannot prove exclusive ownership of 'a'
1 | struct P { x: int } let a = P { x: 1 }; let n = match Some(1) { .Some(k) => { a = P { x: 2 }; 1 }, .None => 0 }; let q = move a;
  |                                                                                                                               ^"
invalid 'struct U { id: int } impl U { fn one(this) -> void { this.two(); } fn two(this) -> void { this.id = 2; } } let u = U { id: 1 }; let v: U { readonly id } = u; v.one();' ":1:161: error[C272]: Method 'one' requires write access to 'id'
1 | struct U { id: int } impl U { fn one(this) -> void { this.two(); } fn two(this) -> void { this.id = 2; } } let u = U { id: 1 }; let v: U { readonly id } = u; v.one();
  |                                                                                                                                                                 ^~~"
invalid 'struct P { x: int } fn a(n: int) -> P { if n == 0 { return P { x: 1 }; } return b(n - 1); } fn b(n: int) -> P { return a(n); } let p = a(3); let q = move p; let n = p.x;' ":1:166: error[C275]: Use of moved variable 'p'
1 | struct P { x: int } fn a(n: int) -> P { if n == 0 { return P { x: 1 }; } return b(n - 1); } fn b(n: int) -> P { return a(n); } let p = a(3); let q = move p; let n = p.x;
  |                                                                                                                                                                      ^"
invalid 'let a = 1; let a = a + b;' ":1:24: error[C001]: Unknown variable 'b'
1 | let a = 1; let a = a + b;
  |                        ^"

check_case "format numbers" 0 '' '' fmt --check examples/numbers.cau
check_case "compile numbers" 0 '' '' examples/numbers.cau -o "$work/numbers.cb"
for script in examples/numbers.cau "$work/numbers.cb"; do
  check_case "number types and conversions $script" 0 '205 1.5 511 1000000
255
64
28571.428571428572
42 >> 1 is 21
Out of range: '\''300'\'' does not fit in u8
Invalid: '\''many'\'' is not a valid u8
' '' "$script"
done

cat > "$work/numbers.cau" <<'EOF'
from "std/console" import { console };
let b: u8 = 200; let n = int(b) + 5; let big: u64 = 18446744073709551615;
console.log("{b} {n} {big} {u64.max == big} {big / 3} {i8.min} {int.max}")!;
console.log(0xFF + 0b1010 + 1_000_000 + 0o17)!;
let f = 1.5e3; let g: f32 = 0.1; let h: float = 1 / 2;
console.log("{f} {g} {h} {0.1 + 0.2} {1e21} {1.5e-7} {f / 0} {-f % 7} {float(n) * 2} {f32(0.1) == g} {float(g)}")!;
console.log(int(3.99)!)!; console.log(int(-3.99)!)!;
console.log(u8(300) catch 7)!; console.log(u8.wrap(300))!; console.log(i8.wrap(200))!; console.log(u64.wrap(-1))!;
console.log(int.parse("-12")! + 1)!; console.log(f32.parse("2.5e3")!)!;
match u8.parse("300") { .Ok(v) => { console.log(v)!; }, .Err(e) => { match e { .Invalid(m) => { console.log(m)!; }, .OutOfRange(m) => { console.log("R " + m)!; } } } }
if let Err(e) = int.parse("ñoño") { match e { .Invalid(m) => { console.log(m)!; }, .OutOfRange(m) => {} } }
let flags = 1 << 4 | 1; flags ^= 0b1; flags <<= 2; flags >>= 1; flags |= 3; flags &= ~1;
console.log("{flags} {flags & 34 == 34} {~b} {b >> 3} {1 << 63} {-16 >> 2} {b & 0x0F}")!;
let oo: Option<Option<int>> = Some(Some(3 >> 1));
for i in 250..=u8.max { console.log(i)!; }
for i in b..203 { console.log(i)!; }
for i in 9223372036854775806..=int.max { console.log(i)!; }
for i in 18446744073709551613..big { console.log(i)!; }
for i in u8.max..=0 { console.log("no")!; }
fn cast(n: int) -> u8 ! CastError { return u8(n)?; }
fn half(x: f32) -> f32 { return x / 2; }
console.log(half(3))!; console.log(cast(3)! + 1)!; console.log(1 < b && b > 3 && 2.5 > 2)!;
struct P { x: u16, y: float } let p = P { x: 65535, y: 3 }; p.y += 1; p.x -= 5; console.log("{p.x} {p.y}")!;
let some: Option<u8> = Some(5); console.log(some catch 9)!;
let nan = 0.0 / 0; console.log("{nan == nan} {nan != nan} {nan < 1} {nan}")!;
console.log(-9223372036854775808)!;
EOF
check_case "limits, operators, ranges, text and parsing of every number type" 0 '200 205 18446744073709551615 true 6148914691236517205 -128 9223372036854775807
1000280
1500.0 0.1 0.5 0.30000000000000004 1e21 1.5e-7 inf -2.0 410.0 true 0.10000000149011612
3
-3
7
44
-56
18446744073709551615
-11
2500.0
R '\''300'\'' does not fit in u8
'\''ñoño'\'' is not a valid int
34 true 55 25 -9223372036854775808 -4 8
250
251
252
253
254
255
200
201
202
9223372036854775806
9223372036854775807
18446744073709551613
18446744073709551614
1.5
4
true
65530 4.0
5
false true false NaN
-9223372036854775808
' '' "$work/numbers.cau"

stops() {
  echo "$1" > "$work/stops.cau"
  check_case "$1" 1 '' "$work/stops.cau$2
" "$work/stops.cau"
}
stops 'let a: u8 = 250; a += 6;' ":1:20: runtime error: Integer overflow
1 | let a: u8 = 250; a += 6;
  |                    ^"
stops 'let a: u8 = 0; a -= 1;' ":1:18: runtime error: Integer overflow
1 | let a: u8 = 0; a -= 1;
  |                  ^"
stops 'let a = int.min; let b = a / -1;' ":1:28: runtime error: Integer overflow
1 | let a = int.min; let b = a / -1;
  |                            ^"
stops 'let a: u64 = 0; a -= 1;' ":1:19: runtime error: Integer overflow
1 | let a: u64 = 0; a -= 1;
  |                   ^"
stops 'let a = 64; let b = 1 << a;' ":1:23: runtime error: Shift out of range
1 | let a = 64; let b = 1 << a;
  |                       ^"
stops 'let a = -1; let b = 1 >> a;' ":1:23: runtime error: Shift out of range
1 | let a = -1; let b = 1 >> a;
  |                       ^"
stops 'let a: i32 = i32.max; let b = a * 2;' ":1:33: runtime error: Integer overflow
1 | let a: i32 = i32.max; let b = a * 2;
  |                                 ^"
stops 'let a: u32 = 0; let b = 1 / a;' ":1:27: runtime error: Division by zero
1 | let a: u32 = 0; let b = 1 / a;
  |                           ^"
stops 'let a = int.min; let b = -a;' ":1:26: runtime error: Integer overflow
1 | let a = int.min; let b = -a;
  |                          ^"
stops 'let a = u8(0.0 / 0)!;' ":1:20: runtime error: NaN does not fit in u8
1 | let a = u8(0.0 / 0)!;
  |                    ^"
stops 'let a = int(1e19)!;' ":1:18: runtime error: 1e19 does not fit in int
1 | let a = int(1e19)!;
  |                  ^"
stops 'let a = int.parse("")!;' ":1:22: runtime error: '' is not a valid int
1 | let a = int.parse(\"\")!;
  |                      ^"
stops 'let a = float.parse("1.")!;' ":1:26: runtime error: '1.' is not a valid float
1 | let a = float.parse(\"1.\")!;
  |                          ^"
stops 'let a = f32.parse("1e60")!;' ":1:26: runtime error: '1e60' does not fit in f32
1 | let a = f32.parse(\"1e60\")!;
  |                          ^"
stops 'let a = int.parse("9223372036854775808")!;' ":1:41: runtime error: '9223372036854775808' does not fit in int
1 | let a = int.parse(\"9223372036854775808\")!;
  |                                         ^"

invalid 'let c: u8 = 300;' ":1:13: error[C003]: Integer out of range for u8
1 | let c: u8 = 300;
  |             ^~~"
invalid 'let c: u8 = -1;' ":1:13: error[C003]: Integer out of range for u8
1 | let c: u8 = -1;
  |             ^"
invalid 'let c: u8 = 200 + 300;' ":1:19: error[C003]: Integer out of range for u8
1 | let c: u8 = 200 + 300;
  |                   ^~~"
invalid 'let c: i8 = -129;' ":1:13: error[C003]: Integer out of range for i8
1 | let c: i8 = -129;
  |             ^"
invalid 'let c: u16 = 1.5;' ":1:17: error[C241]: Wrong initializer type
1 | let c: u16 = 1.5;
  |                 ^"
invalid 'let c = 18446744073709551615;' ":1:9: error[C003]: Integer out of range
1 | let c = 18446744073709551615;
  |         ^~~~~~~~~~~~~~~~~~~~"
invalid 'let c = 18446744073709551616;' ":1:9: error[C003]: Integer out of range
1 | let c = 18446744073709551616;
  |         ^~~~~~~~~~~~~~~~~~~~"
invalid 'let c = -9223372036854775809;' ":1:10: error[C003]: Integer out of range
1 | let c = -9223372036854775809;
  |          ^~~~~~~~~~~~~~~~~~~"
invalid 'let c = 1e999;' ":1:9: error[C003]: Invalid number
1 | let c = 1e999;
  |         ^~~~~"
invalid 'let c: f32 = 1e39;' ":1:14: error[C003]: Number out of range for f32
1 | let c: f32 = 1e39;
  |              ^~~~"
invalid 'let c = 12abc;' ":1:9: error[C003]: Invalid number
1 | let c = 12abc;
  |         ^~~~~"
invalid 'let c = 1__0;' ":1:9: error[C003]: Invalid number
1 | let c = 1__0;
  |         ^~~~"
invalid 'let c = 0x;' ":1:9: error[C003]: Invalid number
1 | let c = 0x;
  |         ^~"
invalid 'let c = 0b12;' ":1:9: error[C003]: Invalid number
1 | let c = 0b12;
  |         ^~~~"
invalid 'let c = 1.5.2;' ":1:13: error[C270]: Expected a tuple before the position
1 | let c = 1.5.2;
  |             ^"
invalid 'let b: u8 = 1; let c = b + 1000;' ":1:28: error[C003]: Integer out of range for u8
1 | let b: u8 = 1; let c = b + 1000;
  |                            ^~~~"
invalid 'let b: u8 = 1; let n = 2; let c = b + n;' ":1:37: error[C295]: Operator '+' got u8 and int. Convert one side with int(...)
1 | let b: u8 = 1; let n = 2; let c = b + n;
  |                                     ^"
invalid 'let b: i8 = 1; let n: u8 = 2; let c = b == n;' ":1:41: error[C295]: Operator '==' got i8 and u8. Convert both sides to one type
1 | let b: i8 = 1; let n: u8 = 2; let c = b == n;
  |                                         ^~"
invalid 'let f = 1.5; let n = 2; let c = n * f;' ":1:35: error[C295]: Operator '*' got int and float. Convert one side with float(...)
1 | let f = 1.5; let n = 2; let c = n * f;
  |                                   ^"
invalid 'let f: f32 = 1.5; let g = 2.5; let c = f + g;' ":1:42: error[C295]: Operator '+' got f32 and float. Convert one side with float(...)
1 | let f: f32 = 1.5; let g = 2.5; let c = f + g;
  |                                          ^"
invalid 'let b: u8 = 1; let c = -b;' ":1:24: error[C204]: Operator '-' expects a signed number operand
1 | let b: u8 = 1; let c = -b;
  |                        ^"
invalid 'let f = 1.5; let c = f & 1;' ":1:24: error[C204]: Operator '&' expects integer operands
1 | let f = 1.5; let c = f & 1;
  |                        ^"
invalid 'let f = 1.5; let c = ~f;' ":1:22: error[C204]: Operator '~' expects an integer operand
1 | let f = 1.5; let c = ~f;
  |                      ^"
invalid 'let c = true << 1;' ":1:14: error[C204]: Operator '<<' expects integer operands
1 | let c = true << 1;
  |              ^~"
invalid 'let n = 1; let c: u8 = n;' ":1:25: error[C241]: Wrong initializer type
1 | let n = 1; let c: u8 = n;
  |                         ^"
invalid 'let c: u8 = u8(3);' ":1:18: error[C241]: Wrong initializer type
1 | let c: u8 = u8(3);
  |                  ^"
invalid 'let c = int("12");' ":1:13: error[C296]: Use int.parse(text) to read a number
1 | let c = int(\"12\");
  |             ^~~~"
invalid 'let c = int(true);' ":1:13: error[C296]: Expected a number to convert
1 | let c = int(true);
  |             ^~~~"
invalid 'let c = int();' ":1:13: error[C104]: Expected an expression
1 | let c = int();
  |             ^"
invalid 'let c = u8.wrap(1.5);' ":1:17: error[C296]: wrap expects an integer
1 | let c = u8.wrap(1.5);
  |                 ^~~"
invalid 'let c = float.wrap(1);' ":1:15: error[C102]: Expected 'parse'
1 | let c = float.wrap(1);
  |               ^~~~"
invalid 'let c = int.parse(12);' ":1:19: error[C208]: parse expects a string
1 | let c = int.parse(12);
  |                   ^~"
invalid 'let c = int.size;' ":1:13: error[C102]: Expected 'parse', 'wrap', 'min' or 'max'
1 | let c = int.size;
  |             ^~~~"
invalid 'let total = 1; total += 1.5;' ":1:22: error[C295]: Operator '+' got int and float. Convert one side with float(...)
1 | let total = 1; total += 1.5;
  |                      ^~"
invalid 'let b: u8 = 1; b <<= 300;' ":1:22: error[C003]: Integer out of range for u8
1 | let b: u8 = 1; b <<= 300;
  |                      ^~~"
invalid 'let b: u8 = 1; for i in b..300 {}' ":1:28: error[C003]: Integer out of range for u8
1 | let b: u8 = 1; for i in b..300 {}
  |                            ^~~"
invalid 'let b: u8 = 1; let n = 2; for i in b..n {}' ":1:37: error[C295]: Operator '..' got u8 and int. Convert one side with int(...)
1 | let b: u8 = 1; let n = 2; for i in b..n {}
  |                                     ^~"
invalid 'for i in 1.5..3 {}' ":1:13: error[C223]: Expected an integer range start
1 | for i in 1.5..3 {}
  |             ^~"
invalid 'struct u8 { x: int }' ":1:8: error[C229]: Duplicate type 'u8'
1 | struct u8 { x: int }
  |        ^~"
invalid 'enum CastError { A }' ":1:6: error[C229]: Duplicate type 'CastError'
1 | enum CastError { A }
  |      ^~~~~~~~~"
invalid 'u8(300);' ":1:8: error[C285]: Handle this Result with '?', '!' or catch
1 | u8(300);
  |        ^"
invalid 'let s = "a" - "b";' ":1:13: error[C204]: Operator '-' expects two numbers
1 | let s = \"a\" - \"b\";
  |             ^"
invalid 'fn f(n: u8) -> u8 { return n; } let c = f(256);' ":1:43: error[C003]: Integer out of range for u8
1 | fn f(n: u8) -> u8 { return n; } let c = f(256);
  |                                           ^~~"
invalid 'fn f(n: int) -> u8 { return u8(n)?; }' ":1:34: error[C240]: Incompatible propagation target
1 | fn f(n: int) -> u8 { return u8(n)?; }
  |                                  ^"

printf 'CAU2\000\000\000i\007\200\004' > "$work/bad.cb"
check_case "reject a literal outside its type" 1 '' "$work/bad.cb: verify (byte 3): Integer out of range
" check "$work/bad.cb"
printf 'CAU2\000\000\000i\002\000' > "$work/bad.cb"
check_case "reject an unknown number type" 1 '' "$work/bad.cb: verify (byte 3): Integer out of range
" check "$work/bad.cb"
printf 'CAU2\000\000\000R\014\000\000\000\000\000\000\000\000R\014\000\000\000\000\000\000\000\000x\014&' > "$work/bad.cb"
check_case "reject a float bit operator" 1 '' "$work/bad.cb: verify (byte 23): Invalid float operator
" check "$work/bad.cb"
printf 'CAU2\000\000\000i\007\000i\010\000x\007+' > "$work/bad.cb"
check_case "reject mixed number operands" 1 '' "$work/bad.cb: verify (byte 9): Invalid number operands
" check "$work/bad.cb"
printf 'CAU2\000\000\000N\000v\001\007' > "$work/bad.cb"
check_case "reject an unchecked narrowing" 1 '' "$work/bad.cb: verify (byte 5): Unsafe conversion
" check "$work/bad.cb"
printf 'CAU2\000\000\000N\000Y\001\040' > "$work/bad.cb"
check_case "reject a conversion without its error type" 1 '' "$work/bad.cb: verify (byte 5): Invalid conversion signature
" check "$work/bad.cb"
printf 'CAU2\000\000\000R\014\000\000\000\000\000\000\000\000$\001' > "$work/bad.cb"
check_case "reject printing a float" 1 '' "$work/bad.cb: verify (byte 13): Expected printable value
" check "$work/bad.cb"

check_case "format text" 0 '' '' fmt --check examples/text.cau
check_case "compile text" 0 '' '' examples/text.cau -o "$work/text.cb"
for script in examples/text.cau "$work/text.cb"; do
  check_case "text, chars and tuples $script" 0 '18 characters, 20 bytes
EL NIÑO COME 🍍
piñas starts at 13
niño
6 vowels, ñ is 241
' '' "$script"
done

cat > "$work/values.cau" <<'EOF'
from "std/console" import { console };
type UserId = int;
type Point = (int, int);
type Link = Option<Node>;
struct Node { value: UserId, next: Link }
struct User { id: int, name: string }
type Shared = User { readonly id };
type Reply = Result<int, string>;
fn divmod(a: int, b: int) -> (int, int) { return (a / b, a % b); }
let (q, r) = divmod(7, 2); console.log("{q} {r}")!;
let t: (u8, float, (string, char)) = (1, 2, ("x", 'ñ'));
console.log("{t.0} {t.1} {t.2.0} {t.2.1} {(1, (2, 3)).1.1}")!;
let (a, b) = (1, "dos"); let (b, a) = (a, b); const (c, _) = (a, 0); console.log("{a} {b} {c}")!;
fn swap(p: Point) -> Point { let (x, y) = p; return (y, x); }
console.log(swap((3, 4)).0)!;
let id: UserId = UserId(u8.max); let n = Node { value: id, next: Some(Node { value: 2, next: None }) };
if let Some(m) = n.next { console.log(m.value + UserId.parse("3")!)!; }
let u: Shared = Shared { id: 1, name: "z" }; u.name = "w"; console.log(u.name)!;
fn rep(n: int) -> Reply { if n > 1 { return Reply.Ok(n); } return Err("bajo"); }
if let Reply.Err(e) = rep(1) { console.log(e)!; }
for c in "añ😀z".chars() { if c == 'z' { break; } console.log("{c} {int(c)}")!; }
let sum = 0; for b in "añ".bytes() { sum += int(b); } console.log(sum)!;
'fuera: for c in "abc".chars() { for d in "xy".chars() { if d == 'y' { continue 'fuera; } if c == 'c' { break 'fuera; } console.log("{c}{d}")!; } }
fn find(s: string, w: char) -> int { let i = 0; for c in s.trim().chars() { if c == w { return i; } i += 1; } return -1; }
console.log(find("  hola ", 'l'))!;
console.log(char(241)!)!; console.log('a' < 'b' && "abc" < "abd" && 'z' != '\'')!; console.log('\u{1F600}')!; console.log("\u{41}{'\n'}\u{e9}")!;
let s = "  Canción Ñandú ";
console.log("{s.length} {s.byte_length} [{s.trim()}] {s.to_upper()} {s.to_lower()} {s.is_empty()} {"".is_empty()}")!;
console.log("{s.contains("ción")} {s.trim().starts_with("Can")} {s.ends_with("x")} {s.index_of("Ñ")!} {s.slice(2, 9)!}")!;
console.log("a-b-c".replace("-", "--").replace("b", "") + "ab".repeat(3) + "{"x".repeat(0).length}")!;
if let None = "abc".slice(1, 9) { console.log("none")!; }
if let None = "abc".index_of("z") { console.log("none")!; }
console.log("abc".slice(3, 3)!.length)!;
console.log(u32('ñ'))!; console.log(u8('ñ')!)!; console.log("{char(0) catch '?'}{char(55296) catch '?'}")!;
let total = 0; fn add() -> void { total += 1; } let (g1, g2) = (1, 2); fn gs() -> int { return g1 + g2; } console.log(gs())!;
EOF
check_case "tuples, aliases, chars and text methods" 0 '3 1
1 2.0 x ñ 3
dos 1 dos
4
5
w
bajo
a 97
ñ 241
😀 128512
469
ax
bx
2
ñ
true
😀
A
é
16 19 [Canción Ñandú]   CANCIÓN ÑANDÚ    canción ñandú  false true
true true false 10 Canción
a----cababab0
none
none
0
241
241
??
3
' '' "$work/values.cau"
stops 'let s = "a".repeat(-1);' ":1:13: runtime error: Negative repeat count
1 | let s = \"a\".repeat(-1);
  |             ^"
stops 'let c = char(55296)!;' ":1:20: runtime error: 55296 does not fit in char
1 | let c = char(55296)!;
  |                    ^"

invalid 'let (a, b) = 1;' ":1:15: error[C297]: Expected a tuple with 2 values
1 | let (a, b) = 1;
  |               ^"
invalid 'let (a, b) = (1, 2, 3);' ":1:23: error[C297]: Expected a tuple with 2 values
1 | let (a, b) = (1, 2, 3);
  |                       ^"
invalid 'let (a, a) = (1, 2);' ":1:9: error[C206]: Duplicate variable 'a'
1 | let (a, a) = (1, 2);
  |         ^"
invalid 'let (a, b): (int, u8) = (1, 300);' ":1:29: error[C003]: Integer out of range for u8
1 | let (a, b): (int, u8) = (1, 300);
  |                             ^~~"
invalid 'let t: (int, string) = (1, 2);' ":1:30: error[C241]: Wrong initializer type
1 | let t: (int, string) = (1, 2);
  |                              ^"
invalid 'let t = (1, 2); t.0 = 3;' ":1:19: error[C271]: The values of a tuple cannot change
1 | let t = (1, 2); t.0 = 3;
  |                   ^"
invalid 'let t = (1, 2); let x = t.2;' ":1:27: error[C251]: This tuple has the positions .0 to .1
1 | let t = (1, 2); let x = t.2;
  |                           ^"
invalid 'let t = (1, 2); let x = t.first;' ":1:27: error[C251]: This tuple has the positions .0 to .1
1 | let t = (1, 2); let x = t.first;
  |                           ^~~~~"
invalid 'let n = 5; let x = n.0;' ":1:22: error[C270]: Expected a tuple before the position
1 | let n = 5; let x = n.0;
  |                      ^"
invalid 'let t = (1, 2); let x = t.0x1;' ":1:27: error[C101]: Expected a tuple position
1 | let t = (1, 2); let x = t.0x1;
  |                           ^~~"
invalid 'fn f() -> void {} let t = (1, f());' ":1:31: error[C292]: void has no value to store
1 | fn f() -> void {} let t = (1, f());
  |                               ^"
invalid '(1, 2);' ":1:1: error[C286]: This expression has no effect
1 | (1, 2);
  | ^"
invalid 'let t: (int) = 1;' ":1:12: error[C100]: Expected ','
1 | let t: (int) = 1;
  |            ^"
invalid 'let t = (1, 2); let u = t == t;' ":1:27: error[C211]: Incompatible comparison operands
1 | let t = (1, 2); let u = t == t;
  |                           ^~"
invalid 'let s = "{(1, 2)}";' ":1:11: error[C293]: Only numbers, bool, char and string values fit in a string
1 | let s = \"{(1, 2)}\";
  |           ^"
invalid 'type A = B; type B = A;' ":1:6: error[C287]: Type 'A' refers to itself
1 | type A = B; type B = A;
  |      ^"
invalid 'type A = Option<A>;' ":1:6: error[C287]: Type 'A' refers to itself
1 | type A = Option<A>;
  |      ^"
invalid 'type A = void;' ":1:10: error[C292]: void has no value to store
1 | type A = void;
  |          ^~~~"
invalid 'type A = int; type A = bool;' ":1:20: error[C229]: Duplicate type 'A'
1 | type A = int; type A = bool;
  |                    ^"
invalid 'type int = bool;' ":1:6: error[C229]: Duplicate type 'int'
1 | type int = bool;
  |      ^~~"
invalid 'struct S { x: int } type T = S; impl T { fn f(this) -> int { return 1; } } type S = int;' ":1:81: error[C229]: Duplicate type 'S'
1 | struct S { x: int } type T = S; impl T { fn f(this) -> int { return 1; } } type S = int;
  |                                                                                 ^"
invalid 'type P = (int, int); let p = P { x: 1 };' ":1:30: error[C297]: Write a tuple as (a, b)
1 | type P = (int, int); let p = P { x: 1 };
  |                              ^"
invalid 'type N = int; if let N.A = 1 {}' ":1:22: error[C215]: Expected an enum variant
1 | type N = int; if let N.A = 1 {}
  |                      ^"
invalid 'struct U { id: int, n: int } type R = U { readonly id }; let r: R { readonly n } = U { id: 1, n: 2 }; r.id = 3;' ":1:105: error[C271]: Cannot assign to readonly field 'id'
1 | struct U { id: int, n: int } type R = U { readonly id }; let r: R { readonly n } = U { id: 1, n: 2 }; r.id = 3;
  |                                                                                                         ^~"
invalid 'type R = Missing;' ":1:10: error[C213]: Expected a type
1 | type R = Missing;
  |          ^~~~~~~"
invalid 'struct A { pair: (A, int) }' ":1:8: error[C287]: Type 'A' always contains another 'A'. Use Option to end it
1 | struct A { pair: (A, int) }
  |        ^"
invalid 'let c = '\''ab'\'';' ":1:9: error[C005]: A char holds one character. Write text with double quotes
1 | let c = 'ab';
  |         ^~~"
invalid 'let c = '\'''\'';' ":1:9: error[C007]: Expected a character or a loop label after apostrophe
1 | let c = '';
  |         ^"
invalid 'let c = '\''\q'\'';' ":1:9: error[C005]: Invalid character or unsupported escape
1 | let c = '\\q';
  |         ^~"
invalid 'let c = '\''\u{D800}'\'';' ":1:9: error[C005]: Invalid character or unsupported escape
1 | let c = '\\u{D800}';
  |         ^~~~~~~~"
invalid 'let c = '\''\u{110000}'\'';' ":1:9: error[C005]: Invalid character or unsupported escape
1 | let c = '\\u{110000}';
  |         ^~~~~~~~~~"
invalid 'let s = "\u{0}";' ":1:10: error[C005]: Invalid string byte or unsupported escape
1 | let s = \"\\u{0}\";
  |          ^"
invalid 'let c = '\''a'\'' + 1;' ":1:13: error[C204]: Operator '+' expects two numbers or two strings
1 | let c = 'a' + 1;
  |             ^"
invalid 'let c = '\''a'\'' == "a";' ":1:13: error[C211]: Incompatible comparison operands
1 | let c = 'a' == \"a\";
  |             ^~"
invalid 'let c: char = 65;' ":1:17: error[C241]: Wrong initializer type
1 | let c: char = 65;
  |                 ^"
invalid 'let c = char(1.5);' ":1:14: error[C296]: Only integers convert to and from char
1 | let c = char(1.5);
  |              ^~~"
invalid 'let c = float('\''a'\'');' ":1:15: error[C296]: Only integers convert to and from char
1 | let c = float('a');
  |               ^~~"
invalid 'let c = char.max;' ":1:14: error[C102]: Convert with char(...)
1 | let c = char.max;
  |              ^~~"
invalid 'let c = u8.wrap('\''a'\'');' ":1:17: error[C296]: wrap expects an integer
1 | let c = u8.wrap('a');
  |                 ^~~"
invalid 'let s = "a".size;' ":1:13: error[C256]: Unknown method 'size' of string
1 | let s = \"a\".size;
  |             ^~~~"
invalid 'let s = "a".trim;' ":1:17: error[C100]: Expected '('
1 | let s = \"a\".trim;
  |                 ^"
invalid 'let s = "a".contains(1);' ":1:23: error[C210]: Wrong type for argument 1 of 'contains'
1 | let s = \"a\".contains(1);
  |                       ^"
invalid 'let s = "a".contains();' ":1:22: error[C104]: Expected an expression
1 | let s = \"a\".contains();
  |                      ^"
invalid 'let s = "a".trim(1);' ":1:18: error[C100]: Expected ')'
1 | let s = \"a\".trim(1);
  |                  ^"
invalid 'for c in "abc" {}' ":1:16: error[C108]: Use chars() or bytes() to visit a string
1 | for c in \"abc\" {}
  |                ^"
invalid 'for c in 5 {}' ":1:12: error[C108]: Expected a range, a list or an array
1 | for c in 5 {}
  |            ^"
invalid 'for c in "abc".chars() { c = '\''x'\''; }' ":1:26: error[C289]: Cannot reassign 'c' because it is a loop variable
1 | for c in \"abc\".chars() { c = 'x'; }
  |                          ^"
invalid '"a".length;' ":1:1: error[C286]: This expression has no effect
1 | \"a\".length;
  | ^~~"

printf 'CAU2\000\000\000i\015\200\340\006' > "$work/bad.cb"
check_case "reject an invalid char" 1 '' "$work/bad.cb: verify (byte 3): Integer out of range
" check "$work/bad.cb"
printf 'CAU2\000\000\000N\000v\001\015' > "$work/bad.cb"
check_case "reject an unchecked char conversion" 1 '' "$work/bad.cb: verify (byte 5): Invalid conversion
" check "$work/bad.cb"
printf 'CAU2\000\000\000Sa\000O\077\001' > "$work/bad.cb"
check_case "reject an unknown text method" 1 '' "$work/bad.cb: verify (byte 6): Unknown text method
" check "$work/bad.cb"
printf 'CAU2\000\000\000O\000\001' > "$work/bad.cb"
check_case "reject a text method without operands" 1 '' "$work/bad.cb: verify (byte 3): Stack underflow
" check "$work/bad.cb"
printf 'CAU2\000\000\000N\000X\015\000\000' > "$work/bad.cb"
check_case "reject iterating a number" 1 '' "$work/bad.cb: verify (byte 5): Expected text operand
" check "$work/bad.cb"

check_case "format lists" 0 '' '' fmt --check examples/lists.cau
check_case "compile lists" 0 '' '' examples/lists.cau -o "$work/lists.cb"
for script in examples/lists.cau "$work/lists.cb"; do
  check_case "lists $script" 0 'Ana: 20, best 9
Luis: 12, best 10
. . .
. x .
. . .
2 Beto, Carla, Eva
nobody
' '' "$script"
done

cat > "$work/lists.cau" <<'EOF'
from "std/console" import { console };
struct P { x: int, tags: string[] }
struct Tree { value: int, children: Tree[] }
let a: int[3] = [10, 20, 30]; let b = a; b[0] = 99; console.log("{a[0]} {a.length} {a[1] + 1}")!;
let l = [10, 20]; l.push(30); l.extend([40, 50]); l.extend(a); l.extend(l);
console.log("{l.length} {l[0]!} {l[99] catch -1} {l.capacity >= 16}")!;
let i = 1; l[i] = 7; l[i] += 5; l[i + 1] -= 1; console.log("{l[1]!} {l[2]!} {a[i]!}")!;
fn show(t: int[]) -> string { let s = ""; for n in t { s += "{n},"; } return "[" + s + "]"; }
let c = l.slice(0, 5)!; c.sort(); console.log(show(c))!; c.reverse(); c.insert(1, 5); console.log(show(c))!;
console.log("{c.pop()!} {c.remove(0)!} {c.first()!} {c.last()!} {c.contains(12)} {c.index_of(12)!} {c.index_of(1000) catch -1}")!;
let d = c.clone(); d.clear(); console.log("{d.is_empty()} {c.length}")!; if let None = d.pop() { console.log("none")!; }
let m: float[] = [1, 2.5, x()]; fn x() -> float { return -1; } m.sort(); console.log("{m[0]!} {m[1]!}")!;
let u: u8 = 3; let us = [1, u, 2]; console.log(us[1]! + 250)!; let mix = [1, 2.5]; console.log(mix[0]!)!;
let ps = [P { x: 1, tags: ["a"] }]; ps.push(P { x: 2, tags: [] }); ps[1]!.x += 40; ps[1]!.tags.push("z"); let p = ps[1]!; console.log("{p.x} {p.tags[0]!} {ps[0]!.tags.length}")!;
let t = Tree { value: 1, children: [Tree { value: 2, children: [] }, Tree { value: 3, children: [Tree { value: 4, children: [] }] }] };
fn total(t: Tree) -> int { let s = t.value; for k in t.children { s += total(k); } return s; } console.log(total(t))!;
let g: int[2][3] = [[1, 2], [3, 4], [5, 6]]; g[2][1] += 10; console.log(g[2][1])!;
let grid: bool[][] = []; for r in 0..3 { grid.push([false; 4]); } grid[1]![2] = true; console.log("{grid[1]![2]!} {grid[0]![2]!}")!;
let words = "uno,dos,,tres".split(","); console.log("{words.length} {words.join("|")}")!; words.sort(); console.log(words.join(" "))!;
let cs = "añ😀".chars(); cs.reverse(); console.log(cs.join("-"))!; console.log("ñ".bytes()[1]!)!; console.log("abc".split("").length)!;
for w in "a b c".split(" ") { if w == "b" { continue; } console.log(w)!; }
let zeros: u8[10] = [0; 10]; let n = 4; let opts: Option<string>[] = [None; n]; opts[2] = Some("hey"); console.log("{zeros.length} {opts[2]! catch "?"} {opts[1]! catch "?"}")!;
if let Err(_) = l.set(500, 1) { console.log("err")!; }
l.set(500, 1) catch e { match e { .OutOfRange(m) => { console.log(m)!; } } };
l.set(0, 1)!; let count = 0; fn next() -> int { count += 1; return count; } l[next()] += 100; console.log("{l[1]!} {count}")!;
type Names = string[]; let ns: Names = []; ns.push("x"); for q in ns { ns.push("y"); } console.log(ns.length)!;
let pairs = [(1, "a"), (2, "b")]; for pr in pairs { let (k, v) = pr; console.log("{k}{v}")!; }
let glob: P[] = []; fn add(p: P) -> void { glob.push(p); } add(P { x: 5, tags: [] }); console.log(glob[0]!.x)!;
'o: for x1 in [1, 2, 3] { for y1 in [1, 2, 3] { if y1 == 2 { continue 'o; } if x1 == 3 { break 'o; } console.log(x1 * y1)!; } }
fn find(v: string[], s: string) -> Option<int> { let i = 0; for x in v { if x == s { return Some(i); } i += 1; } return None; } console.log(find(["a", "b"], "b")!)!;
let big: int[] = []; for i in 0..300 { big.push(i * 7 % 1000); } big.sort(); console.log("{big[0]!} {big[299]!}")!;
let texts: string[] = []; for i in 0..3000 { texts.push("t{i}"); } console.log(texts[2999]!)!;
EOF
check_case "arrays, lists and their methods" 0 '99 3 21
16 10 -1 true
12 29 20
[10,12,29,40,50,]
[50,5,40,29,12,10,]
10 50 5 12 true 3 -1
true 4
none
-1.0 1.0
253
1.0
42 z 1
10
16
true false
4 uno|dos||tres
 dos tres uno
😀-ñ-a
177
1
a
c
10 hey ?
err
Position 500 does not exist, the length is 16
112 1
2
1a
2b
5
1
2
1
0 995
t2999
' '' "$work/lists.cau"
stops 'let l = [1, 2]; l[2] = 5;' ":1:18: runtime error: Position 2 does not exist, the length is 2
1 | let l = [1, 2]; l[2] = 5;
  |                  ^"
stops 'let l = [1, 2]; l[-1] += 5;' ":1:18: runtime error: Position -1 does not exist, the length is 2
1 | let l = [1, 2]; l[-1] += 5;
  |                  ^"
stops 'let a: int[2] = [1, 2]; let i = 2; a[i] = 5;' ":1:37: runtime error: Position 2 does not exist, the length is 2
1 | let a: int[2] = [1, 2]; let i = 2; a[i] = 5;
  |                                     ^"
stops 'let l = [1]; l.insert(3, 1);' ":1:16: runtime error: Position 3 does not exist, the length is 1
1 | let l = [1]; l.insert(3, 1);
  |                ^"
stops 'let l = [1]; l.reserve(-1);' ":1:16: runtime error: Negative length
1 | let l = [1]; l.reserve(-1);
  |                ^"
stops 'let n = -1; let l = [0; n];' ":1:21: runtime error: Negative length
1 | let n = -1; let l = [0; n];
  |                     ^"
stops 'let l = [1]; let x = l[4]!;' ":1:26: runtime error: Expected a value but found None
1 | let l = [1]; let x = l[4]!;
  |                          ^"
invalid 'let a: int[3] = [1, 2];' ":1:22: error[C300]: Expected 3 values but found 2
1 | let a: int[3] = [1, 2];
  |                      ^"
invalid 'let a: int[3] = [1, 2, 3]; a[3] = 1;' ":1:30: error[C304]: This array has the positions 0 to 2
1 | let a: int[3] = [1, 2, 3]; a[3] = 1;
  |                              ^"
invalid 'let a: int[3] = [1, 2, 3]; let b = a[-1];' ":1:38: error[C304]: This array has the positions 0 to 2
1 | let a: int[3] = [1, 2, 3]; let b = a[-1];
  |                                      ^"
invalid 'let a: int[3] = [1, 2, 3]; a.push(4);' ":1:30: error[C301]: An array cannot change its size. Use a list for 'push'
1 | let a: int[3] = [1, 2, 3]; a.push(4);
  |                              ^~~~"
invalid 'let a: int[3] = [1, 2, 3]; let b = a.capacity;' ":1:38: error[C301]: An array cannot change its size. Use a list for 'capacity'
1 | let a: int[3] = [1, 2, 3]; let b = a.capacity;
  |                                      ^~~~~~~~"
invalid 'let a: int[0] = [];' ":1:12: error[C300]: An array needs between 1 and 4294967295 values
1 | let a: int[0] = [];
  |            ^"
invalid 'let a = [];' ":1:9: error[C299]: Write the type of an empty list, as in let a: int[] = [];
1 | let a = [];
  |         ^"
invalid 'let a = [1, "a"];' ":1:11: error[C305]: All the elements must have the same type
1 | let a = [1, \"a\"];
  |           ^"
invalid 'let a: u8[] = [1, 300];' ":1:19: error[C003]: Integer out of range for u8
1 | let a: u8[] = [1, 300];
  |                   ^~~"
invalid 'let a = [1, 2]; let b: int = a[0];' ":1:34: error[C241]: Wrong initializer type
1 | let a = [1, 2]; let b: int = a[0];
  |                                  ^"
invalid 'let a = [1, 2]; a[0] = "x";' ":1:27: error[C305]: Wrong type for this element
1 | let a = [1, 2]; a[0] = \"x\";
  |                           ^"
invalid 'let a = [1, 2]; a[true] = 1;' ":1:23: error[C303]: Expected an int position
1 | let a = [1, 2]; a[true] = 1;
  |                       ^"
invalid 'let a = [1, 2]; let b: u8 = 1; let c = a[b];' ":1:43: error[C303]: Expected an int position
1 | let a = [1, 2]; let b: u8 = 1; let c = a[b];
  |                                           ^"
invalid 'let a = "abc"[0];' ":1:14: error[C303]: Strings have no positions. Use slice or chars()
1 | let a = \"abc\"[0];
  |              ^"
invalid 'let a = 5; let b = a[0];' ":1:21: error[C303]: Expected a list or an array before the position
1 | let a = 5; let b = a[0];
  |                     ^"
invalid 'let a = 5; a[0] = 1;' ":1:13: error[C303]: Expected a list or an array before the position
1 | let a = 5; a[0] = 1;
  |             ^"
invalid 'let a = [1, 2]; let b = a.size;' ":1:27: error[C256]: Unknown method 'size' of a list
1 | let a = [1, 2]; let b = a.size;
  |                           ^~~~"
invalid 'let a = [1, 2]; a.push("x");' ":1:27: error[C210]: Wrong type for argument 1 of 'push'
1 | let a = [1, 2]; a.push(\"x\");
  |                           ^"
invalid 'let a = [1, 2]; a.push();' ":1:24: error[C104]: Expected an expression
1 | let a = [1, 2]; a.push();
  |                        ^"
invalid 'let a = [1, 2]; a.push(1, 2);' ":1:25: error[C100]: Expected ')'
1 | let a = [1, 2]; a.push(1, 2);
  |                         ^"
invalid 'let a = [1, 2]; a.extend(["x"]);' ":1:30: error[C305]: All the elements must have the same type
1 | let a = [1, 2]; a.extend([\"x\"]);
  |                              ^"
invalid 'let a = [1, 2]; a.set(0, 1);' ":1:28: error[C285]: Handle this Result with '?', '!' or catch
1 | let a = [1, 2]; a.set(0, 1);
  |                            ^"
invalid 'let a = [1, 2]; let b = a.join(",");' ":1:27: error[C302]: 'join' needs elements of type char or string
1 | let a = [1, 2]; let b = a.join(\",\");
  |                           ^~~~"
invalid 'let a = [true]; a.sort();' ":1:19: error[C302]: 'sort' needs elements of type numbers, char or string
1 | let a = [true]; a.sort();
  |                   ^~~~"
invalid 'struct P { x: int } let a = [P { x: 1 }]; let b = a.contains(P { x: 1 });' ":1:53: error[C302]: 'contains' needs elements of type numbers, bool, char or string
1 | struct P { x: int } let a = [P { x: 1 }]; let b = a.contains(P { x: 1 });
  |                                                     ^~~~~~~~"
invalid 'struct P { x: int } let a = [P { x: 1 }; 3];' ":1:30: error[C306]: Every position would share the same value. Add them in a loop
1 | struct P { x: int } let a = [P { x: 1 }; 3];
  |                              ^"
invalid 'let a = [[0; 3]; 3];' ":1:10: error[C306]: Every position would share the same value. Add them in a loop
1 | let a = [[0; 3]; 3];
  |          ^"
invalid 'let n = 3; let a: int[3] = [0; n];' ":1:32: error[C300]: Expected the length 3 of the array
1 | let n = 3; let a: int[3] = [0; n];
  |                                ^"
invalid 'let a: int[3] = [0; 4];' ":1:21: error[C300]: Expected the length 3 of the array
1 | let a: int[3] = [0; 4];
  |                     ^"
invalid 'let a = [0; "x"];' ":1:16: error[C303]: Expected an int length
1 | let a = [0; \"x\"];
  |                ^"
invalid 'let a = [1, 2]; let b = a == a;' ":1:27: error[C211]: Incompatible comparison operands
1 | let a = [1, 2]; let b = a == a;
  |                           ^~"
invalid 'from "std/console" import { console }; console.log([1])!;' ":1:55: error[C236]: Print the elements of a list one by one or use join
1 | from \"std/console\" import { console }; console.log([1])!;
  |                                                       ^"
invalid 'let s = "{[1]}";' ":1:11: error[C293]: Only numbers, bool, char and string values fit in a string
1 | let s = \"{[1]}\";
  |           ^"
invalid 'for x in 5 {}' ":1:12: error[C108]: Expected a range, a list or an array
1 | for x in 5 {}
  |            ^"
invalid 'for x in "abc" {}' ":1:16: error[C108]: Use chars() or bytes() to visit a string
1 | for x in \"abc\" {}
  |                ^"
invalid 'for x in [1, 2] { x = 3; }' ":1:19: error[C289]: Cannot reassign 'x' because it is a loop variable
1 | for x in [1, 2] { x = 3; }
  |                   ^"
invalid 'struct P { x: int } let l: P[] = []; let p = P { x: 1 }; l.push(p); let q = move p;' ":1:82: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } let l: P[] = []; let p = P { x: 1 }; l.push(p); let q = move p;
  |                                                                                  ^"
invalid 'struct P { x: int } let l: P[] = []; fn keep(p: P) -> void { l.push(p); } let p = P { x: 1 }; keep(p); let q = move p;' ":1:117: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } let l: P[] = []; fn keep(p: P) -> void { l.push(p); } let p = P { x: 1 }; keep(p); let q = move p;
  |                                                                                                                     ^"
invalid 'struct P { x: int } let l = [P { x: 1 }]; fn get() -> P { return l[0]!; } let p = get(); let q = move p;' ":1:103: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } let l = [P { x: 1 }]; fn get() -> P { return l[0]!; } let p = get(); let q = move p;
  |                                                                                                       ^"
invalid 'let a = [1, 2]; let b = move a;' ":1:30: error[C277]: Expected a struct variable after 'move'
1 | let a = [1, 2]; let b = move a;
  |                              ^"
invalid 'struct Bad { inner: Bad[2] }' ":1:8: error[C287]: Type 'Bad' always contains another 'Bad'. Use Option to end it
1 | struct Bad { inner: Bad[2] }
  |        ^~~"
invalid 'let a = [1]; a[0]! = 2;' ":1:20: error[C294]: Cannot assign to this expression
1 | let a = [1]; a[0]! = 2;
  |                    ^"
invalid 'let a = [1]; [1][0] = 2;' ":1:21: error[C294]: Cannot assign to this expression
1 | let a = [1]; [1][0] = 2;
  |                     ^"
invalid 'fn f() -> void {} let a = [f()];' ":1:28: error[C292]: void has no value to store
1 | fn f() -> void {} let a = [f()];
  |                            ^"
invalid 'let a: void[] = [];' ":1:8: error[C292]: void has no value to store
1 | let a: void[] = [];
  |        ^~~~"
invalid 'let a = [1, 2; 3];' ":1:14: error[C100]: Expected ']'
1 | let a = [1, 2; 3];
  |              ^"
invalid 'let a = [1 2];' ":1:12: error[C100]: Expected ']'
1 | let a = [1 2];
  |            ^"
invalid 'type L = int[]; let a = L.x;' ":1:25: error[C215]: Expected a struct or an enum
1 | type L = int[]; let a = L.x;
  |                         ^"
invalid 'let a: Option<int> = [1, 2];' ":1:28: error[C241]: Wrong initializer type
1 | let a: Option<int> = [1, 2];
  |                            ^"
invalid '[1, 2];' ":1:1: error[C286]: This expression has no effect
1 | [1, 2];
  | ^"

printf 'CAU2\001l\002\001\001\000\000' > "$work/bad.cb"
check_case "reject a list type with two members" 1 '' "$work/bad.cb: verify (byte 1): Invalid list type
" check "$work/bad.cb"
printf 'CAU2\001a\001\001\000\000\000' > "$work/bad.cb"
check_case "reject an empty array type" 1 '' "$work/bad.cb: verify (byte 1): Invalid array length
" check "$work/bad.cb"
printf 'CAU2\001a\001\001\002\000\000N\000#\040\001' > "$work/bad.cb"
check_case "reject the wrong number of array values" 1 '' "$work/bad.cb: verify (byte 9): Invalid list type
" check "$work/bad.cb"
printf 'CAU2\001l\001\001\000\000Sa\000#\040\001' > "$work/bad.cb"
check_case "reject a list element of another type" 1 '' "$work/bad.cb: verify (byte 9): Invalid list element
" check "$work/bad.cb"
printf 'CAU2\001l\001\001\000\000#\040\000@\077\001\001' > "$work/bad.cb"
check_case "reject an unknown list method" 1 '' "$work/bad.cb: verify (byte 9): Unknown list method
" check "$work/bad.cb"
printf 'CAU2\001a\001\001\002\000\000N\000N\000#\040\002N\000@\004\001\037' > "$work/bad.cb"
check_case "reject changing the size of an array" 1 '' "$work/bad.cb: verify (byte 16): Invalid list method
" check "$work/bad.cb"
printf 'CAU2\001l\001\001\000\000N\000N\000)' > "$work/bad.cb"
check_case "reject a position in a number" 1 '' "$work/bad.cb: verify (byte 10): Expected list and position
" check "$work/bad.cb"
printf 'CAU2\001l\001\001\000\000#\040\000N\000Sa\000;' > "$work/bad.cb"
check_case "reject writing another type in a list" 1 '' "$work/bad.cb: verify (byte 14): Invalid list element
" check "$work/bad.cb"
printf 'CAU2\001l\001\001\000\000N\000:\000\000' > "$work/bad.cb"
check_case "reject iterating without a list" 1 '' "$work/bad.cb: verify (byte 8): Expected list operand
" check "$work/bad.cb"

check_case "format modules" 0 '' '' fmt --check examples/modules.cau
check_case "format a folder module" 0 '' '' fmt --check examples/shapes/index.cau
check_case "compile modules" 0 '' '' examples/modules.cau -o "$work/modules.cb"
for script in examples/modules.cau "$work/modules.cb"; do
  check_case "modules $script" 0 '12 25 12
' '' "$script"
done

mkdir "$work/shapes" "$work/deep"
cat > "$work/shapes/index.cau" <<'EOF'
from "../util.cau" import { square, log };
export { Color as Paint, scale } from "./color.cau";
export struct Point { x: int, y: int }
impl Point { static fn new(x: int, y: int) -> Self { return Self { x: x, y: y }; } fn norm(this) -> int { return square(this.x) + square(this.y); } }
export type Points = Point[];
export enum Shape { Dot(Point), Line(Point, Point), Empty }
struct Hidden { v: int }
export fn hidden() -> Hidden { return Hidden { v: 7 }; }
fn helper() -> int { return 1; }
export fn helped() -> int { return helper(); }
log("shapes");
EOF
cat > "$work/shapes/color.cau" <<'EOF'
from "../util.cau" import { log };
export enum Color { Red, Mix(int) }
export const scale = 3;
fn helper() -> int { return 2; }
export fn other() -> int { return helper() + scale; }
log("color");
EOF
cat > "$work/util.cau" <<'EOF'
from "std/console" import { console };
export let count = 0;
export let items: string[] = [];
export fn square(n: int) -> int { count += 1; return n * n; }
export fn log(s: string) -> void { items.push(s); console.log("load {s}")!; }
export let (low, high) = (1, 9);
let secret = 5;
export type Id = int;
EOF
cat > "$work/main.cau" <<'EOF'
from "std/console" import { console as out };
from "./shapes" import { Point, Points, Shape, Paint, scale, hidden, helped };
from "./shapes/color.cau" import { other as helper, Color };
from "./deep/../util.cau" import { count, items, square as sq, low, high, Id };
struct Hidden { w: string }
let id: Id = 4;
let ps: Points = [Point { x: 1, y: 2 }, Point.new(3, 4)];
for p in ps { out.log("{p.norm()} {count}")!; }
fn show(s: Shape) -> string { return match s { Shape.Dot(p) => "dot {p.x}", .Line(a, b) => "line {a.x} {b.y}", .Empty => "empty" }; }
out.log(show(Shape.Line(ps[0]!, ps[1]!)))!;
let c: Color = Paint.Mix(scale);
out.log(match c { Paint.Red => 0, Color.Mix(n) => n })!;
if let Paint.Mix(n) = c { out.log(n + id)!; }
fn total() -> int { return count + sq(2) + helper() + helped() + low + high; }
out.log("{total()} {count} {hidden().v} {Hidden { w: "w" }.w} {items.join(",")}")!;
fn f(scale: int) -> int { return scale; }
out.log(f(8))!;
EOF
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
cat > "$work/own.cau" <<'EOF'
export fn big() -> int { return 1; }
struct Q { a: int }
export let q = Q { a: 1 };
EOF
check_case "imports, aliases, folders and exports" 0 'load color
load shapes
5 2
25 4
line 1 4
3
7
24 5 7 w color,shapes
8
' '' "$work/main.cau"
check_case "import cycle" 1 '' "$work/b.cau:1:6: error[C309]: Import cycle: './a.cau' already imports this file
1 | from \"./a.cau\" import { y };
  |      ^~~~~~~~~
" "$work/a.cau"
invalid 'from "./nope.cau" import { a };' ":1:6: error[C307]: Cannot open './nope.cau'
1 | from \"./nope.cau\" import { a };
  |      ^~~~~~~~~~~~"
invalid 'from "./util" import { count };' ":1:6: error[C307]: Write the extension of the file: \"./util.cau\"
1 | from \"./util\" import { count };
  |      ^~~~~~~~"
invalid 'from "./none" import { count };' ":1:6: error[C307]: Cannot open './none/index.cau'
1 | from \"./none\" import { count };
  |      ^~~~~~~~"
invalid 'from "util.cau" import { count };' ":1:6: error[C310]: Unknown module 'util.cau'. The path of a file starts with ./ or ../
1 | from \"util.cau\" import { count };
  |      ^~~~~~~~~~"
invalid 'from "std/foo" import { get };' ":1:6: error[C310]: Unknown module 'std/foo'
1 | from \"std/foo\" import { get };
  |      ^~~~~~~~~"
invalid 'from "std/console" import { get };' ":1:29: error[C201]: Unknown import 'get'
1 | from \"std/console\" import { get };
  |                             ^~~"
invalid 'from "" import { get };' ":1:6: error[C103]: Invalid module path
1 | from \"\" import { get };
  |      ^~"
invalid 'from "./error.cau" import { get };' ":1:6: error[C309]: Import cycle: './error.cau' already imports this file
1 | from \"./error.cau\" import { get };
  |      ^~~~~~~~~~~~~"
invalid 'from "./util.cau" import { secret };' ":1:28: error[C308]: 'secret' is private. Write 'export' before it in './util.cau'
1 | from \"./util.cau\" import { secret };
  |                            ^~~~~~"
invalid 'from "./util.cau" import { nope };' ":1:28: error[C308]: Unknown name 'nope' in './util.cau'
1 | from \"./util.cau\" import { nope };
  |                            ^~~~"
invalid 'from "./util.cau" import { count, count };' ":1:35: error[C202]: Duplicate import 'count'
1 | from \"./util.cau\" import { count, count };
  |                                   ^~~~~"
invalid 'from "./util.cau" import { count }; count = 4;' ":1:37: error[C289]: Cannot reassign 'count' because it is imported
1 | from \"./util.cau\" import { count }; count = 4;
  |                                     ^~~~~"
invalid 'from "./util.cau" import { count }; fn f() -> void { count += 4; }' ":1:54: error[C289]: Cannot reassign 'count' because it is imported
1 | from \"./util.cau\" import { count }; fn f() -> void { count += 4; }
  |                                                      ^~~~~"
invalid 'from "./util.cau" import { square }; fn square() -> void {}' ":1:41: error[C202]: 'square' is already imported
1 | from \"./util.cau\" import { square }; fn square() -> void {}
  |                                         ^~~~~~"
invalid 'from "./shapes" import { Point }; struct Point { x: int }' ":1:42: error[C202]: 'Point' is already imported
1 | from \"./shapes\" import { Point }; struct Point { x: int }
  |                                          ^~~~~"
invalid 'from "./shapes" import { Point }; impl Point { fn a(this) -> int { return 1; } }' ":1:40: error[C258]: 'impl' must be in the file that declares 'Point'
1 | from \"./shapes\" import { Point }; impl Point { fn a(this) -> int { return 1; } }
  |                                        ^~~~~"
invalid 'from "./own.cau" import { q }; let r = move q;' ":1:45: error[C278]: Cannot move 'q' because it is imported
1 | from \"./own.cau\" import { q }; let r = move q;
  |                                             ^"
invalid 'export { count } from "./util.cau"; export let count = 1;' ":1:10: error[C202]: Duplicate export 'count'
1 | export { count } from \"./util.cau\"; export let count = 1;
  |          ^~~~~"
invalid 'export impl X {}' ":1:8: error[C312]: Export the type. Its methods go with it
1 | export impl X {}
  |        ^~~~"
invalid 'fn f() -> void { export let x = 1; }' ":1:25: error[C100]: Expected ';'
1 | fn f() -> void { export let x = 1; }
  |                         ^~~"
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

check_case "format math" 0 '' '' fmt --check examples/math.cau
check_case "compile math" 0 '' '' examples/math.cau -o "$work/math.cb"
for script in examples/math.cau "$work/math.cb"; do
  check_case "math $script" 0 '3.14
19.63
2.5 12.0
' '' "$script"
done
cat > "$work/math.cau" <<'EOF'
from "std/console" import { console };
from "std/math" import { pi, tau, e, sqrt, pow, hypot, ln, exp, sin, atan2, floor, ceil, round, trunc, abs, min, max, clamp, is_nan, is_finite, log2, log10, cbrt };
console.log("{pi} {tau} {e}")!;
console.log("{sqrt(2)} {pow(2, 10)} {hypot(3, 4)} {ln(e)} {exp(0)} {log2(8)} {log10(1000)}")!;
console.log("{floor(-1.5)} {ceil(1.2)} {round(-2.5)} {trunc(-1.7)} {abs(-3)} {abs(-0.0)} {min(1, 2)} {max(1, 2)} {clamp(9, 0, 5)}")!;
console.log("{is_nan(sqrt(-1))} {is_finite(1)} {is_finite(1.0 / 0.0)} {is_nan(max(1, sqrt(-1)))} {is_nan(min(sqrt(-1), 1))} {is_nan(clamp(sqrt(-1), 0, 1))}")!;
console.log(int(round(sqrt(144)))! + 1)!;
fn area(r: float) -> float { return pi * r * r; } console.log(area(2))!;
console.log("{sin(0)} {atan2(1, 1) * 4 == pi}")!;
EOF
check_case "every kind of std/math function" 0 '3.141592653589793 6.283185307179586 2.718281828459045
1.4142135623730951 1024.0 5.0 1.0 1.0 3.0 3.0
-2.0 2.0 -3.0 -1.0 3.0 0.0 1.0 2.0 5.0
true true false true true true
13
12.566370614359172
0.0 true
' '' "$work/math.cau"
invalid 'native fn sqrt(x: float) -> float;' ":1:11: error[C313]: Only std modules can declare native functions
1 | native fn sqrt(x: float) -> float;
  |           ^~~~"
invalid 'from "std/math" import { sqrt }; let x = sqrt("a");' ":1:50: error[C210]: Wrong type for argument 1 of 'sqrt'
1 | from \"std/math\" import { sqrt }; let x = sqrt(\"a\");
  |                                                  ^"
invalid 'from "std/math" import { nope };' ":1:26: error[C308]: Unknown name 'nope' in 'std/math'
1 | from \"std/math\" import { nope };
  |                          ^~~~"
invalid 'from "std/mat" import { sqrt };' ":1:6: error[C310]: Unknown module 'std/mat'
1 | from \"std/mat\" import { sqrt };
  |      ^~~~~~~~~"
printf 'CAU2\000\000\0000\000\012std/math.x' > "$work/bad.cb"
check_case "reject an unknown native function" 1 '' "$work/bad.cb: verify (byte 3): Unknown native function, this file needs another version of Cauce
" check "$work/bad.cb"
printf 'CAU2\000\000\000R\014\000\000\000\000\000\000\000\0000\001\015std/math.sqrt' > "$work/bad.cb"
check_case "reject a native index out of order" 1 '' "$work/bad.cb: verify (byte 13): Invalid native index
" check "$work/bad.cb"
printf 'CAU2\000\000\000N\0000\000\015std/math.sqrt' > "$work/bad.cb"
check_case "reject a native argument of another type" 1 '' "$work/bad.cb: verify (byte 5): Invalid argument type
" check "$work/bad.cb"
printf 'CAU2\000\000\0000\000\015std/math.sqrt' > "$work/bad.cb"
check_case "reject a native call without arguments" 1 '' "$work/bad.cb: verify (byte 3): Stack underflow
" check "$work/bad.cb"
printf 'CAU2\000\000\0000\000\077std' > "$work/bad.cb"
check_case "reject a truncated native name" 1 '' "$work/bad.cb: verify (byte 3): Missing native function
" check "$work/bad.cb"
stops 'enum E { A } fn f() -> int ! E { fail E.A; } let x = f()!;' ":1:57: runtime error: Expected Ok but found an error
1 | enum E { A } fn f() -> int ! E { fail E.A; } let x = f()!;
  |                                                         ^"

check_case "format generics" 0 '' '' fmt --check examples/generics.cau
check_case "compile generics" 0 '' '' examples/generics.cau -o "$work/generics.cb"
for script in examples/generics.cau "$work/generics.cb"; do
  check_case "generics $script" 0 'Eva
one 1 2
' '' "$script"
done
cat > "$work/generics.cau" <<'EOF'
from "std/console" import { console };

struct Stack<T> {
  private items: T[],
  name: string
}

impl Stack<T> {
  static fn new(name: string) -> Self {
    return Self { items: [], name: name };
  }
  fn push(this, item: T) -> void {
    this.items.push(item);
  }
  fn pop(this) -> Option<T> {
    return this.items.pop();
  }
  fn size(this) -> int {
    return this.items.length;
  }
  fn pair<U>(this, other: U) -> (Option<T>, U) {
    return (this.items.last(), other);
  }
  fn join_with(this, other: Stack<T>) -> void {
    this.items.extend(other.items);
  }
}

enum Tree<T> { Leaf, Node(T, Tree<T>, Tree<T>) }

impl Pair<X, Y> {
  fn swap(this) -> Pair<Y, X> {
    return Pair { first: this.second, second: this.first };
  }
}

struct Pair<A, B> { first: A, second: B }
type Grid<T> = T[][];
type Both<T> = (T, T);

fn first<T>(items: T[]) -> Option<T> {
  return items[0];
}

fn identity<T>(x: T) -> T {
  return x;
}

fn repeat<T>(x: T, times: int) -> T[] {
  let out: T[] = [];
  for i in 0..times {
    out.push(x);
  }
  return out;
}

fn count<T>(tree: Tree<T>) -> int {
  return match tree {
    Tree.Leaf => 0,
    .Node(_, left, right) => 1 + count(left) + count(right),
  };
}

fn swap<A, B>(pair: (A, B)) -> (B, A) {
  let (a, b) = pair;
  return (b, a);
}

fn choose<T>(a: T, b: T, left: bool) -> T {
  if left {
    return a;
  }
  return b;
}

let names = Stack<string>.new("names");
names.push("Ana");
names.push("Eva");
let numbers: Stack<int> = Stack.new("numbers");
numbers.push(5);
console.log("{names.size()} {names.pop()!} {numbers.pop()!} {numbers.pop() catch -1}")!;
let (last, extra) = names.pair(true);
console.log("{last!} {extra}")!;
let (l2, e2) = names.pair<u8>(7);
console.log("{l2!} {e2}")!;

console.log("{first([1, 2])!} {first(["x"])!} {first<float>([1])!}")!;
let small: u8 = identity(200);
console.log("{small} {identity(2.5)} {choose(1, 2.5, true)} {choose(small, 3, false)}")!;
let tree = Tree.Node(1, Tree.Node(2, Tree.Leaf, Tree.Leaf), Tree.Leaf);
console.log(count(tree))!;
if let Tree.Node(v, _, _) = tree { console.log(v)!; }
let empty: Tree<string> = Tree.Leaf;
console.log(count(empty))!;
let p = Pair { first: 1, second: "one" };
let q = p.swap();
console.log("{q.first} {q.second} {q.swap().first + 1}")!;
let w = Pair<u8, float> { first: 1, second: 2 };
console.log("{w.first} {w.second}")!;
let (b, a) = swap((1, "z"));
console.log("{a} {b}")!;
let grid: Grid<int> = [[1, 2], repeat(3, 2)];
console.log(grid[1]![1]!)!;
let both: Both<string> = ("a", "b");
console.log(both.1)!;
let more = Stack<string>.new("more");
more.push("Zoe");
names.join_with(more);
console.log(names.size())!;
let push = names.push;
push("Leo");
console.log(names.pop()!)!;
if 1 < 2 && 3 > (2) { console.log("compare")!; }
let nested = Pair { first: names, second: [Some(p)] };
console.log("{nested.first.size()} {nested.second[0]!!.first}")!;
EOF
check_case "generic types, functions and methods" 0 '2 Eva 5 -1
Ana true
Ana 7
1 x 1.0
200 2.5 1.0 3
2
1
0
one 1 2
1 2.0
1 z
3
b
2
Leo
compare
2 1
' '' "$work/generics.cau"
cat > "$work/box.cau" <<'EOF'
struct Secret<T> { value: T }
let made = 0;
fn wrap<T>(value: T) -> Secret<T> { made += 1; return Secret { value: value }; }
export struct Box<T> { private inner: Secret<T> }
impl Box<T> {
  static fn of(value: T) -> Self { return Self { inner: wrap(value) }; }
  fn get(this) -> T { return this.inner.value; }
  fn with<U>(this, value: U) -> Box<(T, U)> { return Box.of((this.get(), value)); }
}
export enum Either<A, B> { Left(A), Right(B) }
export fn total() -> int { return made; }
export type Boxes<T> = Box<T>[];
EOF
cat > "$work/use.cau" <<'EOF'
from "std/console" import { console };
from "./box.cau" import { Box as Case, Either, total, Boxes };
struct Secret { value: string }
let box = Case.of(5);
let all: Boxes<int> = [box, Case.of(6)];
let both = box.with("x").get();
let secret = Case.of(Secret { value: "mine" }).get();
let left: Either<int, string> = Either.Left(3);
fn show(e: Either<int, string>) -> string {
  return match e { Either.Left(n) => "{n}", .Right(s) => s };
}
console.log("{all[1]!.get()} {both.0} {both.1} {secret.value} {show(left)} {show(Either.Right("r"))} {total()}")!;
EOF
check_case "generics from another file" 0 '6 5 x mine 3 r 4
' '' "$work/use.cau"
invalid 'fn f<T>(x: T) -> T { return x; } let a: string = f(3);' ":1:53: error[C210]: Wrong type for argument 1 of 'f'
1 | fn f<T>(x: T) -> T { return x; } let a: string = f(3);
  |                                                     ^"
invalid 'fn f<T>() -> Option<T> { return None; } let a = f();' ":1:49: error[C316]: Cannot infer 'T'. Write the types, as in f<int>
1 | fn f<T>() -> Option<T> { return None; } let a = f();
  |                                                 ^"
invalid 'fn f<T>(a: T, b: T) -> T { return a; } let a = f(1, "x");' ":1:51: error[C210]: Wrong type for argument 1 of 'f'
1 | fn f<T>(a: T, b: T) -> T { return a; } let a = f(1, \"x\");
  |                                                   ^"
invalid 'fn f<T>(a: T) -> T { return a; } let a = f<int, int>(1);' ":1:42: error[C315]: 'f' needs 1 type argument
1 | fn f<T>(a: T) -> T { return a; } let a = f<int, int>(1);
  |                                          ^"
invalid 'fn f<T>(a: T) -> T { return a; } let a = f<string>(1);' ":1:53: error[C210]: Wrong type for argument 1 of 'f'
1 | fn f<T>(a: T) -> T { return a; } let a = f<string>(1);
  |                                                     ^"
invalid 'fn f<T>(a: T) -> T { return a; } let a = f();' ":1:44: error[C104]: Expected an expression
1 | fn f<T>(a: T) -> T { return a; } let a = f();
  |                                            ^"
invalid 'fn f<T>(a: T) -> T { return a; } let a = f(1, 2);' ":1:45: error[C100]: Expected ')'
1 | fn f<T>(a: T) -> T { return a; } let a = f(1, 2);
  |                                             ^"
invalid 'fn f(a: int) -> int { return a; } let a = f<int>(1);' ":1:43: error[C315]: 'f' has no type parameters
1 | fn f(a: int) -> int { return a; } let a = f<int>(1);
  |                                           ^"
invalid 'fn f<T>(a: T, b: T) -> bool { return a == b; }' ":1:40: error[C320]: 'T' can be any type, so this function cannot operate with it
1 | fn f<T>(a: T, b: T) -> bool { return a == b; }
  |                                        ^~"
invalid 'fn f<T>(a: T) -> string { return "{a}"; }' ":1:36: error[C320]: 'T' can be any type, so this function cannot print it
1 | fn f<T>(a: T) -> string { return \"{a}\"; }
  |                                    ^"
invalid 'fn f<T>(a: T) -> int { return a.size; }' ":1:33: error[C320]: 'T' can be any type, so this function cannot use its members
1 | fn f<T>(a: T) -> int { return a.size; }
  |                                 ^~~~"
invalid 'fn f<T>(a: T) -> T { return a + a; }' ":1:31: error[C320]: 'T' can be any type, so this function cannot operate with it
1 | fn f<T>(a: T) -> T { return a + a; }
  |                               ^"
invalid 'fn f<T>(a: T) -> T { return 1; }' ":1:30: error[C218]: Wrong return type
1 | fn f<T>(a: T) -> T { return 1; }
  |                              ^"
invalid 'fn f<T>(a: T[]) -> bool { return a.contains(a[0]!); }' ":1:36: error[C302]: 'contains' needs elements of type numbers, bool, char or string
1 | fn f<T>(a: T[]) -> bool { return a.contains(a[0]!); }
  |                                    ^~~~~~~~"
invalid 'fn f<T>(a: T) -> T[] { return [a; 3]; }' ":1:32: error[C306]: Every position would share the same value. Add them in a loop
1 | fn f<T>(a: T) -> T[] { return [a; 3]; }
  |                                ^"
invalid 'fn f<T, T>(a: T) -> T { return a; }' ":1:9: error[C317]: Duplicate type parameter 'T'
1 | fn f<T, T>(a: T) -> T { return a; }
  |         ^"
invalid 'fn f<int>(a: int) -> int { return a; }' ":1:6: error[C317]: 'int' already names a type
1 | fn f<int>(a: int) -> int { return a; }
  |      ^~~"
invalid 'fn f<>(a: int) -> int { return a; }' ":1:6: error[C101]: Expected an identifier
1 | fn f<>(a: int) -> int { return a; }
  |      ^"
invalid 'struct S<T> { x: T } let s: S = S { x: 1 };' ":1:29: error[C315]: 'S' needs 1 type argument, as in S<int>
1 | struct S<T> { x: T } let s: S = S { x: 1 };
  |                             ^"
invalid 'struct S<T> { x: T } let s: S<int, int> = S { x: 1 };' ":1:29: error[C315]: 'S' needs 1 type argument, as in S<int>
1 | struct S<T> { x: T } let s: S<int, int> = S { x: 1 };
  |                             ^"
invalid 'struct S<T> { x: T } let s: S<int> = S { x: "a" };' ":1:50: error[C241]: Wrong initializer type
1 | struct S<T> { x: T } let s: S<int> = S { x: \"a\" };
  |                                                  ^"
invalid 'struct S<T> { x: T } let s = S<int> { x: "a" };' ":1:46: error[C253]: Wrong type for field 'x'
1 | struct S<T> { x: T } let s = S<int> { x: \"a\" };
  |                                              ^"
invalid 'struct S<T> { x: Option<T> } let s = S { x: None };' ":1:50: error[C239]: Specify the enum type or use a typed return
1 | struct S<T> { x: Option<T> } let s = S { x: None };
  |                                                  ^"
invalid 'struct S<T> { x: T } let s = S { };' ":1:34: error[C254]: Missing field 'x'
1 | struct S<T> { x: T } let s = S { };
  |                                  ^"
invalid 'struct S<T> { x: T } impl S { fn a(this) -> int { return 1; } }' ":1:27: error[C315]: Write the type parameters, as in impl S<T>
1 | struct S<T> { x: T } impl S { fn a(this) -> int { return 1; } }
  |                           ^"
invalid 'struct S { x: int } impl S<T> { fn a(this) -> int { return 1; } }' ":1:26: error[C315]: 'S' has no type parameters
1 | struct S { x: int } impl S<T> { fn a(this) -> int { return 1; } }
  |                          ^"
invalid 'struct S<T> { x: T, y: S<T> }' ":1:8: error[C287]: Type 'S' always contains another 'S'. Use Option to end it
1 | struct S<T> { x: T, y: S<T> }
  |        ^"
invalid 'struct S<T> { x: Option<S<S<T>>> } let s: Option<S<int>> = None;' ":1:25: error[C319]: 'S' needs endless versions of itself
1 | struct S<T> { x: Option<S<S<T>>> } let s: Option<S<int>> = None;
  |                         ^"
invalid 'fn f<T>(x: T, n: int) -> int { if n == 0 { return 0; } return f([x], n - 1); } let a = f(1, 3);' ":1:63: error[C319]: 'f' needs endless versions of itself
1 | fn f<T>(x: T, n: int) -> int { if n == 0 { return 0; } return f([x], n - 1); } let a = f(1, 3);
  |                                                               ^"
invalid 'struct S<T> { private x: T } let s = S { x: 1 };' ":1:38: error[C268]: Only impl S can construct this struct
1 | struct S<T> { private x: T } let s = S { x: 1 };
  |                                      ^"
invalid 'struct S<T> { x: T } struct S<T> { y: T }' ":1:29: error[C229]: Duplicate type 'S'
1 | struct S<T> { x: T } struct S<T> { y: T }
  |                             ^"
invalid 'enum E<T> { A(T), B } let e = E.B;' ":1:33: error[C316]: Cannot infer 'T'. Write the types, as in E<int>
1 | enum E<T> { A(T), B } let e = E.B;
  |                                 ^"
invalid 'enum E<T> { A(T), B } let e = E.A(1); let f: E<string> = e;' ":1:59: error[C241]: Wrong initializer type
1 | enum E<T> { A(T), B } let e = E.A(1); let f: E<string> = e;
  |                                                           ^"
invalid 'enum E<T> { A(T), B } let e = E.A(1); if let E.A(x) = 5 {}' ":1:57: error[C237]: Pattern expects 'E'
1 | enum E<T> { A(T), B } let e = E.A(1); if let E.A(x) = 5 {}
  |                                                         ^"
invalid 'type A<T> = A<T>[];' ":1:6: error[C287]: Type 'A' refers to itself
1 | type A<T> = A<T>[];
  |      ^"
invalid 'type A<T> = (T, T); let a: A = (1, 2);' ":1:28: error[C315]: 'A' needs 1 type argument, as in A<int>
1 | type A<T> = (T, T); let a: A = (1, 2);
  |                            ^"
invalid 'type A<T> = (T, T); let a: A<int> = (1, "b");' ":1:45: error[C241]: Wrong initializer type
1 | type A<T> = (T, T); let a: A<int> = (1, \"b\");
  |                                             ^"
invalid 'struct S<T> { x: T } impl S<T> { fn m<U>(this, u: U) -> U { return u; } } let s = S { x: 1 }; let m = s.m;' ":1:105: error[C316]: Call the generic method 'm' directly
1 | struct S<T> { x: T } impl S<T> { fn m<U>(this, u: U) -> U { return u; } } let s = S { x: 1 }; let m = s.m;
  |                                                                                                         ^"
invalid 'struct S<T> { x: T } impl S<T> { fn m(this) -> T { return this.x; } } let s = S { x: 1 }; let m: string = s.m();' ":1:112: error[C241]: Wrong initializer type
1 | struct S<T> { x: T } impl S<T> { fn m(this) -> T { return this.x; } } let s = S { x: 1 }; let m: string = s.m();
  |                                                                                                                ^"
invalid 'fn f<T>(x: T) -> int { let y: int = x; return y; }' ":1:38: error[C241]: Wrong initializer type
1 | fn f<T>(x: T) -> int { let y: int = x; return y; }
  |                                      ^"
invalid 'let a: int<int> = 1;' ":1:8: error[C315]: 'int' has no type parameters
1 | let a: int<int> = 1;
  |        ^~~"
invalid 'let a: Foo<int> = 1;' ":1:8: error[C213]: Expected a type
1 | let a: Foo<int> = 1;
  |        ^~~"
invalid 'fn f<T>(x: T) -> T { return T.make(); }' ":1:29: error[C320]: 'T' can be any type, so this function cannot use its members
1 | fn f<T>(x: T) -> T { return T.make(); }
  |                             ^"
invalid 'fn void_it() -> void {} fn f<T>(x: T) -> T { return x; } let a = f(void_it());' ":1:68: error[C292]: void has no value to store
1 | fn void_it() -> void {} fn f<T>(x: T) -> T { return x; } let a = f(void_it());
  |                                                                    ^~~~~~~"
invalid 'struct P { x: int } fn f<T>(x: T) -> T { return x; } let p = P { x: 1 }; let q = f(p); let r = move p;' ":1:101: error[C278]: Cannot prove exclusive ownership of 'p'
1 | struct P { x: int } fn f<T>(x: T) -> T { return x; } let p = P { x: 1 }; let q = f(p); let r = move p;
  |                                                                                                     ^"
invalid 'struct P { x: int } fn id<T>(v: T) -> T { return v; } fn f(p: P{readonly x}) -> void { let q = id(p); q.x = 5; }' ":1:105: error[C271]: Cannot assign to readonly field 'x'
1 | struct P { x: int } fn id<T>(v: T) -> T { return v; } fn f(p: P{readonly x}) -> void { let q = id(p); q.x = 5; }
  |                                                                                                         ^"
invalid 'struct P { x: int } impl P { fn set(this) -> void { let q = id(this); q.x = 5; } } fn id<T>(v: T) -> T { return v; } fn f(p: P{readonly x}) -> void { p.set(); }' ":1:153: error[C272]: Method 'set' requires write access to 'x'
1 | struct P { x: int } impl P { fn set(this) -> void { let q = id(this); q.x = 5; } } fn id<T>(v: T) -> T { return v; } fn f(p: P{readonly x}) -> void { p.set(); }
  |                                                                                                                                                         ^~~"
invalid 'struct L<T> { xs: T[] } impl L<T> { fn add(this, x: T) -> void { this.xs = [x]; } } fn f(p: L<int>{readonly xs}) -> void { p.add(3); }' ":1:126: error[C272]: Method 'add' requires write access to 'xs'
1 | struct L<T> { xs: T[] } impl L<T> { fn add(this, x: T) -> void { this.xs = [x]; } } fn f(p: L<int>{readonly xs}) -> void { p.add(3); }
  |                                                                                                                              ^~~"
invalid 'fn early<T>(v: T) -> int { return late; } let z = early(1); let late = 5;' ":1:51: error[C291]: 'early' uses 'late' before it is initialized
1 | fn early<T>(v: T) -> int { return late; } let z = early(1); let late = 5;
  |                                                   ^~~~~"

check_case "format interfaces" 0 '' '' fmt --check examples/interfaces.cau
check_case "compile interfaces" 0 '' '' examples/interfaces.cau -o "$work/interfaces.cb"
for script in examples/interfaces.cau "$work/interfaces.cb"; do
  check_case "interfaces $script" 0 'Eva wins, Ana is last
8
' '' "$script"
done
cat > "$work/interfaces.cau" <<'EOF'
from "std/console" import { console };

interface Show {
  fn show(this) -> string;
  fn twice(this) -> string {
    return "{this.show()}{this.show()}";
  }
}

interface Ordered {
  fn compare(this, other: Self) -> int;
  fn is_less(this, other: Self) -> bool {
    return this.compare(other) < 0;
  }
  fn largest(this, other: Self) -> Self {
    if this.is_less(other) {
      return other;
    }
    return this;
  }
}

interface Container<T> {
  fn at(this, i: int) -> Option<T>;
  fn size(this) -> int;
  static fn empty() -> Self;
  fn add(this, item: T) -> void;
  fn last(this) -> Option<T> {
    return this.at(this.size() - 1);
  }
  fn with<U>(this, other: U) -> (Option<T>, U) {
    return (this.last(), other);
  }
  fn copy(this) -> Self {
    let out = Self.empty();
    for i in 0..this.size() {
      out.add(this.at(i)!);
    }
    return out;
  }
}

struct Stack<T> {
  private items: T[]
}

impl Container<T> for Stack<T> {
  static fn empty() -> Self {
    return Self { items: [] };
  }
  fn at(this, i: int) -> Option<T> {
    return this.items[i];
  }
  fn size(this) -> int {
    return this.items.length;
  }
  fn add(this, item: T) -> void {
    this.items.push(item);
  }
}

impl Show for Stack<T: Show> {
  fn show(this) -> string {
    let out = "[";
    for item in this.items {
      out += item.show() + ";";
    }
    return out + "]";
  }
}

struct Player {
  name: string,
  score: int
}

impl Ordered for Player {
  fn compare(this, other: Self) -> int {
    return this.score - other.score;
  }
}

impl Show for Player {
  fn show(this) -> string {
    return this.name;
  }
  fn twice(this) -> string {
    return "2x{this.name}";
  }
}

impl Show for int {
  fn show(this) -> string {
    return "#{this}";
  }
}

impl Show for string {
  fn show(this) -> string {
    return "'{this}'";
  }
}

impl Ordered for int {
  fn compare(this, other: Self) -> int {
    return this - other;
  }
}

enum Color {
  Red,
  Mix(int, int)
}

impl Color {
  fn weight(this) -> int {
    return match this {
      .Red => 1,
      .Mix(a, b) => a + b
    };
  }
}

impl Show for Color {
  fn show(this) -> string {
    return "color {this.weight()}";
  }
}

fn biggest<T: Ordered>(items: T[]) -> Option<T> {
  let best = items[0]?;
  for item in items {
    best = best.largest(item);
  }
  return Some(best);
}

fn describe<T: Show + Ordered>(a: T, b: T) -> string {
  return "{a.show()} {a.compare(b)} {b.twice()}";
}

fn rest<C: Container<T>, T>(from: C) -> C {
  let out = C.empty();
  for i in 1..from.size() {
    out.add(from.at(i)!);
  }
  return out;
}

struct Pair<A: Show, B: Show> {
  a: A,
  b: B
}

impl Pair<A, B> {
  fn text(this) -> string {
    return this.a.show() + this.b.show();
  }
}

let ana = Player { name: "Ana", score: 3 };
let eva = Player { name: "Eva", score: 9 };
console.log("{biggest([ana, eva, ana])!.name} {biggest([4, 8, 2])!} {biggest<int>([]).or_else(-1)}")!;
console.log("{describe(ana, eva)} {describe(1, 2)} {ana.is_less(eva)} {3.is_less(2)}")!;
let s = Stack<int>.empty();
s.add(1);
s.add(2);
s.add(3);
console.log("{s.last()!} {s.show()} {s.twice()} {s.with("x").1} {rest(s).show()}")!;
let c = s.copy();
c.add(4);
console.log("{s.size()} {c.size()} {c.last()!}")!;
let n = Stack<Stack<string>>.empty();
n.add(Stack.empty());
n.at(0)!.add("a");
console.log(n.show())!;
console.log("{Color.Mix(2, 3).show()} {Color.weight(Color.Red)} {Color.Red.twice()} {"hi".show()} {int.show(4)}")!;
console.log(Pair { a: 1, b: Color.Red }.text())!;
let f = ana.show;
let g = Player.is_less;
console.log("{f()} {g(ana, eva)}")!;
EOF
check_case "interface methods, limits and basic types" 0 'Eva 8 -1
Ana -6 2xEva #1 -1 #2#2 true false
3 [#1;#2;#3;] [#1;#2;#3;][#1;#2;#3;] x [#2;#3;]
3 4 4
[['\''a'\'';];]
color 5 1 color 1color 1 '\''hi'\'' #4
#1color 1
Ana true
' '' "$work/interfaces.cau"
cat > "$work/limits.cau" <<'EOF'
interface M { fn max(this, o: Self) -> Self { return o; } }
impl M for int { }
type N = int;
fn f<T: M>(a: T) -> T { return T.max(a, a); }
let a: int = N.max;
let b: int = f(3);
let c: int = 3.max(4);
fn g(type: int, limit: int) -> bool { return type < limit; }
EOF
check_case "interface method named like a limit" 0 '' '' check "$work/limits.cau"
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
cat > "$work/interfaces/main.cau" <<'EOF'
from "std/console" import { console };
from "./show.cau" import { all, Show };
from "./user.cau" import { User };
interface Loud { fn loud(this) -> string; }
impl Loud for User { fn loud(this) -> string { return this.show() + "!"; } }
struct Hidden { name: string }
impl Show for Hidden { fn show(this) -> string { return this.name; } }
fn both<T: Show + Loud>(x: T) -> string { return x.boxed() + x.loud(); }
let user = User.new("Ana");
console.log("{all([1, 2])} {all([user])} {both(user)} {Hidden { name: "h" }.boxed()}")!;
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
check_case "interfaces from other files" 0 '<1>7<2>7 <Ana>7 <Ana>7Ana! <h>7
' '' "$work/interfaces/main.cau"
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
invalid 'interface A { fn a(this) -> int; } struct S { x: int } impl A for S { }' ":1:67: error[C322]: 'S' needs 'fn a(this) -> int'
1 | interface A { fn a(this) -> int; } struct S { x: int } impl A for S { }
  |                                                                   ^"
invalid 'interface A { fn a(this, n: int) -> int; } struct S { x: int } impl A for S { fn a(this, n: string) -> int { return 1; } }' ":1:82: error[C323]: 'A' asks for 'fn a(this, n: int) -> int'
1 | interface A { fn a(this, n: int) -> int; } struct S { x: int } impl A for S { fn a(this, n: string) -> int { return 1; } }
  |                                                                                  ^"
invalid 'interface A { fn a(this, o: Self) -> int; } struct S { x: int } impl A for S { fn a(this) -> int { return 1; } }' ":1:83: error[C323]: 'A' asks for 'fn a(this, o: S) -> int'
1 | interface A { fn a(this, o: Self) -> int; } struct S { x: int } impl A for S { fn a(this) -> int { return 1; } }
  |                                                                                   ^"
invalid 'interface A<T> { fn a(this) -> Option<T>; } struct S { x: int } impl A<string> for S { fn a(this) -> Option<int> { return None; } }' ":1:91: error[C323]: 'A' asks for 'fn a(this) -> Option<string>'
1 | interface A<T> { fn a(this) -> Option<T>; } struct S { x: int } impl A<string> for S { fn a(this) -> Option<int> { return None; } }
  |                                                                                           ^"
invalid 'interface A { fn a(this) -> int; } struct S { x: int } impl A for S { fn a(this) -> int { return 1; } fn b(this) -> int { return 1; } }' ":1:106: error[C322]: 'A' has no method 'b'. Put it in 'impl S'
1 | interface A { fn a(this) -> int; } struct S { x: int } impl A for S { fn a(this) -> int { return 1; } fn b(this) -> int { return 1; } }
  |                                                                                                          ^"
invalid 'interface A { fn a(this) -> int; } struct S { x: int } impl A for S { static fn a() -> int { return 1; } }' ":1:81: error[C323]: 'A' asks for 'fn a(this) -> int'
1 | interface A { fn a(this) -> int; } struct S { x: int } impl A for S { static fn a() -> int { return 1; } }
  |                                                                                 ^"
invalid 'interface A { fn a(this) -> int; } struct S { x: int } impl A for S { private fn a(this) -> int { return 1; } }' ":1:71: error[C322]: The methods of an interface are public
1 | interface A { fn a(this) -> int; } struct S { x: int } impl A for S { private fn a(this) -> int { return 1; } }
  |                                                                       ^~~~~~~"
invalid 'interface A { fn a(this) -> int; } struct S { x: int } fn f<T: A>(t: T) -> int { return t.a(); } let n = f(S { x: 1 });' ":1:106: error[C321]: 'S' does not implement 'A'
1 | interface A { fn a(this) -> int; } struct S { x: int } fn f<T: A>(t: T) -> int { return t.a(); } let n = f(S { x: 1 });
  |                                                                                                          ^"
invalid 'interface A { fn a(this) -> int; } struct S { x: int } impl S { fn a(this) -> int { return 1; } } fn f<T: A>(t: T) -> int { return t.a(); } let n = f(S { x: 1 });' ":1:149: error[C321]: 'S' does not implement 'A'
1 | interface A { fn a(this) -> int; } struct S { x: int } impl S { fn a(this) -> int { return 1; } } fn f<T: A>(t: T) -> int { return t.a(); } let n = f(S { x: 1 });
  |                                                                                                                                                     ^"
invalid 'interface A<T> { fn a(this) -> T; } impl A<int> for int { fn a(this) -> int { return this; } } fn f<T: A<string>>(t: T) -> string { return t.a(); } let n = f(1);' ":1:157: error[C321]: 'int' does not implement 'A<string>'
1 | interface A<T> { fn a(this) -> T; } impl A<int> for int { fn a(this) -> int { return this; } } fn f<T: A<string>>(t: T) -> string { return t.a(); } let n = f(1);
  |                                                                                                                                                             ^"
invalid 'interface A { fn a(this) -> int; } let x: A = 1;' ":1:43: error[C325]: 'A' is an interface. Use it to limit a type parameter, as in <T: A>
1 | interface A { fn a(this) -> int; } let x: A = 1;
  |                                           ^"
invalid 'interface A { fn a(this) -> int; } fn f<T: A>(t: T) -> int { return t.b(); }' ":1:71: error[C256]: No interface of 'T' has the method 'b'
1 | interface A { fn a(this) -> int; } fn f<T: A>(t: T) -> int { return t.b(); }
  |                                                                       ^"
invalid 'interface A { fn a(this) -> int; } fn f<T: A>(t: T) -> string { return "{t}"; }' ":1:74: error[C320]: The interfaces of 'T' do not let this function print it
1 | interface A { fn a(this) -> int; } fn f<T: A>(t: T) -> string { return \"{t}\"; }
  |                                                                          ^"
invalid 'interface A { fn a(this) -> int { return this.b(); } }' ":1:47: error[C256]: No interface of 'Self' has the method 'b'
1 | interface A { fn a(this) -> int { return this.b(); } }
  |                                               ^"
invalid 'interface A { fn a(this) -> int { return "x"; } }' ":1:45: error[C218]: Wrong return type
1 | interface A { fn a(this) -> int { return \"x\"; } }
  |                                             ^"
invalid 'interface A { fn a(this) -> Self { return Self { x: 1 }; } }' ":1:43: error[C320]: The interfaces of 'Self' do not let this function construct it
1 | interface A { fn a(this) -> Self { return Self { x: 1 }; } }
  |                                           ^~~~"
invalid 'interface A { fn a(this) -> int; } interface B { fn a(this) -> int; } impl A for int { fn a(this) -> int { return 1; } } impl B for int { fn a(this) -> int { return 1; } }' ":1:142: error[C220]: Duplicate function 'a'
1 | interface A { fn a(this) -> int; } interface B { fn a(this) -> int; } impl A for int { fn a(this) -> int { return 1; } } impl B for int { fn a(this) -> int { return 1; } }
  |                                                                                                                                              ^"
invalid 'interface A { fn a(this) -> int { return 1; } } interface B { fn a(this) -> int { return 2; } } impl A for int { } impl B for int { }' ":1:127: error[C324]: 'int' already gets 'a' from the interface 'A'
1 | interface A { fn a(this) -> int { return 1; } } interface B { fn a(this) -> int { return 2; } } impl A for int { } impl B for int { }
  |                                                                                                                               ^~~"
invalid 'interface A { fn a(this) -> int { return 1; } } struct S { x: int } impl A for S { } impl S { fn a(this) -> int { return 2; } }' ":1:98: error[C324]: 'S' also gets 'a' from the interface 'A'
1 | interface A { fn a(this) -> int { return 1; } } struct S { x: int } impl A for S { } impl S { fn a(this) -> int { return 2; } }
  |                                                                                                  ^"
invalid 'interface A { fn a(this) -> int { return 1; } } struct S { a: int } impl A for S { }' ":1:80: error[C257]: Method 'a' conflicts with a field
1 | interface A { fn a(this) -> int { return 1; } } struct S { a: int } impl A for S { }
  |                                                                                ^"
invalid 'interface A { fn Red(this) -> int { return 1; } } enum S { Red } impl A for S { }' ":1:77: error[C257]: Method 'Red' conflicts with a variant
1 | interface A { fn Red(this) -> int { return 1; } } enum S { Red } impl A for S { }
  |                                                                             ^"
invalid 'interface A { fn a(this) -> int { return 1; } } impl A for int { } impl A for int { }' ":1:79: error[C324]: 'int' already implements 'A'
1 | interface A { fn a(this) -> int { return 1; } } impl A for int { } impl A for int { }
  |                                                                               ^~~"
invalid 'interface A { fn trim(this) -> int { return 1; } } impl A for string { }' ":1:63: error[C324]: 'string' already has a method 'trim'
1 | interface A { fn trim(this) -> int { return 1; } } impl A for string { }
  |                                                               ^~~~~~"
invalid 'interface A { fn a(this) -> int { return 1; } } impl A for int[] { }' ":1:63: error[C258]: Lists cannot implement interfaces yet
1 | interface A { fn a(this) -> int { return 1; } } impl A for int[] { }
  |                                                               ^"
invalid 'interface A { fn a(this) -> int { return 1; } } impl A for Missing { }' ":1:60: error[C258]: Expected a struct, an enum or a basic type after 'for'
1 | interface A { fn a(this) -> int { return 1; } } impl A for Missing { }
  |                                                            ^~~~~~~"
invalid 'interface A { fn a(this) -> int { return 1; } } impl A<int> for int { }' ":1:54: error[C315]: 'A' has no type parameters
1 | interface A { fn a(this) -> int { return 1; } } impl A<int> for int { }
  |                                                      ^"
invalid 'interface A<T> { fn a(this) -> int { return 1; } } impl A for int { }' ":1:57: error[C315]: 'A' needs 1 type argument, as in A<int>
1 | interface A<T> { fn a(this) -> int { return 1; } } impl A for int { }
  |                                                         ^"
invalid 'interface A { fn a(this) -> int { return 1; } } struct S<T> { x: T } impl A for S { }' ":1:81: error[C315]: Write the type parameters, as in impl S<T>
1 | interface A { fn a(this) -> int { return 1; } } struct S<T> { x: T } impl A for S { }
  |                                                                                 ^"
invalid 'struct S { x: int } impl Missing for S { }' ":1:26: error[C325]: 'Missing' is not an interface
1 | struct S { x: int } impl Missing for S { }
  |                          ^~~~~~~"
invalid 'struct S { x: int } struct R { x: int } impl R for S { }' ":1:46: error[C325]: 'R' is not an interface
1 | struct S { x: int } struct R { x: int } impl R for S { }
  |                                              ^"
invalid 'fn f<T: Missing>(t: T) -> int { return 1; }' ":1:9: error[C325]: 'Missing' is not an interface
1 | fn f<T: Missing>(t: T) -> int { return 1; }
  |         ^~~~~~~"
invalid 'fn f<T: int>(t: T) -> int { return 1; }' ":1:9: error[C325]: 'int' is not an interface
1 | fn f<T: int>(t: T) -> int { return 1; }
  |         ^~~"
invalid 'impl int { fn a(this) -> int { return 1; } }' ":1:6: error[C258]: Use an interface to add methods to 'int'
1 | impl int { fn a(this) -> int { return 1; } }
  |      ^~~"
invalid 'interface A { fn a(this) -> int; } struct S<T: A> { x: T } let s = S { x: 1 };' ":1:68: error[C321]: 'int' does not implement 'A'
1 | interface A { fn a(this) -> int; } struct S<T: A> { x: T } let s = S { x: 1 };
  |                                                                    ^"
invalid 'interface A { fn a(this) -> int; } struct S<T: A> { x: T } let s: Option<S<int>> = None;' ":1:74: error[C321]: 'int' does not implement 'A'
1 | interface A { fn a(this) -> int; } struct S<T: A> { x: T } let s: Option<S<int>> = None;
  |                                                                          ^"
invalid 'interface A { fn a(this) -> int; } struct S<T: A> { x: T } fn f<U>(s: S<U>) -> int { return 1; }' ":1:71: error[C321]: 'U' does not implement 'A'
1 | interface A { fn a(this) -> int; } struct S<T: A> { x: T } fn f<U>(s: S<U>) -> int { return 1; }
  |                                                                       ^"
invalid 'interface A { fn a(this) -> int; } struct S<T> { x: T } impl A for S<T: A> { fn a(this) -> int { return this.x.a(); } } let n = S { x: 1 }.a();' ":1:140: error[C321]: 'int' does not implement 'A'
1 | interface A { fn a(this) -> int; } struct S<T> { x: T } impl A for S<T: A> { fn a(this) -> int { return this.x.a(); } } let n = S { x: 1 }.a();
  |                                                                                                                                            ^"
invalid 'interface A { fn a(this) -> int; } fn f<T: A>(t: T) -> int { return 1; } fn g<U>(u: U) -> int { return f(u); }' ":1:104: error[C321]: 'U' does not implement 'A'
1 | interface A { fn a(this) -> int; } fn f<T: A>(t: T) -> int { return 1; } fn g<U>(u: U) -> int { return f(u); }
  |                                                                                                        ^"
invalid 'interface A { fn a(this) -> int; fn a(this) -> int; }' ":1:37: error[C220]: Duplicate function 'a'
1 | interface A { fn a(this) -> int; fn a(this) -> int; }
  |                                     ^"
invalid 'interface A { fn a() -> int; }' ":1:20: error[C264]: Expected 'this' first in 'a' or declare 'static fn'
1 | interface A { fn a() -> int; }
  |                    ^"
invalid 'interface A { fn a(this) -> int; } interface A { fn b(this) -> int; }' ":1:46: error[C229]: Duplicate type 'A'
1 | interface A { fn a(this) -> int; } interface A { fn b(this) -> int; }
  |                                              ^"
invalid 'interface A { fn a(this) -> int; } struct A { x: int }' ":1:43: error[C229]: Duplicate type 'A'
1 | interface A { fn a(this) -> int; } struct A { x: int }
  |                                           ^"
invalid 'interface A { let x = 1; }' ":1:15: error[C102]: Expected 'fn'
1 | interface A { let x = 1; }
  |               ^~~"
invalid 'interface A { fn a(this) -> int { return 1; } } impl A for int { } let f = 5.a;' ":1:79: error[C316]: Call the method 'a'. Only methods of structs can be stored
1 | interface A { fn a(this) -> int { return 1; } } impl A for int { } let f = 5.a;
  |                                                                               ^"
invalid 'interface A { fn a<U>(this, u: U) -> U; } impl A for int { fn a<U: A>(this, u: U) -> U { return u; } }' ":1:63: error[C323]: 'A' asks for 'fn a(this, u: U) -> U'
1 | interface A { fn a<U>(this, u: U) -> U; } impl A for int { fn a<U: A>(this, u: U) -> U { return u; } }
  |                                                               ^"
invalid 'interface A { fn a(this) -> int { return 1; } } impl A for int { } let n = 1.b();' ":1:78: error[C256]: Unknown method 'b' of 'int'
1 | interface A { fn a(this) -> int { return 1; } } impl A for int { } let n = 1.b();
  |                                                                              ^"
invalid 'enum E { X, Y } impl E { fn X(this) -> int { return 1; } }' ":1:29: error[C257]: Method 'X' conflicts with a variant
1 | enum E { X, Y } impl E { fn X(this) -> int { return 1; } }
  |                             ^"
invalid 'enum E { X, Y } let n = E.X.go();' ":1:29: error[C256]: Unknown method 'go' of 'E'
1 | enum E { X, Y } let n = E.X.go();
  |                             ^~"
invalid 'interface A { static fn make() -> Self; } fn f<T: A>() -> T { return T.make(); } let x = f();' ":1:90: error[C316]: Cannot infer 'T'. Write the types, as in f<int>
1 | interface A { static fn make() -> Self; } fn f<T: A>() -> T { return T.make(); } let x = f();
  |                                                                                          ^"
invalid 'struct S { x: int } interface P { fn set(this) -> void; } impl P for S { fn set(this) -> void { this.x = 1; } } fn f(s: S{readonly x}) -> void { s.set(); }' ":1:148: error[C272]: Method 'set' requires write access to 'x'
1 | struct S { x: int } interface P { fn set(this) -> void; } impl P for S { fn set(this) -> void { this.x = 1; } } fn f(s: S{readonly x}) -> void { s.set(); }
  |                                                                                                                                                    ^~~"
invalid 'struct S { x: int } interface P { fn set(this) -> void; fn both(this) -> void { this.set(); } } impl P for S { fn set(this) -> void { this.x = 1; } } fn f(s: S{readonly x}) -> void { s.both(); }' ":1:186: error[C272]: Method 'both' requires write access to 'x'
1 | struct S { x: int } interface P { fn set(this) -> void; fn both(this) -> void { this.set(); } } impl P for S { fn set(this) -> void { this.x = 1; } } fn f(s: S{readonly x}) -> void { s.both(); }
  |                                                                                                                                                                                          ^~~~"
invalid 'interface A { fn a(this) -> int; } impl A for float { fn a(this) -> int { return late; } } fn f<T: A>(t: T) -> int { return t.a(); } let z = f(1.5); let late = 5;' ":1:142: error[C291]: 'f' uses 'late' before it is initialized
1 | interface A { fn a(this) -> int; } impl A for float { fn a(this) -> int { return late; } } fn f<T: A>(t: T) -> int { return t.a(); } let z = f(1.5); let late = 5;
  |                                                                                                                                              ^"
invalid 'interface A { fn a(this) -> int; } let a = A.a(1);' ":1:44: error[C325]: 'A' is an interface. Call its methods on a type or a value
1 | interface A { fn a(this) -> int; } let a = A.a(1);
  |                                            ^"
invalid 'interface A<T> { fn a(this) -> T; } fn f<C: A<T>, T>(c: C) -> T { return c.a(); } let n = f(1);' ":1:91: error[C321]: 'int' does not implement 'A'
1 | interface A<T> { fn a(this) -> T; } fn f<C: A<T>, T>(c: C) -> T { return c.a(); } let n = f(1);
  |                                                                                           ^"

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
check_case "format tests" 0 '' '' fmt --check "$work/format.cau"

invalid 'test.foo "x" { }' ":1:6: error[C327]: Unknown modifier 'foo'. Use skip, skip_if, only, todo or failing
1 | test.foo \"x\" { }
  |      ^~~"
invalid 'describe.skip "x" { }' ":1:10: error[C327]: A describe has no modifiers. Add them to its tests
1 | describe.skip \"x\" { }
  |          ^~~~"
invalid 'test "" { }' ":1:6: error[C327]: Expected the name of the test
1 | test \"\" { }
  |      ^~"
invalid 'test "a {1}" { }' ":1:6: error[C327]: Only the name of a test with 'for' can have values
1 | test \"a {1}\" { }
  |      ^~~~~~~"
invalid 'fn f() -> void { test "x" { } }' ":1:18: error[C327]: A test goes at the top level or inside a describe
1 | fn f() -> void { test \"x\" { } }
  |                  ^~~~"
invalid 'test "x" for i in 0..2 { break; }' ":1:26: error[C225]: 'break' outside a loop
1 | test \"x\" for i in 0..2 { break; }
  |                          ^~~~~"
invalid 'test "x" for i { }' ":1:14: error[C327]: Write the cases as for name in list
1 | test \"x\" for i { }
  |              ^"
invalid 'test.skip_if(3) "x" { }' ":1:15: error[C216]: Expected a bool condition
1 | test.skip_if(3) \"x\" { }
  |               ^"
invalid 'test "x" for (a, b) in 0..3 { }' ":1:25: error[C108]: A range gives one value, not a tuple
1 | test \"x\" for (a, b) in 0..3 { }
  |                         ^~"
invalid 'for (a, b) in [1] { }' ":1:19: error[C297]: Expected a tuple with 2 values
1 | for (a, b) in [1] { }
  |                   ^"
invalid 'for (a, b) in [(1, 2)] { a = 3; }' ":1:26: error[C289]: Cannot reassign 'a' because it is a loop variable
1 | for (a, b) in [(1, 2)] { a = 3; }
  |                          ^"
invalid 'for (a, a) in [(1, 2)] { }' ":1:9: error[C206]: Duplicate variable 'a'
1 | for (a, a) in [(1, 2)] { }
  |         ^"
invalid 'assert(1);' ":1:9: error[C216]: Expected a bool condition
1 | assert(1);
  |         ^"
invalid 'assert();' ":1:8: error[C104]: Expected an expression
1 | assert();
  |        ^"
invalid 'assert(true, 3);' ":1:15: error[C241]: Expected a string message
1 | assert(true, 3);
  |               ^"
invalid 'test "x" stops 3 { }' ":1:16: error[C327]: Expected the error message as plain text
1 | test \"x\" stops 3 { }
  |                ^"
invalid 'struct P { x: int } test "a" { let p = P { x: 1 }; let q = move p; let r = p; }' ":1:76: error[C275]: Use of moved variable 'p'
1 | struct P { x: int } test \"a\" { let p = P { x: 1 }; let q = move p; let r = p; }
  |                                                                            ^"
