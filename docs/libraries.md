# Standard library and external script packages

These independent snippets explore pending contracts. Error names and syntax extensions are tentative. See the [language draft](language.md) for current rules.

## External cli package

[std/process](scripts.md) exposes process.args. cli parses arguments, generates help and publishes a command description. Scripts can read process.args directly without dependencies.

```ts
from "cli" import { cli };
from "std/console" import { console };

@cli.command(name: "serve", description: "Start the server")
struct Args {
    @cli.option(short: "p", help: "Listening port")
    port: u16 = 8080,
    verbose: bool = false,
    config: Option<string>,
}

let parsed = cli.parse<Args>()?;
let args = parsed catch {
    console.log(cli.help<Args>())?;
    return 0;
};
console.log(args.port)?;
```

Try parse<Args>() returning Option<Args> ! CliError. The first ? propagates invalid arguments. None requests help and the script chooses the destination. parse<Args>(argv) accepts explicit test arguments. A standalone -- ends options. Positional arguments and subcommands require an additional schema.

| Arguments | Expected result |
| --- | --- |
| No arguments | Port 8080, verbose false, config absent |
| --port 3000 --verbose | Port 3000, verbose true |
| --port 70000 | Range error naming --port and u16 |
| --port 0 --port 80 | Duplicate scalar option error |
| --help | Ok(None) |

Typed parsing needs field, type and default inspection plus struct construction. Start with an explicit schema if compile-time reflection waits. Share this capability with std/json.

### Metadata and extensions

cli.describe<Args>() inspects names, types, defaults and attributes at compile time. Parsing, help and extensions share the schema. @cli.command describes a command. Optional @cli.option customizes options such as -p and --port for one field. @cli.positional marks a positional argument. These attributes preserve the constructor signature.

Try a separate completion generator package. Documentation generators can consume the same description.

```ts
from "completion" import { completion };

let command = cli.describe<Args>();
let script = completion.generate(command, shell: "zsh")?;
```

The example assumes the previous script's imports and Args. Generate the script text separately from activating it in the shell.

### Integration with validate

The external validate package can transform constructors at compile time. Here Args.new returns Args ! ValidationError and validates at construction.

```ts
from "caux/validate" import { validate };
from "cli" import { cli };

@cli.command(name: "serve")
@validate
struct Args {
    @cli.option(short: "p")
    @validate.range(min: 1024, max: 65535)
    port: u16 = 8080,
}

let parsed = cli.parse<Args>()?;
```

For this Args, parse would return `Option<Args> ! (CliError | ValidationError)`. --port 70000 fails u16 conversion. --port 80 fails Args.new validation. --help returns Ok(None) before construction. Generic inference of constructor errors remains open.

## caux/validate and custom types

Proposed nominal syntax needs differentiation from aliases. ProductId and UserId would be incompatible even though both represent integers.

```cau
from "caux/validate" import { validate };

type ProductId = int;
type UserId = int;

@validate(min: 0)
type Stock = int;

@validate
struct Product {
    id: ProductId,
    @validate.minLength(1)
    name: string,
    stock: Stock,
}
```

The decorator transforms the constructor at compile time. At runtime `Stock.new(-5)` fails with ValidationError. Product.new checks the name and cross-field rules. Fields governed by these rules are read-only and require a validated copy for changes. Mutable access allows `product.stock = Stock.new(8)?;` because Stock enforces its own constraint.

## std/test

```ts
from "std/test" import { test };
from "std/assert" import { assert };
from "cli" import { cli, CliError };

struct Args { port: u16 = 8080 }

fn checkPort() -> void ! CliError {
    let parsed = cli.parse<Args>(["--port", "3000"])?;
    if let Some(args) = parsed {
        assert(args.port == 3000);
        return;
    }
    assert(false);
}

test("Explicit port", checkPort);
```

Try test(name, callback) and test.asyncCase(name, callback). The latter awaits the returned task. Both accept infallible functions and typed errors. A propagated error fails the case with its trace. The runner prints a summary and exits with nonzero status on failure.

Initially cauce test discovers *.test.cau files. One process per file registers functions once, though a panic interrupts remaining cases in that file. Explore one process per case with compile-time identification. Avoid repeated top-level effects by restricting registration or separating initialization from discovery. This affects module design.

Test three cases in order. Propagate an error, panic, then write a marker. Check whether the report distinguishes failure, abort and pending cases.

## std/log

```ts
from "std/log" import { log };

log.info("Server started", json { "port": 8080 })?;
log.warn("Retry", json { "attempt": 2 })?;
```

Try debug, info, warn and error in increasing severity. Each returns void ! IoError. log writes text to stderr. Independent instances avoid mutable global configuration across tests.

```ts
from "std/log" import { Logger, Level, Format };
from "std/io" import { stderr };

let audit = Logger.new(stderr, level: Level.Warn, format: Format.Json);
audit.info("Start")?;
audit.warn("Retry", json { "attempt": 2 })?;
```

