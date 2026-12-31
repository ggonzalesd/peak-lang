# The Rust code

Peak was written in C until 31-12-2026. The last commit with the C is the parent
of "Remove the C and build with Rust". [Architecture](architecture.md) describes each crate.

## Rules

- Two spaces of indentation. `cargo fmt` applies them.
- `unsafe` and C only in `crates/sys`, for the operating system, for a library
  or for speed that was measured. Each block says why it is correct.
- No `unwrap`, `expect`, `panic!`, `todo!` or `unreachable!` outside tests. An
  exception needs `#[expect(clippy::..., reason = "...")]` and a real reason.
  Never hide an impossible case with a default value: return an error.
- Bytes from a file are not trusted. Use `get` and checked arithmetic.
- No global state. The state goes in a struct that its owner creates.
- External crates only where they save real work. For now `serde` and `serde_json`, only in `crates/lsp`
  and in the test that talks to it.
- About 500 lines for a file and 80 for a function. A module has one subject and
  its `//!` line says which one.
- Enums with data in place of a kind and fields that are only valid for some
  kinds. `Option` in place of null and zero.
- Short comments in simple English, only for what the code does not say.
- Unit tests go next to the code. What the user sees is checked in `tests`.

## Checks

`make` builds `build/peak` and `make test` runs every check: format, lints, unit
tests, the error cases, the tests in Peak and the scripts. `make lint`, `make unit`
and `make errors` run one part. `PEAK=path sh tests/run.sh` runs a script with
another binary.

## Differences from the C

The move changed three things on purpose:

- A source that is not valid UTF-8 gives the error C111. The C accepted it.
- `cbrt` is exact. In C, the cube root of 27 was 3.0000000000000004.
- A loop keeps its label when an anonymous function in its header has another
  loop. The C lost it and gave the error C227.

## Speed

Medians on the same machine, in milliseconds:

| Program | C | Rust |
| --- | --- | --- |
| Start and print a line | 2.1 | 2.9 |
| `fib(32)` | 215 | 233 |
| A loop of 30 million steps | 1000 | 855 |
| Lists | 290 | 312 |
| `peak test tests libs examples` | 117 | 163 |
