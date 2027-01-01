# Peak architecture

The CLI selects the stages to run. The code is a Cargo workspace. See
[rust.md](rust.md) for its rules and for how to check a change.

| Directory | Responsibilities | Internal dependencies |
| --- | --- | --- |
| crates/cli | Arguments, diagnostics, the test runner and exit status | All |
| crates/source | Spans, diagnostics and the interface that opens files | None |
| crates/syntax | Lexing, parsing, derive and loading modules | source |
| crates/format | Script spacing, statement layout and literal preservation | syntax |
| crates/check | Names, types, permissions and moves | syntax, ir, bytecode |
| crates/ir | The typed code | source, bytecode |
| crates/codegen | Bytecode from the typed code | ir, bytecode |
| crates/bytecode | Program representation, PEK1 serialization and verification | None |
| crates/vm | Execution, stack, variables, heap and stream I/O | bytecode, host |
| crates/net | Sockets for `std/net`, with `mio` and `socket2` | |
| crates/http | The messages of HTTP/1.1: reads heads and chunks, writes responses. It does not know the network | |
| crates/host | Files, processes and connections for `std/fs`, `std/process` and `std/net`, without `unsafe` | net, sys |
| crates/compiler | Runs every phase, from a source to a verified program | check, codegen, std |
| crates/lsp | The server for editors | compiler, format, project |
| crates/project | peak.toml, peak.lock, workspaces, the cache and the file of each package import | source |
| crates/std | The source of the standard modules and their native functions | bytecode, sys |
| crates/sys | What needs `unsafe`: local time, signals and timers | None |
| libs/std | Standard modules in Peak, one folder each | None |
| editors/tree-sitter-peak | A second grammar, only for the colors and the outline of the editors | None |
| editors/zed | The extension that starts `peak lsp` in Zed | None |

A change in crates/syntax also needs one in `grammar.js`, then `tree-sitter generate`.
`tests/grammar.sh` fails if a program of the project does not fit in it. Its `scanner.c`
is the only C of the project besides what the tool writes, because Tree-sitter takes nothing else.

The compiler produces a Program. The CLI verifies each program before saving
or running it. `run` only takes a `Verified` program.

## Bytecode format

A .peakc file starts with the bytes PEK1 followed by five sections.

| Section | Contents |
| --- | --- |
| Types | Count, then a kind and its members. Types can refer to later ones and to themselves. |
| Functions | Count, then parameters, result, body length and body of each one |
| Globals | Count, then the type of each variable shared with functions |
| Main code | Instructions up to the positions or the end of the file |
| Positions | Optional. Paths of the source files, then an offset, file, line and column for each change. The length of the section and the bytes PEKP end the file. |

Operands use little-endian base 128, so small numbers take one byte and no
table has a fixed size. Integer constants use zigzag encoding. Nested regions
store their length before their body. The verifier decodes both tables into
the Program and computes the variable slots and operand depth of each function.
The VM uses them to reserve space once per call. A struct or enum has at most
255 members and enums nest up to eight levels. Files with another version in the header must
be compiled again.

## Compiler stages

| Part | Input | Output |
| --- | --- | --- |
| `peak_syntax::lexer` | Source text in memory | Tokens with source spans |
| `peak_syntax::load_modules` | The first file | The syntax tree of every file, with the imported ones first |
| `peak_check::check` | Syntax tree | Typed IR |
| `peak_codegen::generate` | Typed IR | Bytecode |
| `peak_bytecode::verify` | Bytecode | A program that can run |

The compiler asks its caller to open each import, so the CLI decides what a
path means. `crates/project` turns the name of a package into a file. The
compiler knows nothing about `peak.toml`. A quick scan finds the imports of a file before parsing it. The
parser needs them to know which imported names are structs. The checker looks
up names from the current module. An import points to the module and name of
the declaration, even through several exports. A span records its file.

A std module such as `libs/std/math` has an `index.peak` with its public API and
an optional file in `crates/std` for what needs Rust or the operating system. The
build includes the Peak source in the binary. `native fn` declares a Rust function,
and its table in `crates/std` gives the types. The compiler and the verifier compare
them. Bytecode refers to a native function by name, so its position in the
table can change. Only std modules can use `native fn` for now.

The parser records syntax without resolving names, except that it remembers
struct names to tell a literal from a block. The checker resolves names,
types, permissions and moves. The IR is stack code with structured regions.
Every instruction carries its result type and source span. A new backend
only needs the IR. 
A syntax error anywhere in the file is reported before any type error.

### Several errors