The first message gets filtered and the second emits one JSON line. Group user data under fields to protect level and message. Test concurrent writes for intact lines. Define a sensitive field policy alongside [std/crypto](crypto.md).

## std/encoding

```ts
from "std/encoding" import { hex, base64, base64url };
from "std/bytes" import { bytes };

let data = bytes.utf8("Ana");
let encoded = hex.encode(data);          // "416e61"
let restored = hex.decode(encoded)?;     // [65, 110, 97]
let text = base64.encode(data);          // "QW5h"
let token = base64url.encode(data);
```

| Operation | Proposed return |
| --- | --- |
| encode(data: Slice<u8>) | string |
| decode(text: string) | u8[] ! EncodingError |

Accept arrays and lists via read views. Try strict decoding with zero-based byte offsets. Hex accepts both cases and emits lowercase. Base64 requires padding where applicable. Base64 URL omits padding. Reject internal spaces. std/bytes validates UTF-8 when converting results to text.

| Input | Operation | Result |
| --- | --- | --- |
| "41ff" | hex.decode | [65, 255] |
| "4g" | hex.decode | Error at byte 1 |
| "QQ==" | base64.decode | [65] |
| "QQ" | base64url.decode | [65] |
| "" | Any decode | Empty list |

## std/string

```ts
from "std/console" import { console };

let text = "👩‍💻";
for part in text.graphemes() {
    console.log(part)?;
}
```

Try length for grapheme count and byteLength for UTF-8 size. Segmentation may scan the whole string. Prefer text.graphemeAt(i) returning Option<string> and defer text[i]. Basic operations could be string methods. Reserve std/string for normalization and specialized operations.

| Iteration | Item type | Steps in example |
| --- | --- | --- |
| text.graphemes() | string | 1 |
| text.scalars() | u32 | 3 |
| text.bytes() | u8 | 11 |

Try exact sequence equality. Normalize both strings to NFC explicitly for equivalent representations. Compare precomposed é with e followed by a combining accent. Test split as Iterator<string> preserving empty parts including the final item of "a,b,". Decide whether empty separators are valid.

## std/regex

