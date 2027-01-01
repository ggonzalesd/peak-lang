# Backlog

What Peak still needs, in the agreed order. Remove an entry when it is done,
and write its rules in the README. The other files in docs have the designs.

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

Agreed on 31-12-2026, in this order. The move from C to Rust and the LSP, in Neovim
and Zed, are done.

1. **Local async** is done, with the design of [async.md](async.md). What is left is small: a
   warning for a `let` with something to close, and the error of a rejected promise that nobody
   awaits, which points to `std/task` and not to the program. Only if a real case needs it: `shield(task)`, which delays a cancellation
   until that task ends.
2. **Libraries that wait**: `fs`, `path`, `process` and the generators (`gen fn`, `yield`,
   `fs.lines`, `fs.walk` and `process.lines`) and `net` are done. Next: `http`. `time` (dates) has no place yet. UTF-16 and Latin-1 are still
   missing. In a `match` of a tuple, variants such as `(.Some(x), 3)` do not go inside yet. Still without generators: `stdin.lines()`, and functions such as
   `map`, `filter` and `take` for any iterator. `if let Some((a, b)) = value` does not compile yet.
3. **Tools**: debugger, profiler and coverage.
4. **Parallel**: C libraries of others. `record`, `parallel async fn` and `std/sync` are ready. A library with a pool of workers can come later, made with
   both. Later: `Broadcast`, whose values go to every receiver, as in a chat; `select`, to wait for several
   channels; `RwLock`, for many long reads at once; `move` to another event
   loop, which has to prove that nobody else has the value or what it contains; and
   `parallel async gen fn`, whose values would move to whoever asks for them. To decide there:
   how many values it prepares before they are asked for.
5. **Output**: wasm and a single binary.

Speed: calls and lists are about 8% slower than in the old C, and `peak test`
40%. See the table in [rust.md](rust.md).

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
- Types shown in the line, as in `let x: int`. Warnings for unused names, which the
  compiler needs first.
- Completion: names that are not imported yet, adding the import; the packages of `peak.toml`
  in the path of an import; `.await`; types inside an unfinished `(a, b)`; and the fields of
  a literal whose name is written last, as in `| { x: 1 }`.
- A parameter of an interface cannot be renamed if a test reads it from the calls of a mock.
- The fields of anonymous structs have no definition and cannot be renamed. Neither can
  a variable that several patterns of one arm declare.
- `libs/std/log` and other modules with native functions show an error when they are open,
  because only `import` treats them as standard. Uses of a file in `libs/std` do not
  include the programs that import it.

Later, for the documentation, whose rules are in the README:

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
- Use it in the pages of `peak doc` and as the icon of the extension of Zed.

## Language

- A tag before the backticks, as in ``sql`...` `` and ``html`...` ``. The
  library decides what to do with each value. `peak fmt` and the editor can
  give the text to the formatter of that language.
- Constants as the values of an arm of `match`.
- Operators `& | ^ ~ << >>` for types of the program.
- `@derive(Equal, Hash, Display)`, and text for a struct in `"{user}"`.
- Default values in the fields of a struct.
- A type parameter in a call, as in `T[].decode(data)`.
- `return f();` when `f` gives the same Result. Today it needs `return f()?;`.
- A way to stop the program with a message, for wrong uses of a library.
- `and_then` in Option and Result, and `Into`.
- `catch err, trace` and the original cause of an error.
- A default value that uses the previous parameters.
- Lists that mix types through an interface.
- An anonymous function that calls itself, and generic functions as values.
- `void` inferred as a type argument.
- An empty list inside a list of lists takes the type of the others.
- A value that contains itself stops the program when it is compared.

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

- `std/fs`: see [fs.md](fs.md). `std/process`: end a program with SIGTERM, which lets it close, and
  keep the output of one that `spawn` started.
- `std/csv`: read a big file row by row, with `fs`.
- `Data.Raw` for `Query` of `std/url`, the environment and the arguments of a
  program, so that `decode` works with them.
- `std/encoding`: about 0.3 seconds for each MB. Move it to Rust if a program needs more.
- `std/json`: tuples, arrays such as `int[3]` and `u64`. A `json { }` literal.
- `std/collections`: `TreeMap`, `TreeSet`, grouping, chunks and unique elements.
  Move the search of Map to Rust if about 1 microsecond is too slow.
- Move `std/console` and `std/io` from the compiler to `libs/std`, with `fs`.
- `std/toml`: change a file and keep its comments, for `peak add`.
- `stdin.read_line()` does not check that the input is UTF-8.
- `std/log`: fields that are not texts. `console.error`.
- `extra/`: the official packages. See [where a library goes](libraries.md#where-a-library-goes).
- `std/crypto`: secure random bytes, for keys and tokens.
- `std/hash`: CRC32 and SHA-256, which is already in `crates/project`. MessagePack over `std/data`.
- `std/url`: resolve a relative link.
- Natives that take texts and lists. Today native functions only take numbers.
- Left to packages of others: base58 and base85.

## Tests

- `describe.skip`, `describe.only`, `after { }`, code that runs once per file.
- `--watch`, snapshots, fake clock and random numbers.
- The order of the calls to several methods of a mock.

## Tools and speed

- `peak install` downloads one package after another. Do it at the same time.
- Clean the cache of old packages.
- `peak fmt` moves a long text with the code around it.
- `peak fmt` for several files at once, and an option that changes the file.
- A record made of thousands of others that crossed one by one costs, in each call to a
  parallel function, as much as a copy, because each thread notes all its regions. Join the small
  regions, or note them when something reads them.
- `parallel` anonymous functions, which would say what they copy.
- The prelude adds about 0.3 ms to each start since `string.from_bytes`. Keep its
  bytecode too.
- Programs that import `std/json` take about 8 ms, because each run compiles
  the library again. Keep its bytecode.
- Several files of docs use old names, such as `readText` and `pub`. Fix each one
  with its library.
- Rename in the editor a variable that `User { name }` uses. It should write `name: other`. Today it
  refuses.
- A type converts to itself with `From`, for a generic `E: From<HttpError>`. Today the type writes that
  `impl`.
- `std/net`: a server with one thread gives half the answers of Node. Each read waits for the thread
  of the network and wakes the loop. An `u8[]` takes 16 times its bytes.
- `std/http`: a server with one thread gives 40,000 short answers per second, and Node 100,000. With 4
  threads it gives 115,000, and 145,000 with 8. Most of the time is Peak code. Also a `Response` for a file, with its
  `content-type` and ranges.
- TLS, for HTTPS in `std/http` and for other protocols over `std/net`. Left for later on 01-01-2027. The
  idea is `rustls`, with the certificates of the system: it is Rust, so there is no C library to install
  or to link. OpenSSL only if something needs what `rustls` does not have, such as old versions of TLS.
  Meanwhile, a server goes behind a proxy such as Caddy or nginx.
