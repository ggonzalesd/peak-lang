# Cauce as a typed scripting language

Design draft. Run a file with `cauce app.cau`, including top-level statements and `.await` without requiring a main function. The standard library uses English names. See the [README](../README.md) for the current prototype.

The [package proposal](packages.md) explores module resolution, workspaces and dynamic imports.

## Syntax and types

Static signatures, local inference with `let` and automatic memory management. Initial types include int, float, bool, string, void, T[], Map<K, V>, struct and enum with associated data.

`let` variables can be reassigned and `const` variables cannot. A repeated
declaration creates a new variable, possibly with another type, that hides
the previous one until its block ends. Functions can read and write top-level
`let` variables.

Blocks require braces. Conditions and iteration omit parentheses. Use for with conditions or iterators and loop for indefinite repetition. The design omits while.

```ts
fn indexOf(values: int[], target: int) -> Option<int> {
    for i in 0..values.length {
        let value = values[i]?;
        if value == target {
            return Some(i);
        }
    }
    return None;
}
```

a..b excludes b and a..=b includes it. Other forms include `for attempts > 0 { ... }` and `loop { ... }`. break leaves the nearest loop and continue starts its next iteration. return exits the nearest function or task.

## Variants and absence

```ts
enum Event {
    Exit,
    Message(string),
    Move { x: int, y: int },
}

fn describe(event: Event) -> string {
    return match event {
        Event.Exit => "Exit",
        Event.Message(text) => text,
        Event.Move { x, y } => "({x}, {y})",
    };
}
```

match must cover all variants. For one variant use `if let Some(value) = indexOf(values, 7) { ... }`. Initialize variables before reading them. Option<T> represents Some(T) or None. Cauce has no general null or undefined values. In an Option function, ? on None immediately returns None. For Option<T>, `opt catch fallback` unwraps Some or evaluates fallback on None. The err and trace forms require Result.

## Errors

```ts
enum MathError { DivisionByZero }

fn divide(a: int, b: int) -> int ! MathError {
    if b == 0 {
        fail MathError.DivisionByZero;
    }
    return a / b;
}

let ratio = divide(10, 0) catch 0;
```

T ! E abbreviates Result<T, E>. In these functions return produces Ok and fail produces Err. The ? suffix unwraps success or returns the error to the caller. catch resolves failures locally with a value or block.

### Handling and propagation

In `catch expression`, evaluate the alternative only on failure. Its type must match the success type. Call parentheses distinguish invoking a function from passing it as a value.

```cau
let port = parsePort(text) catch 8080;
let other = parsePort(text) catch defaultPort();
let handler = loadHandler(name) catch defaultHandler;
handler(request);
```

If defaultPort returns int, `parsePort(text) catch defaultPort` fails type checking because the alternative is a function where int is expected.

In `catch err`, err receives the typed error directly. With a union such as `IoError | JsonError`, if let and match recognize variants from both types. The form `catch err, trace` also exposes the diagnostic. The block runs only on failure.

```ts
fn loadProfile(path: string) -> Profile ! (IoError | JsonError) {
    let text = blocking.readText(path)?;
    return decode<Profile>(text)?;
}

fn profileOrDefault(path: string) -> Profile ! (IoError | JsonError) {
    return loadProfile(path) catch err, trace {
        if let IoError.NotFound = err {
            return Profile.defaults();
        }
        console.error(trace.stack)?;
        fail err;
    };
}
```

The compiler checks that the signature covers propagated errors. Here err has type `IoError | JsonError`. Both if let and match compare variants directly. The last catch block value provides local recovery. A return exits the enclosing function.

### Proposed conversions with From and Into

An ordinary call to `foo(a: Class1)` with a convertible Class2 requires `foo(obj.into())`. To accept `foo(obj)`, declare `fn foo<T: Into<Class1>>(a: T)` and call `a.into()`. Treat From and Into as conversion constraints. Ordinary interfaces remain structural. A coincidental method name from or into never authorizes ? to transform errors.

```cau
impl From<SqlError> for ApiError {
    fn from(err: SqlError) -> ApiError {
        return ApiError.Database(err);
    }
}
```

The module defining ApiError declares the conversion, possibly from an external type. Allow one implementation per source and destination pair, public alongside the destination. Infer `SqlError: Into<ApiError>` without adding members to SqlError. The expected type determines the destination of `err.into()`. Supply context with `let api: ApiError = err.into();`. Identity conversions are automatic.