Each phase collects its errors and the next one only starts without them.
`peak_syntax::Loaded` and `peak_check::check` give the whole list, and the command
shows the first 20. The rule is that a shown error is never a consequence of another:

- The parser leaves a statement, item or method with an error and goes on after it
  (`parser/recovery.rs`). A `fn` in the first column inside a block means that a
  `}` is missing.
- The checker leaves a statement at its first error (`check/src/recovery.rs`).
  `attempt` runs a part that can fail and puts the state back.
- The variables of a failed `let` keep their written type. Without one they are
  `Invalid::Unknown`, and using them fails with `consequence()`, an error that is
  never shown. So does a call to a function with a wrong signature.
- After an error in a function, a missing `return`, unreachable code and moved
  variables are not reported, because the failed statement could explain them.
- Errors in types and impls stop the check before the functions.
- An error is shown once per position.

`crates/cli/tests/cascade.rs` breaks one value in many programs and expects that
error and no other. An unknown name suggests a similar one (`check/src/suggest.rs`).

### Language server

`peak lsp` speaks the Language Server Protocol over the standard input and output.
`crates/lsp` is the only crate with `serde`. It has two threads: one reads the
messages and answers, and the other one checks. There is no async runtime.

- Each change brings the whole text, and every open file is checked again as the first
  file of a program, starting with the one that changed. Nothing is kept between checks.
- `Files::unsaved` gives the compiler the texts of the editor instead of the files.
- Changes closer than 30 ms are checked once. A new change stops the check before the
  next file. A check that has started for one file always ends.
- An error in a file that is not open is sent for that file, and removed when it is gone.
- The format answers with the lines that change, and with nothing while the file has
  syntax errors.
- `peak_check::explore` runs the checker and writes down what each name means
  (`check/src/notes.rs`): its declaration, kind and type. `check` does not pay for it. It
  also works on code with errors, without the parts that failed.
- Uses and rename look for the name in the text of the files of the project, and check only
  the ones that have it. The project is the folder with `.git`, or else the outermost
  `peak.toml`.
- Rename checks the changed programs before it answers. It refuses if one has errors, or
  if the new name would mean another thing somewhere.
- To complete, `cursor.rs` writes a name that no program has at the cursor, and
  `check/src/offers.rs` lists what was valid where the checker fails to find it. The
  statement almost never has its end, so it tries the usual ones, such as `;` or `)`, until
  the checker reaches the cursor. The parameters of a call are found in the same way.
- The colors come from the lexer, and from the checker for the names.
- A panic of the compiler becomes an error in the file and the server goes on.

The checker declares types and signatures first, then checks main code and
finally function bodies. Main code runs before bodies because it infers the
types of global variables. Some conditions depend on bodies not yet checked:
which fields a method writes, whether a function returns a fresh record,
whether it can store an argument in a global and which globals it needs.
Call sites record these conditions and the last pass resolves them after
combining the effects of every call.

A number written only with literals starts as an int or a float. When the
context needs another type, the checker changes the type of its instructions
and checks that every literal fits.

Operators on int use one-byte instructions. Other number types use the same
operators after a prefix with the type. An f32 is stored as a double and
rounded after each operation. `crates/bytecode/src/number.rs` defines limits,
conversions, text and arithmetic for the compiler, the verifier and the VM.

A type parameter is a type that supports nothing except moving its values. The
checker uses it to check each generic function once. A call infers the type
arguments from the receiver, the context and the values. It then declares a
version of the function with those types, and its body is checked again to
produce the IR. Generic types get versions in the same way. Types and
functions with unknown parts never reach the bytecode.

An interface has an unknown type called `Self` that implements it. A method
with a body is a generic function over `Self`, so the compiler checks it once
and each type that inherits it uses a version of it. A call on a type parameter
finds the method in its interfaces. In a version the type is known, so the same
call goes directly to the method of that type and needs no lookup at run time.
This is why a type cannot have two methods with the same name.

A tuple is an anonymous record whose fields have numbers as names. A char is
an integer with the range of a code point. `crates/bytecode/src/text.rs` holds the
signatures of the string methods and the UTF-8 functions.

Lists and arrays are records that own a separate block of values. Both use the
same instructions, and an array type also stores its length. The verifier
rejects the methods that would change it. `crates/bytecode/src/list.rs` holds the
signatures of the methods for the compiler and the verifier.

A top-level variable becomes a global only if a function uses it. An enum
variant with several values stores them in a record. A recursive enum also
uses a record, because a value has room for eight nested tags.

## Record lifetimes