Use [prefixed re literals](language.md#prefixed-literals) for fixed patterns. Regex.compile accepts runtime patterns.

```ts
from "std/console" import { console };
from "std/regex" import { Regex };

let route = Regex.compile("^/users/([0-9]+)$")?;
if let Some(hit) = route.find("/users/42") {
    let id = hit.group(1)!;
    console.log(id)?;
}
```

| Operation | Proposed return |
| --- | --- |
| Regex.compile(pattern) | Regex ! RegexError |
| route.find(text) | Option<Match> |
| route.findAll(text) | Iterator<Match> |
| hit.group(index) | Option<string> |
| route.replaceAll(text, replacement) | string |

byteStart and byteEnd are UTF-8 byte offsets with an exclusive end. hit.text returns the match. A Unicode scalar match may cover part of a grapheme. After an empty match advance one scalar and allow one final empty match. Test the empty pattern on "é" at offsets 0 and 2.

find assumes compilation resolves engine errors. Engines with search budgets need a signature propagating exhaustion. Consider an external std/regex package if the engine complicates C executable distribution.

## std/math and std/random

```ts
from "std/assert" import { assert };
from "std/math" import { math };
from "std/random" import { Random };

let distance = math.hypot(3.0, 4.0);  // 5.0
let a = Random.seeded(42);
let b = Random.seeded(42);
let first = a.int(1..=6)?;
let second = b.int(1..=6)?;
assert(first == second);
```

| Operation | Proposed behavior |
| --- | --- |
| math.abs(i64) | i64 ! MathError. The minimum i64 yields Overflow. |
| math.sqrt(f64) | f64 ! MathError. Negative arguments yield Domain. |
| math.hypot(f64, f64) | f64. Test with tolerance. |
| math.clamp(value, low, high) | Fail if low exceeds high. |
| rng.int(1..6) | int ! RangeError from 1 through 5. |
| rng.int(1..=6) | int ! RangeError from 1 through 6. |

Test that an empty range fails without consuming state. Each Random keeps an independent sequence. Guarantee reproducibility for identical versions and calls. Explore explicitly versioned algorithms for long-lived simulations. Use [std/crypto](crypto.md) for tokens.

## std/archive

```ts
from "std/archive" import { ZipReader };
from "std/console" import { console };

using archive = ZipReader.open("build.zip").await?;
for await? entry in archive.entries() {
    console.log(entry.name)?;
}
```

Separate stable metadata from sequential content. Entries retain names and declared sizes after advancement. For TAR read content before advancing. For ZIP allow reopening by entry ID while the archive stays open. Duplicate names may identify distinct entries.

Try entry.copyTo(writer, maxBytes: limit).await? with AsyncWriter from [std/io](network.md). Count actual decompressed bytes and stop before writing excess data. Destinations may receive partial data.

Defer disk extraction. First test absolute paths, .. escapes, links, existing targets, total output limits and entry counts. Consider external ZIP and TAR packages using standard readers and writers to limit runtime size.

## std/sync

```ts
from "std/console" import { console };
from "std/sync" import { Channel };

let (sender, receiver) = Channel<int>.new(capacity: 2);
sender.send(10).await?;
sender.send(20).await?;
sender.close();

for await value in receiver {
    console.log(value)?;
}
```

Try one sender and one receiver.

| Operation | Contract |
| --- | --- |
| sender.send(value).await | void ! SendError if closed before acceptance |
| receiver.next().await | Option<T> in acceptance order |
| sender.close() | End sends and allow draining |
| receiver.close() | Wake blocked senders with an error |

Acceptance occurs at enqueue or direct delivery. Earlier cancellation withdraws the waiter. Later task cancellation preserves delivery. Test blocking by starting a third send on a full queue and consuming one item before awaiting the third task. Start with int to isolate thread transfer rules. Decide whether zero capacity is valid.

For Mutex<T> try a synchronous section forbidding .await and escaping mutable references. For Semaphore try a permit managed by using.

```ts
using permit = slots.acquire().await?;
return fetchUser(id).await?;
```

A semaphore limits concurrent entrants. A bounded channel limits queued messages. Servers may use both limits.

## Design integration tests

1. Validate arguments in a script and a test with explicit argv. Compare diagnostics with generated help.
2. Read Unicode ZIP names, filter with regex and write JSON events to stderr while keeping stdout reports separate.
3. Repeat a seeded simulation across tasks with an independent generator per task to preserve results across schedules.
4. Cancel a consumer with a full channel and verify producer completion and semaphore permit recovery.

## std/collections

### Map and TreeMap

Map<K, V> iterates in insertion order. TreeMap<K, V> iterates by ascending key. Lookup returns Option<V>. Assignment inserts or replaces. Test that replacement preserves position while removal and reinsertion move a Map entry to the end.

```ts
from "std/collections" import { Map };
from "std/console" import { console };

let counts = Map<string, int>.new();
for word in ["water", "air", "water"] {
    let count = counts[word] catch 0;
    counts[word] = count + 1;
}

for (word, count) in counts {
    console.log("{word}: {count}")?;
}
```

Map yields water with 2 then air with 1. TreeMap starts with air. Try `counts.update(word, current => (current catch 0) + 1)` for one lookup. The callback accepts Option<V> and returns V. Decide how to prevent mutation during callbacks and iteration.

### Keys and unique elements

Key equality and hash must stay stable during storage. Start with integers, bool, string and recursively eligible tuples, structs and enums. Copying a struct containing a list shares the reference, so reject it as a key. TreeMap and TreeSet additionally require total ordering consistent with equality. Floats and NaN remain pending.

### Set and TreeSet proposal

```ts
from "std/collections" import { Set };
from "std/console" import { console };

let seen = Set<string>.new();
for word in ["water", "air", "water"] {
    if seen.add(word) {
        console.log(word)?;
    }
}
```

Try add(value) returning bool for successful insertion. The example prints water and air once each. Try boolean contains and remove. Set would preserve insertion order and TreeSet would sort elements. Explore IdentityMap for associating data with an instance using is despite field changes.

### AtomicMap<K, V> in std/sync

AtomicMap synchronizes a shared map across threads. Individual reads and writes are atomic. Use update for a single read-modify-write operation.

```ts
from "std/sync" import { AtomicMap };

let counts = AtomicMap<string, int>.new();
counts.update("visits", current => (current catch 0) + 1);
```

Two completed updates on an absent key leave 2. Separate reads and assignments can lose increments. Callbacks must run without .await. Decide reentry rules, key and value transfer constraints and a numeric increment shortcut.

## caux/sql and caux/sqlite

Optional official packages. caux/sql defines the sql literal and shared contracts. caux/sqlite provides synchronous Database operations. The example uses an async driver.

Generate one<T> and all<T> decoders with comptime. Check each column by name, type and range before calling field and row constructors. For Product, text stock yields SqlError.Decode and a negative integer yields ValidationError. Report row and field. catch receives `SqlError | ValidationError` when construction can fail validation.

```cau
let order = db.transaction(async (tx) => {
    let created = saveOrder(tx, cart).await?;

    tx.savepoint(async (sp) => {
        applyCoupon(sp, created.id, coupon).await?;
    }).await catch err {
        if err.kind == CouponError.Expired {
            return created;
        }
        fail err;
    };

    return created;
}).await?;
```

- transaction commits on success including false and delivers the value after commit. Errors and cancellation before commit initiate rollback.
- savepoint returns the callback value on release. Changes remain subject to the outer transaction. On failure the driver rolls back to the savepoint and releases it before returning a recoverable error. Cleanup failure invalidates the transaction and prevents commit.
- Here an expired coupon allows committing the order without a discount. Other propagated errors roll back the order too.
- Manual control with `using tx = db.begin()?;` requires `tx.commit()?;`. Closing rolls back an open transaction. A lost response with uncertain outcome yields CommitUnknown to avoid assuming rollback.
