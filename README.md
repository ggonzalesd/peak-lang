<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/svg/logo-dark.svg">
    <img src="design/svg/logo.svg" alt="Peak" height="120">
  </picture>
</h1>

Peak compiles scripts to PEK1 bytecode and runs them on a virtual machine.
Build it with Cargo, the version of Rust in `Cargo.toml` or later, Make and a POSIX
shell. It needs no other package.

| Command | Action |
| --- | --- |
| `make` | Build the CLI at `build/peak`. |
| `make check` | Verify the examples and their format without running them. |
| `make test` | Run every check of the project. |
| `./build/peak help [topic]` | Show the commands, or more about one of them. |
| `./build/peak check file.peak` | Compile in memory and verify the bytecode without running the script. |
| `./build/peak check file.peakc` | Load and verify a PEK1 file. |
| `./build/peak test [path...]` | Run the [tests](#tests) of files and folders. |

Diagnostics go to stderr. Exit codes are 0 for success, 1 for program or
I/O errors and 2 for invalid arguments. See [architecture](docs/architecture.md).

## Run a script

Run `./build/peak examples/basics/greeting.peak` and enter a name. See
[basics.peak](examples/basics/variables.peak) for a tour of variables, operators and text.

What follows the file goes to the program, in `process.args` of
[std/process](#stdprocess). `return 2;` in the main file ends it with that exit status, and
a `using` closes before that.

Use snake_case for functions, variables and methods. Reading still blocks the
thread. The input buffer holds 4096 bytes across all reads including internal
terminators. Compile .peakc files from earlier versions again.

## Examples

- `examples/basics`: variables, loops, numbers and text.
- `examples/types`: structs, enums, generics, interfaces, functions as values and ownership.
- `examples/modules`: several files, and the standard modules such as `std/fs` and `std/json`.
- `examples/projects`: small programs with several files and their own tests.
  `shop` is a workspace with three packages.
  - `calculator` parses and evaluates arithmetic from standard input.
  - `bank` moves money between accounts with typed errors.
  - `tasks` keeps a to-do list driven by commands.
  - `life` runs Conway's Game of Life.
  - `tictactoe` is a game for two players.

```sh
echo "2 * (3 + 4)" | ./build/peak examples/projects/calculator/main.peak
```

## Variables, operators and text

```peak
// Comments run to the end of the line, and /* these */ until their end.
const rate = 3;
let total = 0;
total += 4 * rate;
let total = "{total} points";
```

- `let` declares a variable that can be reassigned with `=`, `+=`, `-=`, `*=`,
  `/=` or `%=`. Its type never changes. `const` declares one that cannot be
  reassigned. Struct fields follow their own `readonly` rules in both cases.
- A new `let` can reuse a name, even with another type. The initializer still
  reads the previous variable. Inside a block the outer one returns at the end.
- Parameters, loop indices and pattern bindings cannot be reassigned.
- On integers, `/` truncates toward zero and `%` keeps the sign of the left
  operand. Overflow and division by zero stop the program.
- `&&` and `||` skip the right side when the left one decides the result.
  A leading `!` negates a bool. A trailing `!` unwraps an Option or Result.
- `"Hello {name}"` inserts a number, bool, char or string expression. `+` joins two
  strings. Escapes are `\n`, `\r`, `\t`, `\"`, `\\`, `\{`, `\}` and
  `\u{1F600}`.
- Any call can be a statement. A Result must be handled with `!`, `?` or
  `catch`. Other values are discarded.

### Long texts

A text between backticks can have several lines, and needs no escape for quotes
or braces:

```peak
let config = `
  {
    "host": "localhost",
    "port": ${port}
  }
  `;
```

- `${expression}` inserts a value. `{` and `$` alone are normal characters.
- If the text starts on the next line, the closing backtick goes on its own line.
  The spaces before it are the margin that every line loses. The first and the
  last line breaks are not part of the text.
- Escapes are `\n`, `\r`, `\t`, `` \` ``, `\$`, `\\` and `\u{1F600}`.

`peak fmt` does not change the lines of the text.

## Numbers

| Types | Use |
| --- | --- |
| `i8` `i16` `i32` `i64` | Signed integers. `int` is another name for `i64`. |
| `u8` `u16` `u32` `u64` | Unsigned integers. |
| `f32` `f64` | Floating point. `float` is another name for `f64`. |

Integer literals accept `0xFF`, `0b1010`, `0o17` and `1_000_000`. `1.5` and
`1e9` are floats. A literal takes the type its context needs, so
`let b: u8 = 200;` and `b + 1` need no conversion. A value that does not fit is
a compile error.

Both sides of an operator must have the same type. Convert with the name of
the type:

```peak
let b: u8 = 200;
let n = int(b) + 1000;       // Every u8 fits in an int.
let c = u8(n) catch 0;       // u8 ! CastError
let d = u8.wrap(n);          // Keeps the lowest 8 bits.
let e = int.parse("12")!;    // int ! ParseError
```

- A conversion returns the value when the target holds the whole range of the
  source. Otherwise it returns a Result. A conversion to a float always
  succeeds and rounds to the nearest value. A float converted to an integer
  drops its fraction.
- Integers support `&`, `|`, `^`, `~`, `<<` and `>>`, also as assignments such
  as `<<=`. A shift discards the bits that leave the type. A shift count
  outside the width of the type stops the program.
- Integer types have `min` and `max`, as in `u8.max`.
- Floats follow IEEE 754. Dividing by zero gives an infinity or NaN.

See [numbers.peak](examples/basics/numbers.peak).

## Text and chars

A `char` such as `'ñ'` holds one Unicode character. Strings have no `text[0]`
because a character can take several bytes. Lengths and positions count
characters.

| Method | Result |
| --- | --- |
| `length`, `byte_length` | `int`, without parentheses |
| `is_empty()`, `contains(t)`, `starts_with(t)`, `ends_with(t)` | `bool` |
| `index_of(t)` | `Option<int>` |
| `slice(start, end)` | `Option<string>`, without the character at `end` |
| `trim()`, `to_upper()`, `to_lower()`, `replace(old, new)`, `repeat(n)` | `string` |

`for c in text.chars()` visits each char and `for b in text.bytes()` each byte
as a `u8`. `int(c)` gives the code point and `char(n)` returns a Result.
`<` and `>` order chars and strings by code point. Changing case covers the
Latin, Greek and Cyrillic alphabets and never changes the length, so `ß` stays
the same. See [text.peak](examples/basics/text.peak).

`string.from_bytes(bytes)` reads UTF-8 from a `u8[]`. It returns a Result with a
`ParseError`, because not all bytes are a text.

`split(separator)` returns a `string[]`. Outside a `for`, `chars()` and
`bytes()` return a `char[]` and a `u8[]`.

## Arrays and lists

```peak
let board: int[3] = [10, 20, 30];  // Array: always 3 values.
let names = ["Ana", "Luis"];       // List: string[], it can grow.
let empty: int[] = [];
let zeros = [0; 100];              // 100 values.

names.push("Eva");
board[0] = 5;
board[1] += 1;
for name in names { console.log(name)!; }

let first = board[0];              // int: the array always has it.
let other = names[7] catch "?";    // Option<string>: it can be missing.
```

Reading a position gives an `Option`, except for a literal position of an
array, which the compiler checks. Writing to a position that does not exist
stops the program, or fails to compile when the compiler can prove it. Use
`set` to handle that case.

| Method | Result |
| --- | --- |
| `length`, `capacity`* | `int`, without parentheses |
| `is_empty()`, `contains(x)` | `bool` |
| `index_of(x)` | `Option<int>` |
| `first()`, `last()`, `pop()`*, `remove(i)`* | `Option` of the element |
| `slice(start, end)` | `Option` of a new list, without the position `end` |
| `set(i, x)` | `void ! IndexError` |
| `push(x)`*, `insert(i, x)`*, `extend(list)`*, `reserve(extra)`*, `clear()`* | `void` |
| `sort()`, `reverse()` | `void`, they change the list itself |
| `clone()` | A copy of the same type |
| `join(separator)` | `string`, from `string` or `char` elements |

Methods with * change the size, so arrays do not have them. `sort` needs
numbers, chars or strings. `contains` and `index_of` also accept bools.

Assigning or passing a list shares it, like a struct. `clone()` makes a copy,
but structs and lists inside it are still shared. A `for` visits the elements
that existed when it started. See [lists.peak](examples/types/lists.peak).

`int[3][2]` is an array of 2 arrays of 3 values.

## Tuples and aliases

```peak
type UserId = int;
fn divmod(a: int, b: int) -> (int, int) {
  return (a / b, a % b);
}
let (quotient, rest) = divmod(7, 2);
let pair = divmod(9, 4);
let first = pair.0;
```

A tuple groups values of different types. Its values cannot change. In
`let (a, _) = pair;` the `_` skips a value. A loop can also unpack each tuple of a
list: `for (name, score) in results { }`. An alias is another name for the
same type, so a `UserId` is an `int`. It does not create a distinct type.

## Option and Result

The compiler provides two standard enum families. Their variants use the
same constructors, function signatures and pattern matching as user enums.

```peak
from "std/console" import { console };

let count: Option<int> = Some(3);
let missing: Option<int> = None;
let result: Result<int, string> = Err("Missing count");
let total = result catch err {
  console.log(err)!;
  count catch 0
};
```

See [results.peak](examples/types/results.peak) for a runnable script.
`catch err, trace` is still pending.

- `!` extracts `Some` or `Ok` and stops execution on `None` or `Err`. The
  message has the text of the error if its type implements `Display`, and its
  values if not, as in `Expected Ok but found DbError.Missing(3)`.
- `?` extracts success or returns the failure from the enclosing function.
  Both sides must be Option or both Result. The success types may differ. If
  the error types differ, the one of the function needs
  [From](#errors-of-another-type).
- `catch expression` evaluates a fallback only on failure.
  `.or_else(expression)` has the same behavior and discards the error of a
  Result. A Result can bind its error
  with `catch err { ... }`, or ignore it with `catch { ... }`. The block can declare locals, write output and
  end with a success value or an explicit return from the function.

- `is_some()` and `is_none()` ask an Option whether it has a value, and
  `is_ok()` and `is_err()` ask the same of a Result. They do not extract it.
  Use `if let` to test and extract at once.

`stdin.read_line().await` produces `Result<Option<string>, IoError>`.
A blank line yields `Ok(Some(""))`, EOF yields `Ok(None)`, and a failed read
yields `Err(IoError.Read(message))`. Use `.await!` to keep the option or
`.await!!` to require a line. Nested values support up to eight variant tags.

### Fallible functions

A signature ending in `-> T ! E` exposes `Result<T, E>` to callers. Inside
that function, `return value;` wraps a `T` in `Ok` and `fail error;` wraps an
`E` in `Err`. Both exit the function immediately, including from nested loops.

```peak
fn positive(n: int) -> int ! string {
  if n > 0 {
    return n;
  }
  fail "Expected a positive number";
}
```

With an explicit `-> Result<T, E>` signature, return the complete result
using `return Ok(value);` or `return Err(error);`. Either form can call the
other and propagate compatible errors with `?`.

### Errors of another type

An `impl From<E>` tells `?` how to change an error `E` into the one of the
function. A type can have several.

```peak
enum AppError {
  Read(IoError),
  Text(string)
}

impl From<IoError> for AppError {
  static fn from(error: IoError) -> Self { return Self.Read(error); }
}

async fn first_line() -> Option<string> ! AppError {
  return stdin.read_line().await?;  // An IoError becomes AppError.Read.
}
```

Only `?` does this. `fail` needs the right type, as in
`fail AppError.from(error);`. For an error without a type of your own, use
`map_err`. See [errors.peak](examples/types/errors.peak).

## Functions and branches

See [branches.peak](examples/basics/branches.peak). Functions and types can appear in
any order and call each other. Parameters and returns use explicit types
including enums, `Option<T>` and `Result<T, E>`. Every path must return a
value unless the result is `void`. Up to 2000 calls can be active at once.

```peak
fn absolute(n: int) -> int {
  if n < 0 {
    return -n;
  }
  return n;
}
```

Functions can read and reassign top-level variables. When a name is declared
several times, a function uses the last declaration before it. Calling a
function before the variables it needs are initialized is a compile error.

```peak
let visits = 0;
fn visit() -> void {
  visits += 1;
}
visit();
```

Conditions require a boolean. Use `==` and `!=` for strings, integers and
booleans. Integers also support `<`, `<=`, `>` and `>=`. Chain branches with
`else if` and `else`. In `if let Some(name) = line { ... }`, only the matching
block can use `name`. A successful read yields `Some` even for an empty line.

### Names and default values

```peak
fn connect(host: string, port: int = 80, secure: bool = false) -> void { }

connect("a.com");
connect("a.com", 8080);
connect("a.com", secure: true);        // Skips port.
connect(port: 8080, host: "a.com");    // Any order.
```

An argument can always have a name. The ones without a name go first. After a
parameter with a default value, the others need one too.

Each call without the argument computes its default value again, so a list in
`items: int[] = []` is always new. It can use what its file declares, but not
the other parameters. Given arguments run in the order of the call, and then
the default values.

A function stored in a variable keeps only its types, so its calls need every
argument without a name. An interface cannot have default values, but each
`impl` can. A call can use the names of the interface or the ones of the `impl`.

## Functions as values

A function can be stored, passed to another one and returned. Its type lists
what it takes and what it returns, as in `fn(int) -> int` or
`fn(string) -> int ! ParseError`. Use the name of a declared function, a method
such as `rect.area`, or an anonymous function.

```peak
fn apply(n: int, change: fn(int) -> int) -> int {
  return change(n);
}

apply(5, n => n + 1);
apply(5, (n: int) -> int => {
  let twice = n * 2;
  return twice + 1;
});
```

The context gives the types of the parameters and of the result. Without a
context, write the types of the parameters. Inside the function, `return`,
`fail` and `?` leave only that function. A block can also end with a value, as
in `catch`. If the type returns `void`, the value of a call is ignored.

An anonymous function can read and assign the variables around it. Both sides
see each change. Variables that do not change after creating the function are
copied. A function cannot `move` a variable of the code around it.

```peak
let count = 0;
let add = () => {
  count += 1;
};
add();
```

Write `(fn(int) -> int)[]` for a list of functions. A generic function has no
single type, so call it inside another one, as in `x => first(x)`. Functions
cannot be compared or printed.

These methods take a function and need no import.

| Method | Result |
| --- | --- |
| `list.map(x => ...)` | A list with the result for each element |
| `list.filter(x => ...)` | A list with the elements that give `true` |
| `list.find(x => ...)` | The first element that gives `true`, as an Option |
| `list.any(x => ...)`, `list.all(x => ...)` | Whether some or every element gives `true` |
| `list.reduce(start, (total, x) => ...)` | One value from all the elements |
| `list.sort_by(x => ...)` | Sorts the list by the number, string or `Ordered` value of each element |
| `list.sort_with((a, b) => ...)` | Sorts the list with your own comparison. Less than zero means that `a` goes first. |
| `list.enumerate()` | A `(int, T)[]` with the position of each element: `for (i, user) in users.enumerate()`. |
| `option.map(x => ...)`, `result.map(x => ...)` | Changes the value, if there is one |
| `result.map_err(e => ...)` | Changes the error, if there is one |

See [functions.peak](examples/types/functions.peak).

## Tasks

An `async fn` starts a task when it is called. It runs until its first `.await`, and then
the code that called it goes on.

```peak
from "std/time" import { sleep };

async fn download(name: string, ms: int) -> string {
  sleep(ms).await;
  return "{name} ready";
}

let a = download("a", 1000);
let b = download("b", 1000);
console.log(a.await)!;
console.log(b.await)!;      // One second in total.
```

- A call gives a `Task<T>`, or a `Task<T ! E>` if the function can fail. Then the error goes
  after the await: `load(id).await?`, `.await!` or `.await catch 0`.
- Use `.await` in an async function or in the main code. Everything runs in one thread, so
  nothing else changes your data between two of them. After one, read it again.
- `(load(1), name(2)).await?` waits for tasks of different types, and gives a tuple or the
  first error in its order. If none of them has a value, neither does the tuple.
- `async value => ...` and `async (a: int) => { ... }` are anonymous functions.
  `async { ... }` is a task that starts now.
- `save(user);` does not compile, because nobody has the task. `save(user).detach();` leaves
  it alone, if it cannot fail. `const _ = save(user);` ignores it on purpose.
- `let saved = save(user);` gives a warning if it can fail and nothing uses `saved`.
- The program ends after all its tasks. If one failed and nobody awaited it, the program shows
  the error and its exit code is 1.
- A program stops if it waits for a task that can never end. A stop in a task, such as a
  division by zero, stops all of them.

`task.cancel().await` asks a task to leave. It works if the error of its function is
`TaskCancelled` or has `From<TaskCancelled>`, so its signature tells it:

```peak
async fn load(id: int) -> User ! TaskCancelled { ... }

let task = load(1);
task.cancel().await;   // None, or Some(result) if it had already ended.
```

The task leaves at its `.await`, together with what it awaits in that same line. A `catch`
inside it does not see it. The tasks that it has in variables go on, and whoever awaits it gets
the error.

In a test the clock does not wait: it goes to the next time that a task needs, so
`sleep(60_000).await` ends at once. See [tasks.peak](examples/basics/tasks.peak), and [async.md](docs/async.md) for what
comes next.

### Parallel tasks

`parallel async fn` runs in another core. Its task is as any other, so `.await`, `cancel` and
`std/task` work the same:

```peak
parallel async fn count(numbers: int[], user: User) -> int ! TaskError { ... }

let first = count(list, user);      // Both start now.
let second = count(other, user);
console.log(first.await! + second.await!)!;
```

Each parallel task has its own memory and its own event loop, so there are no locks and no
half changed data:

| What goes in or out | |
| --- | --- |
| Numbers, `bool` | Copied |
| Texts, a `record`, a `readonly` list of them | Shared without a copy, because nobody can change them. The small ones are copied, which is faster |
| `struct`, lists, `Map` | Copied when the function is called |
| Functions, tasks, generators, and what has `close`, such as an open file | Does not compile |

- It can always fail, so it needs `! TaskError`, or an error with `From<TaskError>`. `Stopped`
  has the message and the place of a stop, such as a division by zero, which does not end the
  other tasks. The other one is `Cancelled`.
- `numbers.push(1)` does not compile if `numbers` is a parameter, because nobody outside would
  see it. `let own = numbers;` says that the copy is enough.
- A global `let` cannot be used, and a global `const` only if it never changes. `stdin` and
  `random` belong to the main thread: inside, use `Random.new()`.
- It ends when its own tasks have ended too.
- It can be cancelled in a loop without `.await`. While a `using` is open, it leaves at the
  next `.await`, as the other tasks.
- In a test, the clock jumps when no parallel task has anything to do.
- There are as many threads as cores, whatever the number of tasks. Starting one costs some
  microseconds, so give each one enough work.

See [parallel.peak](examples/basics/parallel.peak).

### using

`using` closes a value when its block ends, whichever way the code leaves it: at the end, with
`return`, `break`, `?` or `fail`, or because someone cancelled the task. The last one closes
first.

```peak
impl Close for File {
  fn close(this, exit: Exit) -> void { ... }   // Done, Failed or Cancelled.
}

using file = open("a.txt")?;          // Until the end of the block.

let size = using file = open("b.txt")? {
  file.size()
};                                   // Until the end of its own block, which gives a value.
```

If closing waits or can fail, as the commit of a transaction, implement `AsyncClose<E>`. It needs
a block and an `.await` after it. The value only arrives if closing went well:

```peak
impl AsyncClose<DbError> for Transaction {
  async fn close(this, exit: Exit) -> void ! DbError { ... }
}

let data = using tx = db.begin().await? {
  tx.insert(order).await?;
  tx.load(order.id).await?
}.await?;
```

- Such a block ends at its last line, with `?` or with `fail`. `return` and `break` do not
  compile there, because nobody would see if closing failed.
- If an error or a cancellation leaves the block and closing also fails, the first error goes on
  and the other is written to stderr.
- A cancellation does not cut a `close` that has started.
- `using task = load(1);` cancels the task at the end of the block.
- A stop, such as a division by zero, ends the program without closing.
- Ctrl+C, or the SIGTERM of `kill`, Docker and systemd, cancels every task and the main code, so all
  of them close. A program in a long
  calculation does it at its next `.await`, and a second Ctrl+C ends it at once.

`{ ... }` alone is also a value: `let total = { let a = 1; a + 1 };`. See
[using.peak](examples/basics/using.peak).

## Methods

Declare instance methods with an explicit first parameter, as in
`fn scaled(this, factor: int) -> Rectangle`. The enclosing `impl Rectangle`
supplies the type of `this`. Use `this.width` and `this.area()` inside the
method. Both `rect.scaled(2)` and `Rectangle.scaled(rect, 2)` are valid.
Inside `impl`, functions without a receiver require `static fn`, as in
`static fn create(width: int, height: int) -> Rectangle`. Call them on the
type with `Rectangle.create(3, 4)`. Top-level functions use plain `fn`.

Inside `impl Rectangle`, `Self` stands for `Rectangle` in type annotations,
struct literals and calls. Both `static fn square(side: int) -> Self` and
`fn scaled(this, factor: int) -> Self` can call `Self.create(...)`.
Only the instance method can read `this.width`.

A stored method keeps the receiver selected at capture time. In separate scopes:

```peak
let area = rect.area;
let result = area();
```

```peak
let area = Rectangle.area;
let result = area(rect);
```

Only the second form accepts a rectangle argument. References use inferred
types. See [methods.peak](examples/types/methods.peak).

## Structs and enums

Use `struct { name: "Ada", id: 42 }` to group data without declaring a type.
The compiler infers each field type. Anonymous structs are compatible when
all field names and types match exactly, recursively, regardless of order.
A named struct stays distinct even when its fields match.

```peak
fn point(x: int, y: int) -> struct {
  x: int,
  y: int,
} {
  return struct {
    y: y,
    x: x,
  };
}
```

The same annotation works for parameters, locals and generic arguments.
See [anonymous.peak](examples/types/anonymous.peak) for a nested return value.

Construct a named struct with a literal and supply each field exactly once.
`User { name, age: 3 }` takes `name` from the variable with that name.
Expressions run in source order. Structs with different names are distinct
types. Assignment shares a reference. Writing `alias.name = "Ada";` updates
the object seen through every alias.

Fields and methods default to `public`. A `private` field or method is accessible
only within an `impl` of its declaring type, including on other instances.
A private field also restricts literal construction to that type's impl.
Use a public factory for external callers. Both `private fn` and
`private static fn` are supported.

A `readonly` field can only be initialized in a literal. For example,
`readonly settings: Settings` prevents replacing the reference, while
`user.settings.dark = true;` follows the access rules of `Settings.dark`.
The compiler checks visibility and write permissions in source code.
See [account.peak](examples/types/account.peak) for an executable example.

To protect fields through a particular reference, use
`let shared: User { readonly id } = user;`. Both names still reach the same
object. Changes to `user.id` are visible through `shared.id`. Writing
`shared.name` remains legal if the field allows it. For several fields, use
`User { readonly id, readonly name }`.

The same annotation works in parameters and return types. Inferred aliases
keep their permissions. Source checks reject restoring write access through a
wider annotation, a function argument or a method that could write a protected
field. Passing the receiver on with write access counts as a possible write,
even when the callee only reads it. See [shared.peak](examples/types/shared.peak).

```peak
struct Point {
  x: int,
  y: int,
}

struct Segment {
  start: Point,
  end: Point,
}

let line = Segment {
  start: Point {
    x: 0,
    y: 1,
  },
  end: Point {
    y: 4,
    x: 3,
  },
};
let width = line.end.x - line.start.x;
```

See [structs.peak](examples/types/structs.peak) for nested literals inside an enum.

### Records

A `record` is a struct that never changes, at any depth:

```peak
record User {
  name: string,
  role: Option<Role>,
  tags: readonly string[]
}

let other = User { ...user, name: "Ana" };   // Another one. The first is the same.
user.name = "Ana";                           // Does not compile.
```

It only accepts what cannot change: basic types, texts, other records, `readonly` lists, and
enums and tuples of those. A `struct`, a list `T[]`, a `Map`, a function or a task does not
compile. In `record Page<T>`, the type in `Page<User>` has to meet this too.

Everything else is as in a struct: `impl`, `private`, `@derive` and type parameters. Two records
with the same data are equal with `==`, and a record is a key of `Map` and `Set` if its data
are. `Info` and `Entry` of `std/fs`, `Output` of `std/process` and `DataError` are records.

`...value` copies the fields that are not written, in a struct too. It goes first, and only
once. In a struct, the lists inside are the same ones and not copies.

See [records.peak](examples/types/records.peak).

### Readonly lists

`readonly int[]` is a list that nobody can change. It has the methods that only read, such as
`length`, `map`, `filter`, `contains` and `join`, but not `push`, `sort` or `list[0] = 1`.

```peak
let names: readonly string[] = ["Ana", "Luis"];   // Directly, if it is written there.
let fixed = list.to_readonly();                    // A copy: others can still change the list.
let free = fixed.to_mutable();                     // Another copy.
```

- It is another type than `int[]`, and one does not go where the other is expected.
- `readonly int[][]` protects the outer list. For both, write `readonly (readonly int[])[]`.
- The elements keep their own rules: a `struct` inside can still change.
- It has a hash if its elements have one, so it can be a key.
- It uses the `impl` of `T[]` if the method does not change the list. An interface with `Self` or
  a static method needs `impl Name for readonly T[]`.

### Ownership and memory

Ordinary assignment shares a reference. Use `let owner = move rect;` or
`return move rect;` to transfer a local struct. The source and its previous
aliases become unavailable. A bound method holds its receiver until its
last use. See [move.peak](examples/types/move.peak).

```peak
let rect = Rectangle.create(3, 4);
let read = rect.area;
let before = read();
let owner = move rect;
owner.width = 5;
let after = owner.area();
```

Reading `rect`, writing `rect.width` or calling `read()` after the transfer
fails at check time. A move preserves the source's readonly restrictions.
Ownership covers the record itself. References in nested fields keep their
own sharing rules.

The compiler tracks fresh literals and functions whose successful returns
are provably fresh. It rejects transfers from borrowed parameters, from
outside a repeated loop, or after the identity might have escaped into a
container or a call. A call taking a single reference and returning a scalar
can borrow it. Moves currently require the entire initializer or return value.

The verifier selects primitive-only struct literals stored directly in a
local and accessed solely by field reads or direct transfers to another local.
These use a bounded VM field stack reclaimed on scope exit. Other structs
use the tracing collector, which starts with a budget of 4096 fields and
adjusts it to the live data. Leaving a block removes its locals from the
collector's roots. A transfer changes ownership without copying the record.
Heap reclamation still depends on reachability and the next collection.

Each variant can carry any number of values, as in `Rect(int, int)`. Patterns
bind all of them and `_` ignores one. A struct or enum can contain itself if
some value ends the chain. See [recursion.peak](examples/basics/recursion.peak).
Functions can accept and return enum values. Two enums with identically named
variants are distinct types.

```peak
from "std/console" import { console };

enum Message {
  Quit,
  Say(string),
}

let message = Message.Say("Hello");
if let Message.Say(text) = message {
  console.log(text)!;
} else if let Message.Quit = message {
  console.log("Bye")!;
}
```

See [enums.peak](examples/types/enums.peak) for a complete command handler.
A pattern binds its payload only inside the matching block. Use a bare
variant such as `Message.Quit` for a case without data.

### Match expressions

`match` evaluates its subject once and executes only the selected arm. The
subject type determines what a short name like `.Say` means. Qualified names
such as `Message.Quit` work in the same expression.

```peak
fn describe(message: Message) -> string {
  return match message {
    .Say(text) => text,
    Message.Quit => "Bye",
  };
}
```

A match can also be a statement. Its arms then run for their effects and it
needs no semicolon. Cover each variant exactly once. All arms that produce a
value must agree on its type. A block yields its last expression without a
semicolon. `return` and `fail` exit the enclosing function. Bindings are local
to the arm. The same rules apply to `.Some(value)`, `.None`, `.Ok(value)` and
`.Err(error)`.

`_ => value` takes every variant without an arm, and goes last. Without it, a
new variant is a compile error in each `match` that forgets it.

The subject can also be a number, a `char`, a `string` or a `bool`:

```peak
let kind = match letter {
  'a' | 'e' | 'i' | 'o' | 'u' => "vowel",
  '0'..='9' => "digit",
  _ => "other",
};
```

- `|` joins values, and also variants, as in `.Dot | .Empty => 0`. The names of
  `.Line(n) | .Circle(n)` have to exist in every variant that the arm uses.
- `0..10` leaves out the 10 and `0..=10` includes it, as in a `for`. Only numbers
  and chars have ranges.
- The values are literals, not variables. An arm that can never run because of
  one before it is an error.
- `_` is required, except in a `bool` with `true` and `false`.

A tuple looks at several values. Each place has values, a new name or `_`:

```peak
let answer = match (method, path) {
  ("GET" | "HEAD", "/") => "home",
  ("GET", other) => "a page called {other}",
  ("POST", "/users") => "a new user",
  _ => "not found",
};
```

#### Patterns inside others

A variant or a tuple can have inside values, variants and other tuples. A variant there always
starts with a dot, and a name alone is a new variable:

```peak
match stream.read_line().await {
  .Ok(.Some("quit" | "exit")) => close(),
  .Ok(.Some(line)) => answer(line),
  .Ok(.None) => finish(),
  .Err(.Closed(_) | .TimedOut(_)) => {},
  .Err(error) => report(error),
}

if let Some((name, .Admin)) = found { ... }
```

- The first arm that fits runs, so the order counts.
- An arm that is missing is an error with its shape: `Missing match arm '.Ok(.None)'`.

See [match.peak](examples/basics/match.peak).

## Generics

```peak
struct Stack<T> { private items: T[] }

impl Stack<T> {
  static fn new() -> Self { return Self { items: [] }; }
  fn push(this, item: T) -> void { this.items.push(item); }
}

enum Tree<T> { Leaf, Node(T, Tree<T>, Tree<T>) }
type Pair<T> = (T, T);

fn swap<A, B>(pair: (A, B)) -> (B, A) { return (pair.1, pair.0); }

let names = Stack<string>.new();     // Write the types,
let numbers: Stack<int> = Stack.new();
let swapped = swap((1, "one"));      // or let the values decide.
```

A generic function works for any type, so its body can store, return and pass
a `T` but not print, compare or add it. The compiler checks the body once,
even if nobody calls it, and then makes a version for each type in use. See
[generics.peak](examples/types/generics.peak).

## Interfaces

```peak
interface Ordered {
  fn compare(this, other: Self) -> int;        // Each type writes this one
  fn is_less(this, other: Self) -> bool {      // and gets this one.
    return this.compare(other) < 0;
  }
}

impl Ordered for Player {
  fn compare(this, other: Self) -> int { return this.score - other.score; }
}

fn smaller<T: Ordered>(a: T, b: T) -> T {
  if a.is_less(b) { return a; }
  return b;
}
```

A type implements an interface only when an `impl` says so. Having methods with
the same names is not enough. Structs, enums, numbers, `bool`, `char` and
`string` can implement interfaces. The `impl` can replace a method that has a
body.

- `<T: Show + Ordered>` asks for several interfaces.
- `interface Container<T>` takes type arguments, as in
  `impl Container<int> for Range` or `impl Container<T> for Stack<T>`.
- `impl Show for Stack<T: Show>` applies only when `T` implements `Show`.
- `impl Show for (T: Show)[]` is for every list, and `impl Show for Option<T: Show>`
  for every Option. Write `T[]` if the elements have no limits.
- `static fn empty() -> Self;` declares a function to call as `T.empty()`.

A type cannot get two methods with the same name, unless it implements one
interface with several arguments, such as `From<int>` and `From<string>`. An interface limits a type parameter but is not a type, so a
list cannot mix several types yet.
See [interfaces.peak](examples/types/interfaces.peak).

## Operators

Every file knows these interfaces without an import. A type that implements one
gets its operator:

```peak
struct Vec2 {
  x: float,
  y: float
}

impl Add for Vec2 {
  fn add(this, other: Vec2) -> Vec2 {
    return Vec2 {
      x: this.x + other.x,
      y: this.y + other.y
    };
  }
}

impl Mul<float> for Vec2 {
  fn mul(this, factor: float) -> Vec2 {
    return Vec2 {
      x: this.x * factor,
      y: this.y * factor
    };
  }
}
```

| Interface | Method | Gives |
| --- | --- | --- |
| `Add` `Sub` `Mul` `Div` `Rem` | `add` `sub` `mul` `div` `rem` | `+ - * / %` and `+=` and the others |
| `Neg` | `neg(this)` | `-a` |
| `Equal` | `equal(this, other: Self) -> bool` | `== !=`, `contains` and `index_of` |
| `Hash` | `hash(this) -> int` | Keys of `Map` and elements of `Set` |
| `Ordered` | `compare(this, other: Self) -> int` | `< <= > >=` and `sort`. Less than zero means that `this` goes first. |
| `Display` | `to_string(this) -> string` | `"{a}"` and `console.log(a)` |
| `From<E>` | `static from(source: E) -> Self` | `?` with an error `E` |
| `Index<K>` | `index(this, key: K)` | `a[key]` |
| `IndexSet<K, V>` | `set_index(this, key: K, value: V) -> void` | `a[key] = value` |
| `Iterable<T>` | `iterate(this)`, which returns a `T[]` or an `Iterator<T>` | `for item in a` |
| `Iterator<T>` | `next(this) -> Option<T>` | `for item in a`, until `None` |

- `Add` means `Add<Self>`. The operator can return any type, even a Result.
- A type can implement `Mul<float>` and also `Mul<Vec2>`. The type on the right
  decides. `impl Mul<Vec2> for float` allows `2.0 * vector`.
- `==` needs no `impl`. It compares every part of structs, tuples, enums, lists,
  Option and Result. Write `Equal` to change it, as in comparing only an `id`. A
  value that contains itself stops the program.
- `fn sum<T: Add>(items: T[], start: T) -> T` accepts numbers and strings too.

See [operators.peak](examples/types/operators.peak).

## Documentation

A comment with `/** */` before a declaration explains it, with the format of
[JSDoc](https://jsdoc.app). Editors show it on the name, while completing it and inside its
call.

```peak
/**
 * Finds a user by its number.
 *
 * @param id - The number of the user.
 * @returns The user, or None if nobody has it.
 * @example
 * let ana = find_user(1);
 */
export fn find_user(id: int) -> Option<User> { ... }

/** @deprecated Use `find_user` instead. */
export fn get_user(id: int) -> Option<User> { ... }
```

- The text is Markdown. The types are in the code, so the comment does not repeat them.
- The tags are `@param`, `@typeParam`, `@returns`, `@example`, `@deprecated`, `@see` and
  `@since`. `{@link name}` names something else. Any other tag of JSDoc is only text.
- Functions, methods, types, fields, variants, constants and variables can have one. A
  method without it shows the one of its interface.
- Comments with `//` or `/* */` are never documentation.

`peak check` and the editor also give warnings, which do not stop anything:

| Warning | Meaning |
| --- | --- |
| `W001` | The program uses something with `@deprecated`. An editor crosses it out |
| `W002` | A `@param` or `@typeParam` names one that does not exist |

Nobody sees the warnings of the packages that a program downloads. See
[documentation.peak](examples/basics/documentation.peak).

## Several files

```peak
from "./score.peak" import { total, best as highest };  // A file.
from "./shapes" import { Box };                        // ./shapes/index.peak

export struct Player { name: string }
export fn greet(player: Player) -> string { return "Hi {player.name}"; }
export { Box } from "./shapes";                        // Pass a name on.
```

Only names with `export` can be imported. It goes before `fn`, `struct`,
`enum`, `interface`, `type`, `let` or `const`. The methods of a type go with
it, and `impl` must be in the same file as the type. An `impl` of an interface
can also be in the file of the interface.

A file path starts with `./` or `../`, is relative to the importing file and
ends with `.peak`. Without the extension it names a folder with an `index.peak`.

The main code of each file runs once, before the file that imports it.
Importing files see the current value of an exported variable but cannot
reassign it. Two files cannot import each other. A `.peakc` file includes every
imported file. See [modules.peak](examples/modules/main.peak).

## Packages

A package is a folder with a `peak.toml`. A single file works without one.

```toml
[package]
name = "store"
version = "0.1.0"

[dependencies]
cart = "workspace:"
coins = "workspace:money"
prices = "path:../prices"

[aliases]
"@" = "./src"
```

```peak
from "cart" import { Cart };
from "coins" import { Money };
from "@/config.peak" import { name };   // src/config.peak
```

- `src/main.peak` is the program and `src/lib.peak` is what other packages see.
  They only get the names that it exports.
- A package can import only what its own `peak.toml` declares, and not the files
  of another package by their path.
- The key is the name of the import. It can be different from the name of the
  package.
- An alias starts with `@` and names a folder or a file of the package.

| Source | Package |
| --- | --- |
| `"workspace:"` | The member with the same name as the key |
| `"workspace:money"` | The member `money` |
| `"catalog:"` | What the key means in the `[catalog]` of the workspace |
| `"catalog:old"` | The same, in `[catalogs.old]` |
| `"path:../prices"` | A folder relative to the `peak.toml` |
| `"github:ana/router@3.4.0"` | The tag `v3.4.0` of a repository |

The `peak.toml` above several packages makes a workspace. In a catalog the
sources are written once for all the members:

```toml
[workspace]
members = ["apps/*", "packages/*"]

[catalog]
prices = "path:libs/prices"
```

| Command | Result |
| --- | --- |
| `peak init [folder]` | Creates `peak.toml` and `src/main.peak` |
| `peak init --lib [folder]` | Creates `peak.toml` and `src/lib.peak` |
| `peak run` | Runs the package of the current folder, or the only program of the workspace |
| `peak run api` | Runs the member `api` |

### Packages from GitHub

```bash
peak add github:ana/router         # The latest version
peak add github:ana/router@3.4.0 --as old_router
peak install                       # Download what peak.lock says
peak update router                 # Or every package without a name
peak vendor                        # Copy the packages to vendor/
```

- Peak uses the `git` of the computer, so private repositories work with its
  settings. It never runs code of a package while installing.
- A version is a tag such as `v3.4.0`, and has to be the one in the `peak.toml`
  of the package. Versions are exact. Two packages can use different versions
  of a third one.
- To publish a package, push its tag: `git tag v1.0.0 && git push origin v1.0.0`.
- `peak.lock` has the commit and the SHA-256 of the content of each package.
  Keep it in git. If a tag changes later, `peak install` stops.
- The packages are in `~/.cache/peak`, or in `XDG_CACHE_HOME`. `peak install`
  checks every file again, and downloads a package that changed.
- `peak run` never downloads. It looks in `vendor/` and then in the cache, and
  does not calculate the hashes.
- `peak install --ci` fails if `peak.lock` does not have what `peak.toml` asks.
- A package cannot have links, or use folders outside its repository.

The hash does not need Peak. In the folder of a package:

```bash
find . -type f -printf '%P\0' | LC_ALL=C sort -z | xargs -0 sha256sum -z | sha256sum
```

A manifest has only tables, texts and lists of texts. An unknown name is an
error. See [the shop](examples/projects/shop/peak.toml).

## std/bytes

Numbers and texts inside bytes, for binary files and protocols:

```peak
from "std/bytes" import { ByteOrder, ByteReader, ByteWriter };

let writer = ByteWriter.new(ByteOrder.Big);      // The order of most network protocols.
writer.write_u16(3);
writer.write_text("Ana");
writer.bytes;                                    // [0, 3, 65, 110, 97]

let reader = ByteReader.new(writer.bytes, ByteOrder.Big);
let length = reader.read_u16()?;
let name = reader.read_text(int(length))?;
```

There is a `read_` and a `write_` for `u8`, `i8`, `u16`, `i16`, `u32`, `i32`, `u64`, `i64`, `f32`,
`f64`, `bytes` and `text`. A read that needs more bytes fails with
`BytesError.Incomplete(missing)` and reads nothing, so it can try again when they arrive.

## std/collections

```peak
from "std/collections" import { Map, Set };

let ages = Map<string, int>.new();
ages["Ana"] = 30;
let age = ages["Ana"].or_else(0);
for (name, age) in ages { }

let seen = Set.from(["a", "b"]);
if seen.add("c") { }  // true, because it is new.
```

Reading a key gives an `Option`. Both keep the order of insertion, and a `for`
visits the elements that existed when it started. Assigning or passing one
shares it, like a list. `==` ignores the order.

| Map | Result |
| --- | --- |
| `Map<K, V>.new()`, `Map.from([(key, value)])` | A new map |
| `map[key]`, `map.remove(key)` | `Option` of the value |
| `map[key] = value` | Adds or replaces |
| `update(key, old => ...)` | Changes a value. `old` is an `Option`, as in `old.or_else(0) + 1` |
| `contains(key)`, `is_empty()` | `bool` |
| `length()` | `int` |
| `keys()`, `values()` | A new list |
| `clear()`, `clone()` | |

| Set | Result |
| --- | --- |
| `Set<T>.new()`, `Set.from(list)` | A new set |
| `add(x)`, `remove(x)` | `bool`, whether the set changed |
| `contains(x)`, `is_empty()`, `is_subset(other)` | `bool` |
| `union(other)`, `intersection(other)`, `difference(other)` | A new set |
| `length()`, `to_list()`, `clear()`, `clone()` | |

A key can be a number, text, `bool`, `char`, tuple, enum or struct. The language
computes its hash. Every field of a struct must be `readonly` and cannot
contain a list `T[]`, because a key that changes would be lost. A `record` and a `readonly T[]`
need nothing else. `NaN` is not equal to
itself, so a map never finds it.

A type with its own `Equal` also needs its own `Hash`. Values that are equal
must have the same hash, and the fields that it uses should not change.

```peak
impl Equal for User {
  fn equal(this, other: Self) -> bool { return this.id == other.id; }
}
impl Hash for User {
  fn hash(this) -> int { return this.id.hash(); }
}
```

See [collections.peak](examples/modules/collections.peak).

## std/csv

```peak
from "std/csv" import { Csv };

let users = Csv.decode<User>(text)?;               // The same @derive as JSON.
let output = Csv.encode(users, separator: ';')?;   // ',' by default.
let rows = Csv.parse(text)?;                       // string[][], for an unknown shape.
let plain = Csv.format([["a", "b"], ["1", "2"]])?;
```

- `decode` and `encode` use the first line for the names of the fields. The
  columns can have any order, and the ones that the type does not have are ignored.
- Each cell becomes the type of its field: `"007"` is `"007"` in a `string` and 7
  in an `int`. An empty cell is `None` in an `Option`, also in `Option<string>`.
- Errors say the line and the column, as in
  `line 3, age: expected int, found 'x'`.
- A cell with the separator, a quote or a line break goes between quotes, with
  each quote inside twice. Lines can end with `\n` or `\r\n`. Empty lines are not rows.
- `encode` fails if a field has a list or an object. NaN and infinity become an
  empty cell.

See [csv.peak](examples/modules/csv.peak).

## std/encoding

```peak
from "std/encoding" import { Hex, Base64, Base64Url, Base32 };

let bytes = "hola".bytes();
Hex.encode(bytes);               // "686f6c61", or in capitals with upper: true
Base64.encode(bytes);            // "aG9sYQ=="
Base64Url.encode(bytes);         // "aG9sYQ", for links and tokens
Base32.encode(bytes);            // "NBXWYYI=", for codes that people type

let data = Base64.decode(text)?;       // u8[]
let word = Base64.decode_text(text)?;  // string
```

Wrong text is a `ParseError`, as in `position 3: invalid character '*'`. Use
`decode(text, spaces: true)` for text in several lines. `Base64` needs the `=`
of the end. They are optional in `Base64Url` and `Base32`. `Hex` and `Base32`
read capitals and small letters.
See [encoding.peak](examples/modules/encoding.peak).

## std/fs

Reads and writes files without stopping the other [tasks](#tasks).

```peak
from "std/fs" import { fs, WriteMode };

let text = fs.read_text("notes.txt").await?;
fs.write_text("notes.txt", "Hello\n").await?;                            // Replaces it.
fs.write_text("notes.txt", "More\n", mode: WriteMode.Append).await?;
fs.write_text("notes.txt", "Other", mode: WriteMode.New).await?;         // Error: it exists.
```

| Operation | Result after `.await?` |
| --- | --- |
| `read_text(path)`, `read_bytes(path)` | All of it, as `string` or `u8[]` |
| `write_text(path, text, mode)`, `write_bytes(path, bytes, mode)` | Writes all of it |
| `open(path)` | A `FileReader`, with `read(limit)` and `read_text()` |
| `create(path, mode)` | A `FileWriter`, with `write_text(text)` and `write_bytes(bytes)` |
| `exists(path)` | `bool` |
| `info(path)` | The kind, the size and the last change |
| `list(path)` | The name, the path and the kind of each thing in a folder, by name |
| `create_dir(path)` | Also creates the folders around it. It can already exist. |
| `copy(from, to, replace: true)`, `move(from, to)` | |
| `remove(path)`, `remove_dir(path, contents: false)` | |
| `temp_dir()` | A folder that a `using` removes at its end |

```peak
using file = fs.create("big.csv").await?;
for row in rows {
  file.write_text("{row}\n").await?;
}
```

`lines(path)` and `walk(path)` are [generators](#generators). The file closes with the loop:

```peak
for line.await? in fs.lines("server.log") {     // Without keeping it all in memory.
  console.log(line)?;
}
for entry.await? in fs.walk("src") {            // Also enters the folders inside.
  console.log(entry.path)?;
}
```

All of them fail with an `IoError`: `NotFound`, `AlreadyExists` and `Denied` have the path,
and `Other` has a message. See [files.peak](examples/modules/files.peak).

## std/json

```peak
from "std/json" import { Json };

@derive(Encode, Decode)
struct User {
  name: string,
  @name("created_at") created: int,  // Another name in the JSON.
  email: Option<string>              // It can be missing or null.
}

let user = Json.decode<User>(text)?;
let line = Json.encode(user);
let pretty = Json.encode(user, indent: 2);
```

`@derive` writes the conversion of a struct or an enum. Every field needs a type
that has one: numbers except `u64`, `bool`, `char`, `string`, `Option`, lists,
`Map`, `Set` and other types with `@derive`. Extra fields in the text are
ignored. A missing one is an error, unless it is an `Option`. An int never
loses digits, and `1.5` is not a valid `int`.

A variant without values is its name, as in `"Admin"`. One with values is an
object, as in `{"Guest": 4}` or `{"Pair": [1, "a"]}`.

Errors are a `DataError` with the `path` and the `message`. As a text it says
`users[2].age: expected int, found string`, or
`line 3, column 5: expected ',' or ']', found 'x'` if the text is not JSON.

Use `Json.parse` if you do not know the shape of the text:

```peak
let data = Json.parse(text)?;
let name = data["user"]["name"].as_string().or_else("?");
```

It gives a `Data`, an enum with `Null`, `Bool`, `Int`, `Float`, `Text`, `Raw`,
`List` and `Object`. JSON never gives a `Raw`, which is a text without a known
type, such as a cell of CSV. A key that is missing gives `Null`. `as_bool()`, `as_int()`,
`as_float()`, `as_string()`, `as_list()` and `as_object()` return an `Option`.
The text can have 200 levels, and cannot have `\u0000`. NaN and infinity are
written as `null`.

`Data`, `Encode` and `Decode` are in `std/data`, because they do not depend on
JSON. Write your own `impl` for a type that needs another form:

```peak
from "std/data" import { Data, Encode };

impl Encode for Day {
  fn encode(this) -> Data { return Data.Text("{this.year}-{this.month}"); }
}
```

See [json.peak](examples/modules/json.peak).

## std/log

```peak
from "std/log" import { log };

log.info("server ready", [("port", "8080")]);
log.warn("slow query");

let request = log.with([("request", "a1")]);  // Adds the field to each line.
request.error("cannot save");
```

```text
11:03:20 INFO  server ready port=8080
11:03:20 WARN  slow query
11:03:20 ERROR cannot save request=a1
```

The lines go to stderr. A failure to write them does not stop the program.
`PEAK_LOG` chooses the lowest level: `debug`, `info`, `warn`, `error` or `off`.
It is `info` by default. `PEAK_LOG_FORMAT=json` writes one JSON object for each
line, with the time in UTC.

A program can change `log.level` and `log.format`, or create another log.
`write` receives each line, which is useful in tests:

```peak
from "std/log" import { Logger, Level, Format };

let lines: string[] = [];
let audit = Logger.new(level: Level.Warn, format: Format.Json, write: line => lines.push(line));
```

Line breaks inside a message are written as `\n`, so a text from outside cannot
write a false line. Use `log.is_on(Level.Debug)` before slow work for a message.

## std/math

```peak
from "std/math" import { pi, pow };
let area = pi * pow(2.5, 2);
```

| Names | |
| --- | --- |
| `pi`, `tau`, `e` | Constants |
| `sqrt`, `cbrt`, `pow`, `hypot`, `exp`, `ln`, `log2`, `log10` | Powers and logarithms |
| `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2` | Angles in radians |
| `floor`, `ceil`, `trunc`, `round` | They return a `float`. Use `int(floor(x))` for an integer. |
| `abs`, `min`, `max`, `clamp`, `is_nan`, `is_finite` | Written in Peak |

They take floats. An impossible result is NaN, as in `sqrt(-1)`. See
[math.peak](examples/modules/math.peak).

## std/net

TCP connections:

```peak
from "std/net" import { TcpListener, TcpStream };

using stream = TcpStream.connect("localhost", 6379).await?;
stream.write_text("PING\r\n").await?;
let answer = stream.read_line().await?;       // None once the other side has finished.

using listener = TcpListener.bind("127.0.0.1", 8080).await?;
for stream.await? in listener {
  answer(stream).detach();                    // A task for each connection.
}
```

| `TcpStream` | Result |
| --- | --- |
| `read(limit)` | What has arrived, at most `limit` bytes, and none at the end |
| `read_exact(count)` | That many bytes, or `Closed` if the other side finishes before |
| `read_line()`, `lines()` | Text without its line break. A line has a limit of 64 KiB |
| `read_text()` | Everything until the end, with a limit of 16 MiB |
| `write_text(text)`, `write_bytes(bytes)` | They end when the system has it, not when the other side does |
| `finish()` | Says that nothing else will be sent. It can still read |
| `abort()` | Cuts the connection at once |
| `local`, `remote` | The `SocketAddress` of each side |

- A `timeout` in milliseconds is a parameter of all that waits: `stream.read(1024, timeout: 5000)`.
  `connect` waits 30 seconds at most. The others have no limit without it.
- A read that runs out of time or is cancelled loses nothing: the next one has those bytes.
  A write can have sent a part, so close the connection.
- TCP does not keep the size of each write. Two can arrive together, or one in parts.
- The options of the socket are parameters, such as `no_delay`, `keep_alive` and `backlog`. The editor
  shows all of them.
- A `TcpListener` can go to several `parallel` tasks, and each connection goes to one of them. A
  `TcpStream` stays in its thread.
- `listener.close()` ends the `for` of all of them. The connections that are open go on.

Errors are a `NetError`, such as `Refused("127.0.0.1:80")`, `TimedOut`, `InUse` or `Closed`. See
[net.peak](examples/modules/net.peak).

## std/path

Works with the text of a path, without looking at the disk. A path is a `string`.

```peak
from "std/path" import { path };

path.join("src/api", "../main.peak");  // src/main.peak
path.name("src/main.peak");            // main.peak
path.stem("src/main.peak");            // main
path.extension("src/main.peak");       // Some("peak")
path.parent("src/main.peak");          // Some("src")
```

## std/http

A server of HTTP/1.1. `handle` gives the response of each request, and every error goes to
`on_error`:

```peak
from "std/http" import { http, HttpError, Request, Response };
from "std/net" import { TcpListener };

enum AppError { Http(HttpError), Missing(string) }

impl From<HttpError> for AppError {
  static fn from(error: HttpError) -> Self { return Self.Http(error); }
}

async fn handle(request: Request) -> Response ! AppError {
  return match (request.method, request.path) {
    ("GET", "/") => Response.html("<h1>Hello</h1>"),
    ("POST", "/users") => {
      let user = request.json<User>().await?;
      Response.json(user, status: 201)
    },
    (_, path) => { fail AppError.Missing(path); }
  };
}

fn on_error(error: AppError, request: Option<Request>) -> Response {
  return match error {
    .Missing(path) => Response.text("There is no {path}", status: 404),
    .Http(problem) => problem.to_response(),        // 400, 408, 413, 431...
  };
}

using listener = TcpListener.bind("127.0.0.1", 8080).await?;
http.serve(listener, handle, on_error).await?;
```

- `on_error` has no request when what arrived is not valid HTTP. A program without errors of its own
  uses `HttpError` in both functions.
- The body arrives when the program asks: `text()`, `json<T>()`, `bytes()`, or `chunks()` for one that
  does not fit in memory. `max_body` in each one changes the limit for that request.
- `request.query["page"]` and `request.headers["Accept"]` are an `Option`, and `all(name)` gives every
  value. Capital letters do not matter in a header.
- `Response` has `text`, `html`, `json`, `bytes`, `empty`, `redirect`, `stream`, `stream_text`, `events`
  and `upgrade`. All take `status` or `headers` where they make sense.
- The limits are parameters of `serve`: `max_body` (1 MiB), `max_headers` (16 KiB), `max_connections`
  (10,000), `receive_timeout` (30 s) and `idle_timeout` (60 s).
- If the client leaves, nothing is cancelled. `request.is_closed()` tells it, and
  `request.closed().await` waits for it.
- For several threads, give the same listener to a `serve` in each parallel task.
- A bug in `handle`, such as a division by zero, stops the program, or only its parallel task.

`Response.events` sends messages to the `EventSource` of a browser (SSE):

```peak
async gen fn clock() yield string {
  loop {
    yield "tick";
    sleep(1000).await;
  }
}

("GET", "/clock") => Response.events(clock()),
```

`Response.upgrade("echo", run)` gives the connection to another protocol.

`serve` ends when the listener closes and the requests in course have their answer:

```peak
using signals = process.signals([Signal.Interrupt, Signal.Terminate]);
let server = http.serve(listener, handle, on_error);
signals.next().await;
listener.close();
timeout(server, 10_000).await??;        // At most 10 seconds more.
```

See [http.peak](examples/modules/http.peak).

## std/process

```peak
from "std/process" import { process };

let mode = process.args[0].or_else("debug");   // release, in: peak build.peak release
let home = process.env("HOME");                // Option<string>

let output = process.run("git", ["status", "--short"]).await?;
console.log(output.stdout)?;

using server = process.spawn("node", ["app.js"])?;   // Ends with its block.
```

- `run` waits for the end and gives what the program wrote. `spawn` goes on, and the
  program uses the same terminal. `server.wait().await?` waits for it.
- A code that is not zero is always an error, `ProcessError.Failed(output)`, which has the
  code and what the program wrote.
- `for line.await? in process.lines("git", ["log"])` gives each line while the program runs.
  The way out of the loop ends the program.
- No shell reads the arguments, so a name with spaces or `;` is safe.
- Both take `cwd: "folder"` and `env: [("NAME", "value")]`. `run` also takes `input: "text"`.
- Cancelling the task of a `run`, or Ctrl+C, ends its program.

### Signals

Ctrl+C and SIGTERM cancel everything. With `signals`, the program decides:

```peak
using signals = process.signals([Signal.Interrupt, Signal.Terminate]);
signals.next().await;              // Or: for signal.await in signals { ... }
listener.close();
```

- There are `Interrupt`, `Terminate`, `Hangup`, `User1` and `User2`.
- They come in their order, and the ones that arrive before `next` wait for it.
- While it is open, a second Ctrl+C is one more signal and does not end the program. When it closes,
  they do again what they did before.

## std/random

```peak
from "std/random" import { random, Random };

random.int(1, 6);          // Both ends included.
random.float();            // From 0 to 1, without the 1.
random.bool();
random.pick(names);        // Option, None if the list is empty.
random.shuffle(cards);     // Changes the list.
random.sample(names, 2);   // Two different elements.

let game = Random.seeded(42);  // Always the same sequence.
```

Do not use it for passwords or tokens, because the numbers can be guessed.
`std/crypto` will have secure ones. See [random.peak](examples/modules/random.peak).

## std/sync

What several tasks use at the same time, also in different threads. All of these can be global
constants, parameters and fields of a `record`.

### Channel

A queue. Each value goes to one receiver:

```peak
from "std/sync" import { Channel };

let paths: Channel<string> = Channel.new(100);   // How many can wait. It has no default.
paths.send("a.txt").await?;                      // Waits if it is full, fails if it is closed.
paths.close();                                   // A `using` does it too.

for path.await in paths { ... }                  // Ends when it is closed and empty.
```

- `receive()` gives an `Option`, which is `None` when it is closed and empty.
- `receive_timeout(ms)` waits only some time and loses nothing. `timeout(paths.receive(), ms)`
  does not cancel the `receive`, which takes the next value.
- For an answer, send a `record` with another channel: `record Ask { id: int, reply: Channel<User> }`.
- To stop the workers, close the channel. A parallel task that is cancelled can lose the value
  that it was working with.

### Atomic

An `int` or a `bool`. Nothing waits, so there is no `.await`:

```peak
const hits = Atomic.new(0);
hits.add(1);               // The new value. In JavaScript it is the one before.
hits.load();
hits.store(0);
hits.exchange(5);              // The one before.
hits.compare_exchange(5, 6);   // The one before. It only changes if it was 5.
```

### Mutex

A value that one task at a time can change:

```peak
const bank = Mutex.new(Bank { total: 0, moves: [] });
{
  using state = bank.lock().await;
  state.value.total += 50;
}                                // Here it keeps what `state.value` has, also after an error.
let now = bank.load();           // A copy of what the last one left, without waiting.
```

- Only a `using` can have the value, and there is no `.await` while it has it. So nobody waits
  for long, and two of them never block each other. Values that change together go in one `Mutex`.
- If a parallel task stops inside, with a division by zero for example, its memory is gone and
  the value is the one before.
- The value is copied in and out. A `record` inside is shared instead.

### SharedMap

```peak
const visits: SharedMap<string, int> = SharedMap.new();
visits.update("home", n => n.or_else(0) + 1).await;   // The new value.
visits.set("about", 1).await;
visits.get("home");                                   // Option<int>, without waiting.
```

Each operation only touches its key. What writes has `.await`, because another task can be in the
middle of an `update` of that key. It also has `remove`, `contains`, `length`, `is_empty`, `keys`
and `entries`.

### Semaphore

```peak
const slots = Semaphore.new(10);
using slot = slots.acquire().await;   // At most ten at a time. It can use `.await`.
```

If every task waits for another one, for example because nobody closed a channel, the program
stops and says where they wait. See [sync.peak](examples/basics/sync.peak).

## std/task

`Promise<T, E>` is a task that ends when the program says so, for a result that comes from
somewhere else, such as an event. Only the first result counts.

```peak
from "std/task" import { Promise };

let answer = Promise<int, string>.new();
answer.resolve(42);       // true. Another resolve or reject gives false.
answer.task.await?;
```

| Function | Result |
| --- | --- |
| `all(tasks)` | All the values, or the first error that happens |
| `settled(tasks)` | What each one gives, with its error |
| `race(tasks)` | The first one that ends |
| `any(tasks)` | The first one that ends well, or all the errors |
| `timeout(task, ms)` | What the task gives, or a `TimeoutError` |
| `all_limit(items, 10, action)` | As `all`, with ten at a time |
| `join_all(tasks)` | As `all`, for tasks that give no value |

```peak
let users = all(ids.map(id => load(id))).await?;
let user = timeout(load(1), 1000).await??;    // One ? for the time and one for load.
```

None of them cancels the other tasks. A `TaskGroup` does it at the end of its block:

```peak
using group = TaskGroup.new();
let first = load(1);
group.add(first);           // Its error has to accept TaskCancelled.
```

## std/time

`sleep(ms).await` waits without stopping the other [tasks](#tasks).

## std/toml

```peak
from "std/toml" import { Toml };

let config = Toml.decode<Config>(text)?;  // The same @derive as JSON.
let text = Toml.encode(config)?;
let data = Toml.parse(text)?;             // A Data, for an unknown shape.
```

It reads TOML 1.1. Errors say the place, as in
`line 3, column 8: expected a value, found 'hello'. A text needs quotes`.

- Dates and times are checked and become texts, such as `"2026-12-31T10:00:00Z"`.
- `Toml.encode` leaves out an `Option` without a value. It fails with
  `a[1]: TOML has no null` if one is inside a list, or if the value is not a
  struct or a map.
- The values of a table go before the tables inside it. Comments are lost.
- The text can have 100 levels inside a value.

See [toml.peak](examples/modules/toml.peak).

## std/url

```peak
from "std/url" import { Url, Query };

let url = Url.parse("https://a.com:8080/users?id=3#top")?;
url.host;                          // "a.com"
url.port;                          // Some(8080)
url.query["id"];                   // Some("3")
url.query["page"] = "2";
"{url}";                           // "https://a.com:8080/users?id=3&page=2#top"

Url.escape("café con leche");      // "caf%C3%A9%20con%20leche"
Url.unescape(text)?;
Query.parse("q=hola&page=2")?;
```

`Url` has `scheme`, `user`, `password`, `host`, `port`, `path`, `query` and
`fragment`. Only `path` keeps its escapes, and `url.segments()?` gives its parts
without them. `Url.parse` reads complete links with `://`. A character that
needs an escape is an error.

`Query` keeps the order. A name can repeat: `query[name]` is the first value and
`query.all(name)` has all of them. `query.add(name, value)` adds one more.
See [url.peak](examples/modules/url.peak).

## Loops

See [loops.peak](examples/basics/loops.peak) for nested loops and early returns.

- `for i in 0..5 {}` visits 0 through 4. Use `0..=5` to include 5.
  Both integer bounds are evaluated once. Descending ranges are empty.
  The index is local to the body.
- `for x in list {}` visits each element of a list or an array.
- `for condition {}` evaluates a boolean before each iteration.
- `loop {}` repeats indefinitely.

`break;` exits the nearest loop. `continue;` starts its next iteration.
`return` exits the function, even inside several loops.

Label a loop with an apostrophe and a name followed by a colon.
Only enclosing loops are visible. Active labels must be unique, and a name
can be reused after its loop ends.

```peak
'step: for i in 0..5 {
  loop {
    if i == 1 {
      continue 'step;
    }
    if i == 3 {
      break 'step;
    }
    break;
  }
}
```

### Generators

A `gen fn` gives several values, one with each `yield`. Its code runs only when someone asks for
the next value, and then it stops there.

```peak
gen fn naturals() yield int {
  let n = 0;
  loop {
    yield n;
    n += 1;
  }
}

for n in naturals() {
  if n == 3 {
    break;            // It closes the generator, and each `using` that it has open.
  }
}

let numbers = naturals();
numbers.next();       // Some(0)
numbers.next();       // Some(1)
```

- The call gives a `Generator<int>`. It starts with the first value that someone asks for.
- `return;` ends it. `yield* other();` gives all the values of another one, or of a list.
- Every way out of a `for` closes its generator. If you ask with `next()`, close it with
  `using numbers = naturals();`. One that nobody has disappears without running more code.
- `gen fn rows() yield Row ! E` gives a `Result` each time, and ends after the first error.
  `for row? in rows()` takes the value out, and the error leaves the function. In the main code
  and in tests use `for row! in rows()`.

The signature has up to three types: what each `yield` gives, what `return` gives and the error.

```peak
gen fn load(texts: string[]) yield int -> Summary ! ParseError {
  let total = 0;
  for text in texts {
    let n = int.parse(text)?;
    total += n;
    yield n;
  }
  return Summary { total: total };
}

let items = load(texts);                 // Generator<int ! ParseError, Summary>
for n? in items {
  console.log("{n}")?;
}
let summary = items.output();            // Option<Summary>
```

- `output()` is None if the generator has not ended, if it failed or if the loop left before its
  end. A loop over `load(texts)` itself gives a warning, because nobody can read the output.
- In another generator, `let summary = yield* load(texts);` gives all its values and then has its
  output.

An `async gen fn` can also use `.await`. Its loop says where it waits, and gives time to the
other tasks:

```peak
async gen fn errors(path: string) yield string ! IoError {
  for line.await? in fs.lines(path) {
    if line.contains("ERROR") {
      yield line;
    }
  }
}

for line.await! in errors("server.log") {
  console.log(line)!;
}
```

The call gives an `AsyncGenerator<Result<string, IoError>>`. Any type that implements
`AsyncIterator<Item>` works in such a loop. See the project [logs](examples/projects/logs/main.peak).

## Tests

Write tests in `*.test.peak` files or next to the code. Running the program ignores them.

```peak
describe "Cart" {
  let cart = Cart.new();  // Runs again before each test.
  cart.add("bread", 3);

  test "adds prices" {
    cart.add("milk", 2);
    assert(cart.total() == 5);
  }

  test "starts with one product" {
    assert(cart.size() == 1, "the other test added milk");
  }
}

test "parses {text}" for (text, expected) in [("1", 1), ("-7", -7)] {
  assert(int.parse(text)? == expected);
}

test "rejects a zero" stops "Division by zero" {
  let zero = 0;
  let result = 1 / zero;
}
```

Each test starts the program from zero, so it runs the code before it and never sees changes from another test. An error passed on with `?` fails the test. 
`assert(condition, message)` works in any code. The message is optional. A failure
shows both sides of a comparison, or the variables of another condition, and
points to the false part of an `&&`:

```
cart.test.peak:8:3: assert failed
8 |   assert(text.contains(part));
  |   ^
  text: "hello world"
  part: "bye"
```

| Form | Checks that |
| --- | --- |
| `assert.close(value, 0.3, 0.001)` | Two floats differ at most by the margin. |
| `assert.fails(result, "text")` | A Result is an error that contains the text, or an Option is None. |
| `assert.stops("text") { }` | The block stops the program, and then the test goes on. |
| `assert.prints("hello\n") { }` | The block writes exactly this to standard output. |

The text of `fails` and `stops` is optional. `stops` and `prints` only work inside a
test.

| Form | Use |
| --- | --- |
| `test.skip "name" { }`, `test.skip("reason") "name" { }` | Do not run it. |
| `test.skip_if(condition, "reason") "name" { }` | Skip it when the condition is true. The reason is optional. |
| `test.only "name" { }` | Run only the tests with `.only`. |
| `test.todo "name";` | A test to write later. |
| `test.timeout(10000) "name" { }` | Change its limit, in milliseconds. Goes with any other modifier. |
| `test.failing "name" { }` | A known bug. It must fail, and the run fails once it passes. |

```sh
./build/peak test                  # Every test under the current folder.
./build/peak test tests/language
./build/peak test --filter "Cart adds"
./build/peak test --ci             # Also fails if a test has .only.
./build/peak test --timeout 1000   # Instead of 5000 ms per test. 0 for no limit.
```

A test that takes too long fails and the others go on. The report adds the time of
the slow ones. The filter looks for its text in the names of the groups and the test. The search skips hidden folders and `vendor`.

### Mocks

To replace a service in a test, limit the function with an interface and pass a
mock. It implements the interface and records every call:

```peak
interface Mailer {
  fn send(this, to: string, body: string) -> bool;
  fn close(this) -> void;
}

fn welcome<M: Mailer>(mailer: M, name: string) -> bool {
  return mailer.send("{name}@mail.com", "Hello");
}

test "sends an email" {
  let mailer = mock Mailer { send: true };

  assert(welcome(mailer, "ana"));
  assert(mailer.send.calls.length == 1);
  assert(mailer.send.calls[0]!.to == "ana@mail.com");
  assert(mailer.send.results[0]! == true);
  assert(mailer.close.calls.length == 0);
}
```

`calls` has the arguments by name and `results` the responses, in the same order.
Both are lists, so `mailer.send.calls.clear()` starts to count again. A method that
returns nothing only has `calls`.

| Response | Meaning |
| --- | --- |
| `send: true` | The same value for every call. |
| `send: mock.each([false, true])` | One value per call. The test fails if it runs out of them. |
| `send: call => call.to != ""` | Computes each response from the arguments of the call. |
| None | The test fails if something calls the method, unless it returns nothing. |

Those failures stop the test even inside `assert.stops`. A method with a body in the
interface keeps it, and is recorded only if the mock gives it a response. A mock
keeps the arguments themselves, so it shows later changes to a struct. It cannot
have static or generic methods.

## Compile and run bytecode

```sh
./build/peak examples/basics/hello.peak
./build/peak examples/basics/hello.peak -o build/example.peakc
./build/peak build/example.peakc
```

Both runs print 42. When a program stops, the error shows the file, line and
column, and the calls that led there. A .peakc file shows them too. To run a .peakc file on another machine, build the
Peak VM for that machine.

## Language design

The [language proposal](docs/language.md) and [I/O design](docs/stdio.md)
describe features beyond the current prototype.

## Compiler diagnostics

Run `./build/peak check file.peak` to locate the compile errors. It shows up to 20,
and none that is only a consequence of another one.
For example, an undeclared variable produces this diagnostic on stderr.

```text
file.peak:2:13: error[C001]: Unknown variable 'price'
2 | let total = price * 3;
  |             ^~~~~
```

The CLI highlights the source line on compatible terminals. Set
`NO_COLOR=1` for plain text or `CLICOLOR_FORCE=1` to force ANSI color
when redirecting stderr. NO_COLOR takes precedence.

## Editors

`peak lsp` is a language server. It shows the errors while you write, colors the code
and formats the file. For Neovim 0.11 or later, put `build/peak` in the PATH and add this to `init.lua`.

```lua
vim.opt.runtimepath:append("/path/to/lang01/editors/neovim")
vim.lsp.enable("peak")
```

It also shows the type of a name (`K`), goes to its definition (`gd`), finds its uses
(`grr`), renames it in the whole project (`grn`) and lists the symbols of the file (`gO`).
While you write it offers the names that fit, and in a call it shows the parameters
(`Ctrl+S` in insert mode). To see the names without a completion plugin, press
`Ctrl+X Ctrl+O`.

Use `vim.lsp.buf.format()` to format. To do it on each save:

```lua
vim.api.nvim_create_autocmd("BufWritePre", {
  pattern = "*.peak",
  callback = function() vim.lsp.buf.format() end,
})
```

`make editors` builds the Tree-sitter grammar, which colors the code even when it has errors.
It needs `tree-sitter` and `rustup target add wasm32-wasip2`.

For Zed, `make editors INSTALL=--install` also builds the extension and links it. If `peak`
is not in the PATH, write where it is in the settings of Zed:

```json
"lsp": {
  "peak": { "binary": { "path": "/path/to/lang01/build/peak", "arguments": ["lsp"] } }
}
```

If the Material Icon Theme is installed in Zed, `make editors` also builds **Material Icon
Theme with Peak**, the same theme with the icons of the files of Peak. Choose it with
`icon theme selector: toggle`.

Zed shows a button next to each `test` and `describe` that runs it. That one does need
`peak` in the PATH.

## Formatting scripts

```sh
./build/peak fmt examples/basics/greeting.peak
./build/peak fmt --check examples/basics/greeting.peak
```

The first command writes formatted source to stdout. The second exits with
status 1 when formatting would change the file and 0 when it already matches.
Both commands leave the input file untouched. Redirect output to a different
file to save the result.

The formatter needs correct syntax and imports that exist, but it does not check
the types. It keeps
literal spelling, normalizes spaces around operators and inside imports, keeps
comments, puts each statement on its own line, preserves one blank line
between groups and ends the file with LF. A list that starts on a new line after
`[` keeps one value per line. The formatter accepts source files only.
