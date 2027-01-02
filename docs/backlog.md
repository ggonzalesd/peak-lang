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
2. **Tools**: [debugger](#debugger), profiler and coverage.
3. **C libraries of others**. See [Native code](#native-code).
4. **Output**: wasm and a single binary.

The notes grow with the language: several threads (they need `SharedMap` and `Broadcast`), a
database.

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
  make, with their types, over channels. To see if the same one works between a server and its client. The owner
  has ideas for it: design it together.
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
- `std/prelude` in several files. The compiler looks for its names in only one.
- `Into`.
- `catch err, trace` and the original cause of an error, also through a `Bridge` and its two threads.
- A default value that uses the previous parameters.
- Lists that mix types through an interface.
- An anonymous function that calls itself, and generic functions as values.
- `void` inferred as a type argument.
- An empty list inside a list of lists takes the type of the others.
- A value that contains itself stops the program when it is compared.
- `comptime { }`: a value that is made while compiling, such as a table.
- Types that do not mix, so that a `UserId` is not a `ProductId`. Today an alias is the same type.
- Integers as type parameters, as in `fn reversed<T, N: int>(values: T[N]) -> T[N]`.
- `value.copy()`, which also copies everything inside. `to_readonly().to_mutable()` already gives that, in two copies.
  `clone()` stays as it is: another list, map or set with the same objects.
- `char` already is the `char` of Rust and the `rune` of Go: a point of Unicode, and a text is UTF-8. To decide with the
  owner: whether the name `rune` is better. What is missing is to read a text without a list of all its chars, as in
  `for c in text`, and the bytes where each one starts. See graphemes in [Libraries](#libraries).
- `Slice<T>`: a view of a list that shares its elements. To decide: what happens when the list changes size.
- Variadics of one type: a last parameter `...values: int`, and `f(...list)`. Today `f(...values)` takes a tuple,
  and only in the call of a function that is in a variable. Also two lists of types, `<...A, ...B>`.
- `a is b`: whether they are the same object. `==` compares what they contain.
- Blocks with a label that give a value before their end. Today only loops have labels.
- A number with the name of its type, as in Rust: `5u8`, `2.2f32`. Today `u8(5)` is a `Result`. No single letters: `0x2f` already is a number.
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
  `[loaders]` with `".sql" = "peak/sql"`. The editor gets the types from it.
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
  Move the search of Map to Rust: to add a key takes about 2.7 microseconds, 50 times more than `push` of a list.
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
- Agreed with the owner: three kinds of modules, which the import already shows. `std/fs` is the core, `peak/router` is
  of high level and also comes with Peak, and the ones of others are in peak.toml, as `github:user/name`. An executable
  only takes what it imports. To design: where the ones with a library of C go, and if they need `allow`.
- The next ones of `peak/`: `ws`, `cli`, `sql`, `sqlite`, `postgres`, `archive`, `yaml`, `web`, `ui`, `window`, `canvas`
  and `audio`.
- The others come from GitHub.

Agreed for some of them:

- Install one package of a repository that has several. Today only a path can name it.
- `libs/std/http/index.peak` has 2400 lines. Divide it, as `peak/router`, in the request, the response and the client.
- `peak/router`: files of a folder, cookies and sessions (they need `std/crypto`), and a description of the
  routes for OpenAPI.
- `peak/router`: how the body is read as a middleware that a program can change, such as `json_parser(limit, ...)`,
  which reads it before the route, and `json_parser_lazy(...)`, which waits until the route asks for it. Today
  `c.json<T>()` is always the second one, with fixed options.
- `peak/cli`: a struct describes the arguments, and gives the parser and the help.
- `peak/sql`: the values of a query never join its text. A transaction commits at the end of its `using`
  and goes back if there is an error.
- `peak/archive`: zip and tar. The limit counts the bytes that come out, and no path leaves the folder.

## Validation

`std/check` exists: see `tests/language/check.test.peak`. What is missing:

- The same rules for `c.param` and `c.query` of the router. They read with `FromParam`, and not with `Decode`, so a type
  for both writes its rule twice. Their 400 is still a text, and not the JSON of a wrong body.
- All the wrong types of a body at once. `Decode` stops at the first one.
- Whether a field that the type does not have is an error.

Agreed with the owner: `Decode` never runs a rule, because the old data of a program could not be read after a rule
changes.

## Decorators

`derive for` and `decorator` exist: see `tests/language/derive.test.peak`. What is next, in this order:

- `@derive(Fields)`, which gives the fields of a type with their decorators, for a program that does not need the values.
  Perhaps with a `Type` that describes a type (its name, its kind and its arguments), in place of the name as a text.
  It waits for the database or for OpenAPI, which say what it needs. OpenAPI also needs the numbers of a rule such as
  `length(3, 20)`, and today a rule is only a function.
- The editor offers the decorators after `@`, and every interface with a `derive for` in `@derive(`.
- `@derive(Decode)` of a struct without fields accepts any value, and not only an object: no function of the recipe runs.
- `Debug`, to look at any value while a program is written. `Display` is the text for the person who uses it. An
  anonymous struct has no `Display`, so `Debug` is its only text.
- Later, if a real program needs it: decorators for parameters and functions. They never change a type or a function.

## Errors for a program

Agreed with the owner:

- `peak test --format jsonl`: one line for each test when it ends, so that nothing is lost if it stops. `peak check`
  already has `--format json`.
- `peak explain C321`: what a code means, with a program that fails and one that works.

## Network

- TLS is only for clients: a server has nginx, or something like it, in front. It uses `rustls` with `ring`. Agreed with
  the owner: later `aws-lc`, which has post-quantum keys and 2 MB more. `rustls` already discourages `ring` because it
  has none. Only `provider` in `crates/net/src/tls.rs` changes.
- TLS: HTTP/2, which both sides agree on while they negotiate, and certificates of the client.
- A limit of connections at once for each server of a `Client`.
- The HTTP client: gzip, cookies, the proxy of the system and files in a form.
- `peak/ws`, WebSocket, over `Response.upgrade`. Its limit counts a whole message, with all its parts.
- `Response` for a file, with its `content-type` and ranges. Cookies, gzip and HTTP/2.
- UDP and Unix sockets.
- Speed, for short answers and 64 connections: 40,000 per second with one thread, 115,000 with 4 and
  145,000 with 8. Node gives 100,000. Each read waits for the thread of the network and wakes the loop.
  An `u8[]` takes 16 times its bytes.

## Streams

There is no type for "something that gives bytes". `FileReader` and `TcpStream` have a `read(limit)` and a `write_bytes`
each, with other errors, and `Response.stream` takes a generator.

- `Reader` and `Writer`, two interfaces for files, connections, the input and output of a process and the body of HTTP.
- `copy(from, to)`, which sends a file to a connection with little memory. It reads only as fast as the other side
  takes it. Later, between a file and a connection, the system can do it alone (`sendfile`).
- A stream between event loops. A file belongs to its loop, so what crosses are its pieces, over a `Channel<u8[]>` with
  a limit: a type that gives a `Reader` on one side and a `Writer` on the other, and that also carries the error and
  the end. To decide: its name, and whether moving the pieces is worth it in place of copying them.
- `u8[]` takes 16 times its bytes. Fix it first, or a big stream pays for it.

## Peak in pieces

Peak is divided in crates, which are the `.o` of Rust: the linker already takes only what a program uses. Measured on
Linux, without symbols: an executable of `peak build` has 1.4 MB, and the virtual machine is 0.3 MB of that.
One that imports `std/http` or `std/tls` has 2.9 MB, because of TLS.

- `peak build` for another system: `targets` in `[build]`, with the runner of each one.
- Compile the runner for its size, `opt-level = "s"`, except `peak-vm` and `peak-bytecode`, which do not get slower.
- `crates/host` always brings the network. Make it optional, as TLS.
- A server that is no client also has TLS, because `http` is one value with `serve` and `get`.
- The libraries of `std` already checked, so that a program does not compile them again. A `.peakc` is not enough: a
  generic function is compiled for the types of whoever calls it.
- No `.so` for each part: Rust has no stable ABI between them, and a program would need all of them to start.

## Peak inside other programs

A library with an API of C, `libpeak.a` and `libpeak.so` with `peak.h`, for a game or an editor that wants scripts:

```c
#include <peak.h>

PeakRuntime *runtime = peak_runtime_new(&options);
PeakResult result = peak_run(runtime, "console.log(1 + 1);");
peak_runtime_free(runtime);
```

- One runtime for each thread, and nothing shared between them, as the states of Lua. Four of them already run at the
  same time in four threads of Rust. What is global in the process, such as signals, belongs to the other program.
- The other program decides what a script can do: files, network, memory and time. By default, nothing.
- It gives functions to the scripts, with their types, and calls the ones of a script.
- It moves the event loop when it wants, as in each frame of a game, and a task does not stop it.
- It needs `unsafe` outside `crates/sys`, in a crate of its own.

## Peak from Peak

- `std/compiler`: checks a text and gives its errors as values, compiles it, and runs it in another event loop, which
  only has what the caller gives. It never sees the variables of the caller. For an editor, a plugin or a page of
  examples. A program that does not import it does not carry the compiler.
- `std/runtime`: what the event loop is doing, such as how many tasks it has, what they wait for and its memory. It only
  reads, for a page of `/health` and for the debugger.

## Native code

- Each call of a `parallel async fn` of C has a new thread. If a library makes many short ones, keep some ready.
- An `async fn` of C cannot be cancelled: the program stops waiting, and C goes on. Some libraries can stop a call, as
  `sqlite3_interrupt`. To design: `-> i32 ! TaskCancelled` in `extern`, and how it says which function stops it.
- `[native.<name>]` only takes `.so` of Linux. Later also `.wasm`, and a library that needs another one of the package.
- Agreed with the owner: a program writes which packages can have native code, `allow = ["sqlite"]` in `[native]`. What
  is missing fails early: `peak check` and `peak build` already are an error without the permission.
  `peak add` and `peak install` have to name the packages that need it, and `peak build` the ones without a file for the
  system.
- To explore: a library in Rust. Its own ABI changes with each compiler, so it would be a `cdylib` with the API of C,
  and a crate that writes that part.
- A resource of C closes with `using`. While it closes, it refuses new work and waits for what is in course.
- Supported first: Linux x64 with `libc.so.6`. Other systems, as Alpine, have their own build of Peak and of the runner.
- A function of Peak that C calls, a struct of C by value, and its constants and headers.

## Debugger

There is none: today it is `console.log`, and the place of an error with its calls.

- `peak debug`, over the Debug Adapter Protocol, so that Neovim, Zed and VS Code use it without a program for each one.
- First: stop at a line, go on one line, into a call and out of it, and see the calls and the variables. A `.peakc`
  already has the line of each instruction. It needs the names and types of the variables too.
- Then: stop if something is true, stop at a runtime error, and debug one test from the button of the editor.
- The tasks of an event loop and the threads of `parallel`, which stop together or one by one.
- The texts of the values are the ones of `Debug`, so that goes first.
- Only in `peak`. What `peak build` makes does not carry it, and a program that runs without it is not slower.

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
- A `Mutex` with 1000 numbers took 1 ms in a program that had left much garbage before, and 15 microseconds in one that
  had not. Find why.
- A warning for `x.store(x.load() + 1)`: another thread can write between the two.
- `parallel` anonymous functions, which would say what they copy.
- The prelude adds about 0.3 ms to each start since `string.from_bytes`. Keep its
  bytecode too.
- Programs that import `std/json` take about 8 ms, because each run compiles
  the library again. Keep its bytecode.
- Rename in the editor a variable that `User { name }` uses. It should write `name: other`. Today it
  refuses.
- A type converts to itself with `From`, for a generic `E: From<Other>`. Today the type writes that `impl`.
