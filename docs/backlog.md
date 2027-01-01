# Backlog

> **Nothing here exists yet.** These are ideas, and their names and syntax can change. For what Peak does
> today, read `libs/std`, `examples` and `tests`.

Remove an entry when it is done.

## Goal

Peak has to serve for whole projects, not only for scripts. These are the
projects that decide what the language and its libraries need:

- **A backend**: HTTP server, routes, database, configuration, logs and tests.
- **A frontend**: Peak in the browser through wasm, with access to the page and
  types shared with the backend.
- **A desktop program**: a window with graphics, keyboard and mouse.
- **Larger integrations**: C libraries, services of others and packages that
  people publish.

Build a small real one of each when its pieces exist, and keep it in examples.

## Next

In this order:

1. **Rules for values**, as the body of a request. See [Validation](#validation).
2. **Tools**: debugger, profiler and coverage.
3. **C libraries of others**. See [Native code](#native-code).
4. **Output**: wasm and a single binary.
   `peak` is divided so that the binary of a program only has the pieces that it uses: TLS alone is half of
   `peak`.

The notes grow with the language: several threads (they need `SharedMap` and `Broadcast`), a
database and HTTPS.

Tasks and threads, when a real case needs them:

- `shield(task)`, which delays a cancellation until that task ends.
- The error of a rejected promise that nobody awaits points to `std/task`, and not to the program.
- `process.exit(status)`, which leaves without waiting for the other tasks. Today `return 2;` in the main code
  waits for them. The idea is that it closes each `using` first.
- A warning for a `Promise.forever()` that does not leave its function and that nobody resolves or rejects. In a
  map or in another function nobody can know it.
- A warning for a `let` with something to close. It would be wrong in a function that opens a value and
  returns it, so it needs a way to know that.
- Generators: `stdin.lines()`, and `map`, `filter` and `take` for any iterator.
- `Broadcast`, whose values go to every receiver, as in a chat. `feed.peak` of the notes does it in
  one event loop. `select`, to wait for several channels.
  `RwLock`, for many long reads at once. A pool of workers.
- An API that two event loops share: an interface with the calls that one promises to answer and the other can
  make, with their types, over channels. To see if the same one works between a server and its client.
- `move` to another event loop, which has to prove that nobody else has the value or what it contains.
- `parallel async gen fn`, whose values would move to whoever asks for them. To decide: how many it
  prepares before they are asked for.

Compiler: calls and lists are about 8% slower than in the old C, and `peak test` 40%.

The checker stops a statement at its first error, so `f(a, b)` with both names
wrong needs two passes. A wrong struct, enum, alias or impl header hides the errors of the
functions until it is fixed.

Later, for the LSP:

- The buttons that run a test in Zed need `peak` in the PATH. There is no `peak` installed
  by default: decide how to install it, such as `make install`.
- In Zed, only the errors, the colors and the buttons were seen on the screen. Try completion,
  rename and running a test by hand.
- Go to a definition in a standard module, whose file only exists inside `peak`.
- Go to the type of a variable. Quick fixes for "Did you mean" and missing imports.
- Types shown in the line, as in `let x: int`.
- Warnings for other unused names: imports, parameters, private functions and the variables of `for` and `match`.
- Completion: names that are not imported yet, adding the import; the packages of `peak.toml`
  in the path of an import; `.await`; types inside an unfinished `(a, b)`; and the fields of
  a literal whose name is written last, as in `| { x: 1 }`.
- A parameter of an interface cannot be renamed if a test reads it from the calls of a mock.
- The fields of anonymous structs have no definition and cannot be renamed. Neither can
  a variable that several patterns of one arm declare.
- `libs/std/log` and other modules with native functions show an error when they are open,
  because only `import` treats them as standard. Uses of a file in `libs/std` do not
  include the programs that import it.

Later, for the documentation:

- `peak doc` makes pages from the comments, and `peak test` runs each `@example`. Today only
  a review by hand says that the examples of `libs/std` compile.
- An editor writes the `@param` of a function after `/**`, and offers the tags after `@`.
- `{@link name}` goes to the declaration. Today it is only shown as code.
- Warnings: a way to make them fail in CI, such as `peak check --strict`, and to hide one.
- Texts for the words of the language, such as `match`, and for the basic types.
- To fix: `libs/std/given/index.peak` only has documentation, but Peak compiles it as a
  program. `peak`, `peak check` and the editor show four false `C229` errors, such as
  "Duplicate type 'string'". One idea is a file that only declares, `index.d.peak`, like
  the `.d.ts` of TypeScript: the editor shows only errors of syntax, and running it says
  that it cannot run. It could also describe libraries in C or Rust. Look for a better way
  before choosing.

## Logo and mascot

A capybara with an orange on its head, which is also a P. The editable file is
`design/logo.figcraft`, and the final ones are in `design/svg`. In a file icon the
fruit says what the file is. Left:

- Poses: asleep, happy when the tests pass, and with the orange on the floor when one fails.
- Use the capybara in the pages of `peak doc` and as the icon of the extension of Zed.

## Language

- More forms for `macro`, which today only reads data: text, as in ``#sql`select * from users where id = ${id}` ``,
  and tags, as in `#html <li>{user.name}</li>`. The library decides what to do with each value.
- Constants as the values of an arm of `match`.
- Operators `& | ^ ~ << >>` for types of the program.
- `Equal`, `Hash` and `Display` with a `derive for`, in the prelude, which loads after the other files.
- Default values in the fields of a struct.
- A type parameter in a call, as in `T[].decode(data)`.
- `string.from_bytes([0])` says that 0 is not UTF-8. It is, but a text of Peak cannot have it.
- `return f();` when `f` gives the same Result. Today it needs `return f()?;`.
- A way to stop the program with a message, for wrong uses of a library.
- `Into`.
- `catch err, trace` and the original cause of an error.
- A default value that uses the previous parameters.
- Lists that mix types through an interface.
- `min` and `max` for `int`: `std/math` only has them for `float`.
- An anonymous function that calls itself, and generic functions as values.
- `void` inferred as a type argument.
- An empty list inside a list of lists takes the type of the others.
- A value that contains itself stops the program when it is compared.
- `comptime { }`: a value that is made while compiling, such as a table.
- Types that do not mix, so that a `UserId` is not a `ProductId`. Today an alias is the same type.
- Integers as type parameters, as in `fn reversed<T, N: int>(values: T[N]) -> T[N]`.
- `Slice<T>`: a view of a list that shares its elements. To decide: what happens when the list changes size.
- Variadics: a last parameter `...values: int`, and `f(...list)`.
- `a is b`: whether they are the same object. `==` compares what they contain.
- Blocks with a label that give a value before their end. Today only loops have labels.
- `Decimal`, for money. To decide: rounding and overflow.
- Classes and inheritance are left out on purpose: `struct`, `impl` and interfaces are the design.
- A file whose exported impls reach the whole package, declared in `peak.toml` as `global = "./src/global.peak"`.
  It only brings methods. What that file imports cannot use them, because it would be a cycle. Without it, each
  file writes `import "./text.peak";`. Wait for a project where that is a real problem.

## Publish packages

Waits until there is a registry of Peak. Until then a tag of GitHub publishes a
package, and nothing else is needed: `git tag v1.2.0 && git push origin v1.2.0`.

- With a registry, `peak publish` uploads the files of a version, which can
  never change, and `router = "3.4.0"` becomes a valid source.
- It needs a server, accounts, owners of the names and a place for the files.
- Before that, `peak publish --check` could find what breaks a package for
  others: `path:`, `workspace:` or `catalog:` in its dependencies, links, and a
  version that is not the one of the tag.
- Several packages of one repository.

Packages, besides publishing:

- Other Git servers, and files by HTTPS with their digest. Today only GitHub.
- Registries of a company, with a name.
- `[exports]` for public paths inside a package. Today only `src/lib.peak` is public.
- `import "reports" as reports;` for everything that a module exports.
- Settings of the user, which a `peak.toml` can change, and programs installed as tools.
- An import while the program runs, `import("reports").await?`, only of declared dependencies.
- Dependencies written inside a script that has no package.
- A mode without network that checks `vendor` or the cache and fails if something is missing.

## Files of other types

An idea for after packages. The compiler reads the file, checks it and puts it
in the program, so the `.peakc` does not need it.

```peak
from "./rank.sql" import { text as rank };
from "./data.json" import { data };
from "./logo.png" import { bytes as logo };
from "./users.sql" import { find_user };       // What the package decides.

let table = comptime { fs.read_text("./data.csv")! };
```

- The imported name says the form, so no `?type=text` is needed. A path can have
  a `?` in it.
- `text` and `bytes` work with any file, and `data` with the formats of `std`.
- A package gives the types of others. The `peak.toml` says which one, as in
  `[loaders]` with `".sql" = "extra/sql"`. The editor gets the types from it.
- `comptime` is for what a loader does not cover. It can only read files of its
  package, and the result does not depend on the machine.
- A loader runs code of a package while compiling. It needs limits and a cache
  that knows which files it read.

## Files inside the program

An idea for after packages, like a `.jar` of Java. `peak build` puts a folder
in the `.peakc`, and later in the single binary, so one file has everything.

```toml
[assets]
public = "./public"
```

```peak
from "std/assets" import { assets };

let page = assets.text("public/index.html")!;
for name in assets.list("public") { }
```

- The same code works as a script, which reads the folder, and as a `.peakc`, which
  reads its own copy. The files are read only.
- `from "./logo.png" import { bytes }` is for one known file. This is for many,
  or for a name that the program knows when it runs, as in a web server.
- The `.peakc` gets a section with the names, sizes and SHA-256, and then the
  content. A file is read only when the program asks for it. A zip would need
  its own reader, so compress each file later if the size matters.
- Each package sees only its own files.
- Never include hidden files, such as `.env`, unless the list names them.

## Libraries

- `std/fs`: read and write the same file at a position; write to another file and then rename it, so that
  nobody sees half of it; watch a folder; permissions and links.
- `std/process`: end a program with SIGTERM, which lets it close, and
  keep the output of one that `spawn` started.
- `std/csv`: read a big file row by row, with `fs`.
- `Data.Raw` for `Query` of `std/url`, the environment and the arguments of a
  program, so that `decode` works with them.
- `std/encoding`: about 0.3 seconds for each MB. Move it to Rust if a program needs more.
- `std/json`: tuples, arrays such as `int[3]` and `u64`.
- `std/collections`: `PriorityQueue`, `TreeMap`, `TreeSet`, grouping, chunks and unique elements.
  Move the search of Map to Rust if about 1 microsecond is too slow.
- Move `std/console` and `std/io` from the compiler to `libs/std`, with `fs`.
- `std/toml`: change a file and keep its comments, for `peak add`.
- `stdin.read_line()` does not check that the input is UTF-8.
- `std/log`: a way to hide secrets.
- `stdout.write` without a line break, `flush`, and
  whether the output is a terminal.
- `std/os`: the system, the processor, and the folders for settings, data, cache and temporary files.
- Text: graphemes, and normalization (NFC). `std/regex`.
- `std/crypto`, over a library that others maintain: secure random bytes, hashes of passwords (Argon2id),
  and encryption where the library makes the nonces.
- `std/hash`: CRC32 and SHA-256, which is already in `crates/project`. MessagePack over `std/data`.
- Left to packages of others: base58 and base85.

### Where a library goes

- `std/` has the version of Peak. A library goes there only if it needs the system or the machine, if many
  libraries share its types, or if most programs use it and its format does not change.
- `extra/` has the official packages, each one with its own version: `router`, `ws`, `validate`, `cli`,
  `sql`, `sqlite`, `postgres`, `archive`, `yaml`, `web`, `ui`, `window`, `canvas` and `audio`.
- The others come from GitHub.

Agreed for some of them:

- Install one package of a repository that has several, such as `extra/router` from the one of Peak. Today only
  a path can name it.
- `extra/router`: files of a folder, cookies and sessions (they need `std/crypto`), and a description of the
  routes for OpenAPI.
- `extra/router`: how the body is read as a middleware that a program can change, such as `json_parser(limit, ...)`,
  which reads it before the route, and `json_parser_lazy(...)`, which waits until the route asks for it. Today
  `c.json<T>()` is always the second one, with fixed options.
- `extra/validate`: see [Validation](#validation).
- `extra/cli`: a struct describes the arguments, and gives the parser and the help.
- `extra/sql`: the values of a query never join its text. A transaction commits at the end of its `using`
  and goes back if there is an error.
- `extra/archive`: zip and tar. The limit counts the bytes that come out, and no path leaves the folder.

## Validation

To design with examples first. What a program does without it is in `tests/language/validation.test.peak`: a type of
its own with an `impl Decode` checks itself, and `@derive(Decode)` says the path of what is wrong.

What is missing:

- A short way to say a rule: the length of a text, the limits of a number, an email or an address, how many elements.
  Today each one is a type and an `impl`.
- Every problem at once, as a form needs them. `Decode` stops at the first one.
- Rules between fields, such as `start < end`. `@derive(Decode)` has no place for them.
- The same rules when the program makes the value, and not only when it reads it.
- The same rules for `c.json`, `c.param` and `c.query` of the router. They read with two interfaces, `Decode` and
  `FromParam`, so a type for both writes its rule twice.
- An answer that a program can read: `{ path, message }` for each problem, and perhaps 422. Today it is a text with 400.
- Whether a field that the type does not have is an error.

Agreed with the owner:

- `Check` is an interface, and `@derive(Check)` runs the rules of `@check(...)`, which are functions of the program that
  fail with a reason: `@check(length(1, 50)) name: string`.
- `c.json<T: Decode + Check>` checks, and `c.unchecked_json<T: Decode>` does not. `Decode` never runs a rule, because
  the old data of a program could not be read after a rule changes.
- A rule is a `readonly fn(T) -> void ! Reason`. Several ones go in several `@check`, and `@check_all` goes before the
  type, for the rules between fields.
- The error has every problem and knows nothing of HTTP. Each problem has its path, its `Reason` with the data of the
  rule, and a text and an `id` that the program can give. Its `code`, such as `length`, comes from the reason, so nobody
  can change it. It never has the value that failed, which could be a password.
- The answer is a 422 with `path`, `code`, `id`, `params` and `message`. Wrong types are still a 400, with the same form.
- `default impl From<CheckError> for HttpError` in the library, which only the program itself can replace with its own.

## Decorators

`derive for` and `decorator` exist: see `tests/language/derive.test.peak`. What is next, in this order:

- `@derive(Fields)`, which gives the fields of a type with their decorators, for a program that does not need the values.
- The editor offers the decorators after `@`, and every interface with a `derive for` in `@derive(`.
- Later, if a real program needs it: decorators for parameters and functions. They never change a type or a function.

## Network

- TLS: HTTP/2, which a client and a server agree on while they negotiate, certificates that the program asks
  Let's Encrypt for, and certificates of the client.
- The HTTP client: gzip, cookies, the proxy of the system and files in a form.
- `extra/ws`, WebSocket, over `Response.upgrade`. Its limit counts a whole message, with all its parts.
- `Response` for a file, with its `content-type` and ranges. Cookies, gzip and HTTP/2.
- UDP and Unix sockets.
- Speed, for short answers and 64 connections: 40,000 per second with one thread, 115,000 with 4 and
  145,000 with 8. Node gives 100,000. Each read waits for the thread of the network and wakes the loop.
  An `u8[]` takes 16 times its bytes.

## Native code

- `native fn` for a library written for Peak, with a header that the C compiler checks, and `extern fn` for a
  function of C that already exists.
- A resource of C closes with `using`. While it closes, it refuses new work and waits for what is in course.
- First: functions that do not wait, numbers of a fixed size, bool, string, bytes and errors with a type.

## Tests

- `describe.skip`, `describe.only`, `after { }`, code that runs once per file.
- `--watch`, snapshots, and a clock and random numbers that a test decides.
- The order of the calls to several methods of a mock.

## Tools and speed

- `peak install` downloads one package after another. Do it at the same time.
- Clean the cache of old packages.
- `peak fmt` moves a long text with the code around it.
- `peak fmt --write`, which changes the files.
- A record made of thousands of others that crossed one by one costs, in each call to a
  parallel function, as much as a copy, because each thread notes all its regions. Join the small
  regions, or note them when something reads them.
- `parallel` anonymous functions, which would say what they copy.
- The prelude adds about 0.3 ms to each start since `string.from_bytes`. Keep its
  bytecode too.
- Programs that import `std/json` take about 8 ms, because each run compiles
  the library again. Keep its bytecode.
- Rename in the editor a variable that `User { name }` uses. It should write `name: other`. Today it
  refuses.
- A type converts to itself with `From`, for a generic `E: From<Other>`. Today the type writes that `impl`.