The source checker tracks fresh record identities, aliases, bound receivers,
and moves across conditional exits. It rejects a transfer when exclusivity
cannot be established. Borrowed parameters have unknown ownership. A move
uses the `t` instruction to take a struct from a slot and clear the old roots.
An attempt to load a consumed slot in hand-written bytecode traps at runtime.

The verifier builds a placement plan from the actual instruction stream.
Each verified F followed by V with primitive fields starts a candidate.
A field read consumes the receiver immediately. A transfer into another
local carries the proof forward. Every other use disqualifies the original
allocation, including uses in nested branches. The plan lives in Verified
and is rebuilt on bytecode load. The serialized file contains no allocation
hints.

The interpreter reserves local fields in a growable VM stack indexed by
offset. This stack holds only scalars and text, and the collector scans it. If
it cannot grow, allocation falls back to a traced record. Each nested region
restores the initialized local range and the field stack on exit, including
loop jumps, early returns and error propagation. The collector scans
initialized slots of active calls and the operand stack, then follows heap
fields. Global variables are roots too. Text built at runtime belongs to a
record without fields, so the same collector reclaims it. Escaping return
values remain on the operand stack.

## Failure stages

- The compiler detects unknown names, incompatible types and invalid syntax.
  The script parser reports the line where it detected the problem.
- The verifier simulates stack and slot types in instruction order. It rejects
  truncated operands, unknown instructions, uninitialized reads and stack
  underflow. Function bodies and branches are length-delimited regions. Verification checks both branches with separate local slots,
  checks call signatures and requires a return on every function path.
  The VM limits active calls and nested regions at runtime.
- The runtime detects overflow and stream errors. For example,
  `2147483647 + 1` passes check and fails when the VM adds the operands.
  Offsets start at zero after the four-byte header. Runtime errors use
  the positions instead when the file has them.

## Tests

`Source.tests` keeps the tests of the root file. Without it, and in imported
files, the module loader drops them after parsing. `peak test` compiles each
file once. A test becomes a branch that runs only if the runner selected it,
and a describe is a branch around its tests. `run_test` starts a new VM for each
test and case, so top-level code and the code of the describe run again. The
program ends with the selected test. The names and modifiers are in
`Program.tests`, which is never stored in a PEK1 file.

`assert` also exists outside tests. It turns the comparison into two hidden
variables so that the failure can show both sides. The failure of another
condition reads its variables again, never its calls.

`assert.stops` and `assert.fails` compile to an instruction that runs a region and
recovers the VM if it fails. A failed assert, the end of the test and an
interruption go through it. The runner uses a timer that sets `interrupted`, and
the VM reads it when it enters a region, so every loop and call can end.

The project checks itself with these parts, and `make test` runs them all:

- `tests/language`: behavior of the language, written in Peak.
- `tests/errors`: programs that must not compile or must stop. A comment before
  each one has its error. After changing a message, run
  `make errors UPDATE=--update` and review the diff.
- Unit tests in `crates`: the lexer, numbers, text, damaged bytecode, memory placement and
  the spans of diagnostics.
- `tests/run.sh`: the command line, standard input and the output of each
  example, which is in `tests/examples`.

## Documentation

The lexer skips every comment. `peak_syntax::docs` reads the ones with `/** */` again,
and only when someone asks: it joins each one with the name of the declaration after
it, by its offset. Running a program never does it, so it costs nothing.

- `peak_check::warnings` takes the names that `explore` finds and their comments.
  `examine` of `peak-compiler` adds it to the errors, for `peak check` and the editors.
- `libs/std/given` has the comments of what has no source, such as the methods of
  lists. It looks like Peak, but nobody compiles it. The `owner` of a note is its key.
- `crates/compiler/tests/docs.rs` fails if something public of `libs/std` has no comment.

## Portability

Crates return errors to the caller and keep no global state, except the flag of
the timer in `crates/sys`, because signals belong to the process. The VM keeps its
state in one structure per run, and its stacks do not use the one of Rust.

Reading a program is recursive, so it needs a thread with `peak_syntax::STACK_SIZE`.
Use the serialized bytes as the interchange format.

The timer of `peak test` interrupts a blocking read on Linux with glibc and on
macOS. macOS and ARM have not been tested.

## Design references