For each error alternative propagated by ?, first preserve errors the signature accepts. Otherwise require one direct infallible From conversion to an accepted type. Missing or ambiguous conversions require explicit catch. Link the original error as the cause. Local catch receives expression errors before outgoing conversion.

### Trace and cause

Traces record origins and propagation sites including .await? task boundaries. fail err retains the captured failure's trace and context and adds the propagation location. Even `catch err` without trace retains the association.

| Expression inside catch | Diagnostic |
| --- | --- |
| `fail err;` | Continue the captured trace. |
| `fail ProfileError.Missing;` | Start a trace here. |
| `fail ProfileError.Missing cause err;` | Start a trace here and link the captured failure with its context and trace. |

```ts
enum ProfileError { Missing, Unavailable, Corrupt }

fn openProfile(path: string) -> Profile ! ProfileError {
    let text = blocking.readText(path) catch err {
        if let IoError.NotFound = err {
            fail ProfileError.Missing cause err;
        }
        fail ProfileError.Unavailable cause err;
    };

    return decode<Profile>(text) catch err {
        fail ProfileError.Corrupt cause err;
    };
}
```

Callers handle ProfileError. A missing file reports ProfileError.Missing caused by IoError.NotFound. Debugging retains the cause without expanding openProfile's signature. The trace type, cause traversal API and context message syntax remain open.

### Program exit

Functions returning plain T must resolve recoverable errors. At top level, propagated errors print a location and diagnostic to stderr and exit with nonzero status.

panic aborts the process. Overflow policy remains open.

### Mandatory result handling

The compiler rejects discarded unhandled Result values. Store for match, recover with catch, propagate with ? or explicitly panic with !. Both suffixes unwrap success. On Err, ! preserves the original error and adds the call location. On Option, ! panics for None. Applying ! to an ordinary value fails compilation.

```ts
from "std/console" import { console };

console.log("Start")?;
console.log("Ready")!;
```

In a signature `T ! E` declares a recoverable failure. In an expression `operation()!` aborts on failure.

## Structs, methods and visibility

Named structs share identity on assignment. The current design uses
`struct` with `impl`. Classes and inheritance are deferred. See the
[working example](../examples/account.cau).

- Fields and methods are public by default. An explicit `public` is optional.
- Only an impl of the declaring type can read or write a private field,
  construct a literal containing private fields or access a private method.
  This includes access through another instance of the same type.
- `fn transfer(this, other: Self, amount: int)` takes an explicit receiver.
  `static fn open(...)` belongs to the type. `Self` names the enclosing type.
- `readonly` fixes the field after initialization, including inside methods.
  Nested objects retain their own field permissions.
- Anonymous structs use exact structural compatibility. Named types have
  distinct identities. Interface support remains a proposal.

## Tasks and generators

```ts
from "std/console" import { console };

async fn countdown(start: int) -> void ! IoError {
    let n = start;
    for n > 0 {
        console.log(n)?;
        sleep(1000).await;
        n -= 1;
    }
}

gen fn even(limit: int) -> int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i;
        }
    }
}
```

### Local and parallel execution

Calling `async fn` starts immediately on the calling thread until the first `.await` or completion. After suspension it resumes on the same thread. Local tasks cannot interleave between suspension points. Long computations without waits block the thread.

```ts
async fn greet() -> void ! IoError {
    console.log("A")?;
    sleep(1000).await;
    console.log("B")?;
}

let task = greet();
console.log("C")?;
task.await?;
```

Successful writes appear locally in order A, C, B. Even awaiting a resolved task should yield as in JavaScript.

Calling `parallel async fn` schedules the body on a worker pool from its first instruction. In a parallel greet, C could precede A. The compiler checks arguments, captures and results crossing threads. Bound methods carry their receiver. Reject ordinary mutable instances shared across threads. Transferable and synchronized types remain open.

The runtime reuses workers with task queues and dynamic work distribution. Local tasks stay on their origin thread. Consider a separate bounded pool for blocking library operations. Available workers determine actual parallelism.

### Awaiting results

Both task kinds share syntax. Consider diagnosing discarded fallible tasks.

```ts
parallel async fn analyze(path: string) -> Report ! ImageError {
    let image = loadImage(path).await?;
    return analyzePixels(image);
}

let (left, right) = (
    analyze("left.png"),
    analyze("right.png"),
).await?;
```

Awaiting a tuple preserves each result's type and position. On multiple failures wait for all and propagate the first error in input order. Try `all(tasks).await?` for homogeneous lists.

Write .await without parentheses. Await the task before handling its result. These lines are independent alternatives.

