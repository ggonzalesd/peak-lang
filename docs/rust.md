# From C to Rust

Peak moves from C to Rust without changing the language. The C in `packages`,
`apps` and `libs` stays as the reference until the Rust passes every check, and
then it is deleted. New ideas go to the [backlog](backlog.md).

## Crates

| Crate | Replaces | Depends on |
| --- | --- | --- |
| `source` | Spans, diagnostics and opening files | |
| `syntax` | `lexer.c`, `parser.c`, `derive.c`, `modules.c` | `source` |
| `format` | `packages/formatter` | `syntax` |
| `bytecode` | `packages/bytecode` | |
| `std` | `libs/std`, whose Peak source stays there | `bytecode` |
| `vm` | `packages/runtime` | `bytecode` |
| `project` | `packages/project` | `source` |
| `ir` | `ir.h` | `source`, `bytecode` |
| `check` | `check.c` | `syntax`, `ir` |
| `codegen` | `generate.c` | `ir`, `bytecode` |
| `sys` | What needs `unsafe` or C | |
| `cli` | `apps/peak` | All |

## What must be equal

- The code, message, line, column and length of each error.
- The text of `peak fmt`.
- Every byte of the `.peakc`.
- The output and the exit status of a program, and the calls of a runtime error.

Three differences are wanted:

- A source that is not valid UTF-8 gives the error C111 "The source is not valid
  UTF-8" at the first wrong byte. The C accepted it.
- `cbrt` is exact. In C, the cube root of 27 was 3.0000000000000004.
- A loop keeps its label when an anonymous function in its header has another
  loop. The C lost it and gave the error C227.

## Rules

- Two spaces of indentation. `cargo fmt` applies them.
- `unsafe` and C only in `crates/sys`, for the operating system, for a library
  or for speed that was measured. Each block says why it is correct.
- No `unwrap`, `expect`, `panic!`, `todo!` or `unreachable!` outside tests. An
  exception needs `#[expect(clippy::..., reason = "...")]` and a real reason.
  Never hide an impossible case with a default value: return an error.
- Bytes from a file are not trusted. Use `get` and checked arithmetic.
- No global state. The state goes in a struct that its owner creates.
- No external crates for now.
- About 500 lines for a file and 80 for a function. A module has one subject and
  its `//!` line says which one.
- Enums with data in place of a kind and fields that are only valid for some
  kinds. `Option` in place of null and zero. Do not copy the shape of the C.
- Short comments in simple English, only for what the code does not say.
- Unit tests go next to the code. What the user sees is checked by comparing
  with the C, `build/peak`.

## Checks

`make rust` builds `build/cargo/release/peak` and `make rust-test` runs every
check with it: format, lints, unit tests, the error cases, the tests in Peak and
the scripts. `PEAK=path sh tests/run.sh` runs one script with any binary.

## Speed

Medians on the same machine, in milliseconds:

| Program | C | Rust |
| --- | --- | --- |
| Start and print a line | 2.1 | 2.9 |
| `fib(32)` | 215 | 233 |
| A loop of 30 million steps | 1000 | 855 |
| Lists | 290 | 312 |
| `peak test tests libs examples` | 117 | 163 |