- [Lua 5.4](https://www.lua.org/source/5.4/) separates parsing, emission,
  bytecode loading and execution into C files. Peak distinguishes loading
  failures from execution failures along these boundaries.
- [CPython](https://github.com/python/cpython/blob/main/InternalDocs/compiler.md)
  documents intermediate compilation stages. Peak follows the same split
  between syntax tree, intermediate instructions and bytecode.
- [Node.js and V8](https://nodejs.org/en/learn/getting-started/the-v8-javascript-engine)
  illustrate how a host application integrates an engine. In Peak,
  crates/cli owns argument parsing.
- [Bun](https://github.com/oven-sh/bun/tree/main/src) groups its runtime in a
  dedicated directory. In Peak the VM still handles I/O and the compiler
  recognizes supported calls.

## Source diagnostics

The lexer returns tokens with source spans.
The parser checks grammar and the checker reports name and type errors.

A failed stage returns the first Diagnostic. Its code identifies
the error independently of the English message. C001 identifies an unknown
variable, C003 an out-of-range integer and C100 a missing delimiter.
Keep codes stable when editing messages. The path identifies the source
file. Line and byte column start at one. Byte offset starts at zero and
length excludes the end position. A zero length marks an insertion point.
A zero line means that the compiler has no source location.

The CLI renders the source excerpt separately. A future editor client can
convert byte offsets into the position encoding negotiated with its server.
The compiler processes one request at a time.

## Operators

`libs/std/prelude` declares the interfaces of the operators. The compiler loads
it with every program, and a name that a file does not declare can come from it.
Its functions are generic, so only the versions that a program uses reach the
bytecode. The body of each one is checked only with known types.

An operator on basic types is one instruction. On other types it is a call to the
method of the `impl`, picked at compile time. The checker writes a function per
type to compare the parts of a struct or an enum. It does the same to describe a
value and to find the first difference when an assert fails.

## Functions as values

A function value is the number of a function and, if it needs one, a record. For
an anonymous function the record has the values that it captured. For a bound
method it is the receiver. The function takes that record as its first
parameter, so a call does the same work for every kind.

The checker writes an anonymous function next to the others while it checks the
expression that contains it. A variable that never changes after the capture is
copied into the record. Any other one lives in a record of its own, which the
code around the function also uses. Later assignments decide this, so
instructions point to the variable (`Box` in `crates/ir`) and the generator picks the
code. Top-level variables are globals and need no capture.

Nobody knows what a function value does. The analysis of moves assumes that it
keeps its arguments, and that creating it runs it.

## Tasks

An async function is a function that returns a `Task`. Its first instruction, `b`, moves the
current call to a `Task` of the machine, with its own stacks, and gives the caller an object of
the heap that will hold the result. So methods, interfaces, generic functions and function
values need nothing special, and a program without tasks runs the same instructions as before.

`exec/tasks.rs` has the event loop: the tasks that started the current one, the ones that are
ready and the ones that sleep. Only `l` (await) and `Q` (sleep) change the current task. The
collector scans all of them. If a task fails and nobody awaits it, the operand of `b` is a
function that stops the program with its error.

`'` cancels a task, and `,` has a second byte for the other steps: only the next `.await` has
this task (0), nobody can cut the next one (1), an `.await` inside a `using` (2), the end of a
cancelled task (3), a task without code and its result (4 and 5), an operation of the host that
does not wait or that waits (6 and 7), the exit status of the main code (8), and the generators (9 to 19).

A generator is a task that waits for someone to ask. Its function starts with 9, or 10 if it can
`.await`, and gives a struct whose only field is that task. `yield` (11) gives a value and stops
there; then the stack has `true` to go on or `false` to close. Without `.await`, 12 runs it until
its next value and 13 closes it, both as a call. An output goes in a second task: 16 and 17 start such a generator, 18 keeps its value and 19 reads
it. With `.await`, 14 and 15 give a new task for the
next value or for the closing, so several can be in a queue. The `for` of the checker adds the
closing at every way out, in the same list as `using`. The collector frees a generator that
nobody can ask again, without running its code. See `exec/generators.rs`.

An operation of the host has a name and three lists: numbers, texts and bytes. The reply takes
their place. `crates/host` works with the disk in four threads, as Node does, and waits for each
process in its own. The operations of one open file keep their order. If the task leaves
before the reply, nobody gets it, and a file that it opened closes.

The compiler writes the code of `close` at every way out of a `using`. An `.await` there gives an
Option, and None means that the task has to close and leave. A cancelled task first waits for the
ones that only it had. A task that leaves while
it sleeps or waits for its turn keeps its number until the queue reaches it.

With `process.signals`, the handler writes the signal in a ring of atomics, and the thread of
`crates/host/src/signals.rs` looks at it every 20 ms while someone has signals open. Otherwise, Ctrl+C or SIGTERM sets a flag that the event loop reads, only in a program that has something to close. Then
every task leaves, except the ones that are closing and what those wait for.

A test has a clock that goes to the next time that a task needs. While the host works, it goes
as the real one. A stop that `assert.stops`
expects ends every other task.

### Parallel tasks

`parallel async fn` becomes two functions. The one that programs call starts a task whose only
step is 20 of `,` (`Launch`), and turns a `TaskError` into its own error. The other one has the
body. `check/src/parallel.rs` writes the first one and checks what can cross.

Each launch makes a `Machine` with its own heap, in `vm/src/parallel`:

- `runtime.rs` has the threads. A machine runs until it waits, or for 10 ms if others need the
  thread. Another thread watches the time, wakes the machines and starts new threads. Nothing of
  this exists in a program without `Launch`.
- `mail.rs` has the messages between machines. One that waits stays inside its own mail, so a
  message either finds it there or finds it running. A flag makes a running one look at its
  messages in its next loop or call, which is how a cancellation reaches a loop.
- `parcel.rs` copies what crosses, with its cycles. An object with the mark `frozen` and what it
  has inside move to a region, and the heap keeps an alias. The compiler marks the records (type
  `r` of the table) and the readonly lists (21, `Freeze`) where nothing can change.
- `regions.rs` has the regions. Their objects have numbers from 2^31, the same in every thread,
  so reading an object of the heap costs the same as before. Each collector keeps the regions
  that it finds, and the last one frees them.

22 and 23 (`Guard`) count what a task has open in `using`, because it must not leave a loop
then. The compiler only writes them, and `Freeze`, in a program with parallel functions.

`std/sync` has one native type, the cell of `cell.rs`, with a queue, a table of values by number,
free places and a counter. `share.rs` is how a machine uses it, with 24 of `,`, an operation and
a type. Its values are parcels, outside every heap. Who cannot go on leaves a ticket, and whoever
makes room sends it the gift directly, so nobody takes it in between. If the task left
meanwhile, or its machine ended, the gift goes to the next one. A machine notes what it holds, to
give it back if it stops. In the bytecode a cell is a record with an `Option<T>`, which says
what it has. `check/src/sync.rs` has the rules of `Mutex`.

`crates/net` has the sockets, for all the threads of the process. One thread waits for them with
`mio`, and also for the time of each operation. What waits for a socket is in a queue inside it, and what
arrived and nobody read, in its buffer. Starting an operation first tries it at once; if the
system has nothing, the thread of the network goes on with it later, with the same lock, so no
notice gets lost. An operation that leaves is taken out of the queue, and if its answer had
already come, its bytes go back to the buffer. `crates/host/src/network.rs` has what each operation of
`std/net` means.

The runtime counts the machines that can go on. With none, no time to wait for and no file or
process working, nobody can answer, and the main thread stops the program.

The time of a test is one for all its threads. It jumps when none of them has anything to do.

## Arguments

A default value is a function without parameters, declared next to its owner,
so it sees the names of its own file and has the same type parameters. A call
evaluates the given arguments in the order of the source, calls the functions
of the missing ones, and uses the instruction `d` if the values are not in the
order of the parameters.

An error that `?` changes is a `catch` that calls `from` and returns.

## Hashes and collections

`Map` and `Set` are Peak code in `libs/std/collections`. The compiler only
gives them `Hash`. Like `Equal`, it writes one function per type, which mixes
each part into an integer with the bytecode instruction `q`. A type without a
stable hash has no `Hash`, and `hash_problem` in `crates/check` tells why.

## Derive

The parser turns `@derive(Encode)` into the syntax tree of an `impl`, in
the `derive` module of `crates/syntax`. The checker does not know where that code comes from. It uses names
such as `@field`, which come from a hidden import of std/data and which no
program can write, so they never clash. Each part has the position of its
field, so an error points to the field without a conversion.

## Impls of lists and Option

Lists, `Option` and `Result` are families of types. `Family` in `crates/check` keeps
the version with unknown types, which is the target of their impls, as the
type itself is for a generic struct.

## Methods of Option and Result

The prelude declares them with `impl Option<T>` and `impl Result<T, E>`, which
only that file can write. They become generic functions like the methods of any
generic type. `or_else` stays in the checker as a form of `catch`, because its
argument is evaluated only on failure.

## Mocks

`mock Mailer { }` creates a struct type for that interface, its type arguments and
the methods that it answers. Each of those methods has a field with its record, a
`MockMethod` or `MockAction` of the prelude, and the checker writes a method that
adds the arguments to the record and asks it for the response. A name of a mock is
the method when it is called and the record otherwise.