```ts
let text = fs.readText(path).await?;
let required = fs.readText(path).await!;
let fallback = fs.readText(path).await catch "";
let name = fs.readText(path).await?.trim();
```

The last line calls trim only on successful reads.

### Blocks, tasks and cancellation

Ordinary blocks scope variables. Within async functions .await suspends the current task. return inside if or for exits the enclosing function.

- `async { ... }` starts a one-shot local task. return supplies its result. `parallel async { ... }` uses the worker pool.
- `async fn() { ... }` creates a reusable anonymous function starting a new task per call.
- At every exit including ?, the compiler checks that all tasks were awaited, cancelled or transferred to another owner. Scope exit requires explicit child task management.

```ts
let remote = searchRemote(id);
if let Some(user) = searchCache(id) {
    remote.cancel().await?;
    return user;
}
return remote.await?;
```

cancel requests cooperative cancellation. Awaiting its result includes task termination. Cancellation takes effect at suspension points without panic or automatic rollback. Distinguish Cancelled and Completed(value) and propagate actual errors via ?.

```ts
scope nocancel {
    tx.commit().await?;
    return tx.receipt();
}
```

Handle pending cancellation before entering. Inside, postpone cancellation of the current task. Explicit return or fail takes precedence. On normal completion handle pending cancellation on leaving the outermost protected block. Unbounded waits can postpone cancellation indefinitely.

### Blocks with values

The final expression without a semicolon supplies the block value. Ordinary blocks preserve the return target, including assignments and scope nocancel. Anonymous functions and tasks create new targets.

```ts
fn describe(score: int) -> string {
    let label = {
        if score < 0 {
            return "Invalid";
        }
        "Score: {score}"
    };

    return "Result: {label}";
}
```

describe(-1) returns "Invalid" directly. describe(7) assigns "Score: 7" to label and returns "Result: Score: 7".

Explore early value exits via labeled blocks such as `let label = format: { break format "Invalid"; };`. Compile-time constant declarations remain open.

### Generators

For gen the return type describes each element. yield suspends and preserves state. A bare return exhausts the sequence. break closes the generator when traversal ends. async gen combines both mechanisms. Proposed traversal with propagation uses `for await? user in users(ids) { console.log(user.name)?; }`.

## Explicit JSON

```ts
from "std/json" import { parse, decode, encode };

struct User {
    name: string,
    avatar: Option<string>,
}

let name = "Ana";
let payload = json { "name": name, "avatar": null };
let text = encode(payload)?;
let data = parse(text)?;
let user = decode<User>(text)?;
```

Json has Null, Bool, Number, String, Array and Object variants. Object contains Map<string, Json>. The json literal permits null as Json.Null. Here payload.get("avatar") yields Some(Json.Null) and payload.get("email") yields None. decode validates structure and reports the invalid data path. Option accepts missing fields and null.

See [I/O](stdio.md) for presentation, [files and paths](fs.md) for std/fs and std/path, [libraries](libraries.md) for script tools, text, archives and synchronization, [networking](network.md) and [cryptography](crypto.md) for proposed APIs and [scripts](scripts.md) for exit status, std/process, std/env, std/os and std/assert.

## Numbers, collections and iterators

Integers, floats, conversions and bitwise operators work as described in the [README](../README.md#numbers). CastError and ParseError report conversions that fail. Tentative fixed precision and scale syntax `Decimal<10, 2>` means ten total digits including two fractional digits. Rounding and overflow rules remain open.

T[N] has exactly N elements. Proven valid indices yield T and proven invalid ones fail compilation. Other accesses yield Option<T>.

```ts
fn portAt(ports: u16[3], index: int) -> Option<u16> {
    let first = ports[0];
    let selected = ports[index]?;
    return Some(selected);
}
```

List<T> grows dynamically and T[] aliases List<T>. Every indexed list read returns Option<T>, even for literals and after length checks. Another reference might shorten the list during .await. The expression type stays stable even if the compiler optimizes bounds checks.

```ts
let fixed: int[2] = [10, 20];
let dynamic: int[] = [10, 20];
let a = fixed[0];    // int
let b = dynamic[0];  // Option<int>, Some(10)
let c = dynamic[9];  // Option<int>, None
```

std/collections candidates include List, LinkedList, Stack, Queue, Deque, PriorityQueue, Map, TreeMap, Set and TreeSet. TreeMap sorts keys and TreeSet sorts elements. Map preserves insertion order. See [collections](libraries.md#stdcollections) for lookup and equality requirements.

| Type | Operation | Result |
| --- | --- | --- |
| Iterator<T> | next() | Option<T> |
| AsyncIterator<T> | next().await | Option<T> |
| AsyncIterator<T, E> | next().await | Option<T> ! E |

In the last case for await? propagates Err, stops on None and delivers each Some payload to the loop body.

### Fixed array and dynamic list identity

```ts
let a: int[3] = [10, 20, 30];
let b = a;
b[0] = 99;
```

Assignment of T[N] and List<T> copies the container reference. Each variable retains its own binding. Here b has type int[3] and both variables see 99 at the first position.

```ts
b = [4, 5, 6];
console.log(a)?;  // [99, 20, 30]
console.log(b)?;  // [4, 5, 6]

let c = a.clone();
c[0] = 7;
console.log(a)?;  // [99, 20, 30]
console.log(c)?;  // [7, 20, 30]
```

clone() creates an independent container. Elements follow their type's assignment rules. Both collections retain references to the same nested structs.

### Shared references and field permissions

A struct parameter shares the caller's object. A named struct can restrict
writes to individual fields in a binding, parameter or return annotation.

```cau
fn rename(user: User { readonly id }, name: string) -> string {
  user.name = name;
  return user.name;
}
```

The restriction applies to this reference. Other aliases can still update
the id when its declaration permits writes. An inferred alias preserves
the restrictions. An explicit type can add restrictions. Passing the same
reference to a function taking an unrestricted User would restore write
access, so the compiler rejects it.

The compiler tracks writes through the receiver, local aliases and calls
to other methods. A method that hands its receiver to another function or
returns it needs the permissions it grants. The check also runs when a
method is stored. An unbound method checks its receiver at invocation.
These rules protect field replacement. Nested fields follow their own
declarations. See [shared.cau](../examples/shared.cau).

## Operator overloading

Proposed for the interfaces phase. A type implements an operator through a
standard interface, following the form of `impl From<...> for`.

```cau
impl Add<Vec2> for Vec2 {
  fn add(this, other: Vec2) -> Vec2 {
    return Vec2 { x: this.x + other.x, y: this.y + other.y };
  }
}
```

Candidates are `+ - * / %`, unary `-`, indexing, equality, ordering and the
integer operators `& | ^ ~ << >>`, where `^` is exclusive or. `&&`, `||`, `!`,
`?` and `=` control evaluation and cannot be overloaded.

## Generics and comptime

Angle bracket arguments are known at compile time. T represents a type and N: int represents an integer value. Both can be inferred from an argument type.

```ts
fn reversed<T, N: int>(values: T[N]) -> T[N] {
    let result = values.clone();
    for i in 0..N {
        result[i] = values[N - 1 - i];
    }
    return result;
}

let ports: u16[3] = [80, 443, 8080];
let result = reversed(ports);  // T = u16, N = 3
```

The example assumes proof that both indices are in bounds. For N equal to zero the loop is empty. Array contents may arrive at runtime. List<T> also has compile-time T and its length can change at runtime.

comptime forces compile-time block evaluation. Each execution of this declaration receives its own writable array.

```ts
let squares = comptime {
    let table: int[4] = [0, 0, 0, 0];
    for i in 0..4 {
        table[i] = i * i;
    }
    table
};
```

### Structural interfaces and generic constraints

Types satisfy interfaces by providing all required public members with compatible signatures. Extra members are allowed. An explicit interface declaration could request checking at definition time. Otherwise check compatibility at use sites requiring the interface.

```ts
interface Comparable<T> {
    fn compare(this, other: T) -> int;
}

struct Score {
    points: int,
}

impl Score {
    fn compare(this, other: Self) -> int {
        if this.points < other.points {
            return -1;
        }
        if this.points > other.points {
            return 1;
        }
        return 0;
    }
}

fn smaller<T: Comparable<T>>(a: T, b: T) -> T {
    if a.compare(b) < 0 {
        return a;
    }
    return b;
}

let low = smaller(Score { points: 8 }, Score { points: 3 });  // Score with 3 points
```

Parameter permissions belong to the contract. Implementations must preserve the field restrictions promised by the interface.

### Collection views

Slice<T> represents a fixed-length region of an array or list. It shares elements and uses zero-based indices. mut Slice<T> allows writing view positions. Views cannot add or remove positions.

```ts
let a: int[4] = [10, 20, 30, 40];
let middle: Slice<int> = a[1..3]!;
middle[0] = 99;
console.log(a)?;  // [10, 99, 30, 40]
```

Decide how list resizing affects active views and when a compile-time range proof allows omitting !.

## Equality and identity

== compares arrays and lists by length and ordered elements, structs by fields and enums by variant and payload. Each component follows its own type rules. Classes use identity unless they define custom equality. Its signature and cycle handling remain open.

is checks whether two references point to the same object.

```ts
let a = [1, 2];
let b = a;
let c = a.clone();

console.log(a == c)?;  // true
console.log(a is b)?;  // true
console.log(a is c)?;  // false
```

## Named arguments

Under review. Labels identify signature parameters. Evaluate arguments in written order with positional arguments first. Supply each required parameter exactly once.

```ts
fn describe(age: int, text: string) -> string {
    return "{text}: {age}";
}

let some = describe(age: 100, text: "some");
let other = describe(text: "some", age: 100);
let mixed = describe(100, text: "some");
```

Decide how labels survive passing functions as values and structural interface checks.

## Resources with using

Successful initialization registers cleanup with using. Resources stay open across .await. At block exit including return, fail, ?, break, continue and cooperative cancellation, close resources in reverse acquisition order. Each iteration has its own block.

```ts
from "std/net" import { TcpListener };
from "std/http" import { http };

using server = TcpListener.bind("127.0.0.1", port: 8080).await?;
for await? client in server.incoming() {
    http.serveConnection(client, handle).await?;
}
```

Here using closes the listener and serveConnection handles each client. User resource contracts, fallible or async cleanup and explicit responsibility transfer through move remain open.

Braces delimit resource lifetime. The following block is equivalent to declaring the resource at the beginning of an ordinary block.

```cau
using tx = db.begin()? {
    saveOrder(tx, order)?;
    tx.commit()?;
}
```

An inner return exits the function. Proposed `using async` awaits cleanup before continuing.

## Prefixed literals

Attach the prefix directly to a double quote or backtick as in `foo"..."` or a foo-prefixed backtick literal. Backticks allow multiline text with or without prefixes. For text starting with a newline and a closing delimiter on its own line, strip boundary newlines and remove the closing indentation from each nonempty line. Insufficient indentation triggers a diagnostic. The prefix determines the produced type.

```ts
from "regex" import { re };
from "caux/sql" import { sql };

let route = re"^/users/([0-9]{2,4})$";
let id = 42;
let query = sql`
    SELECT name
    FROM users
    WHERE id = {id}
    `;
```

External package proposal. Each prefix declares interpolation support. In re, braces belong to the pattern. In sql, pass text fragments and expressions separately so packages can bind query parameters. Static text admits compile-time analysis while id can arrive at runtime.

Define prefix declarations, escapes, indentation and leading and trailing newline handling for multiline forms.

## Variadic arguments

Initially allow one final variadic parameter. Within the function, `...values: int` provides a read-only Slice<int>. At a call site, ... expands array or list elements into separate arguments.

```ts
fn sum(...values: int) -> int {
    let total = 0;
    for value in values {
        total += value;
    }
    return total;
}

let numbers: int[] = [10, 20, 30];
let a = sum(10, 20, 30);
let b = sum(...numbers);
let c = sum();  // 0
```

Try common interfaces for mixed types such as Display for console or SqlParam for queries. Each argument must satisfy the interface. Representation of interface slices and interaction between named arguments and expansion remain open.

### Future extension for variadic generics

Reserve `<...T>` for functions preserving each position's type, especially when return types depend on the input type sequence.

```ts
fn pack<...T>(...values: T) -> (...T) {
    return values;
}

let row = pack("Ana", 42, true);  // (string, int, bool)
let copy = pack(...row);
```

Tuple expansion preserves types in order. Dynamic lists lack the compile-time arity this signature requires. Explore joint waiting for tasks with heterogeneous results. Tuple waits already have dedicated syntax.

## Anonymous function captures

Anonymous functions implicitly capture used outer variables with read permission. They read current values at invocation. Bracketed capture lists override specific variables while others retain the implicit rule.

```ts
let count = 0;
let read = () => count;
let initial = [move count]() => count;

count = 10;
console.log(read())?;     // 10
console.log(initial())?;  // 0

let names: string[] = ["Ana"];
let next = [move names, mut count]() => {
    count += 1;
    return names[0];
};

let first = next();       // Some("Ana")
console.log(read())?;     // 11
```

- mut permits writing a shared variable. Other readers observe changes.
- move captures at creation. It copies an int and transfers a mutable list, rejecting later use of the original reference. Reject transfers if live aliases compromise exclusivity.
- Passing a function to parallel async also checks captures. mut alone provides no cross-thread synchronization.

Combining transfer and writing on one capture and checking nested reference exclusivity remain open.
