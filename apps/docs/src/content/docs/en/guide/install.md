---
title: Build and run Peak
description: Build from source and run the included example.
order: 10
reviewedAt: '733a58e1086f4d1465ec4844dfe57a0ca8bd32a881f652bed0f70a7182cadd2b'
sources:
  - Makefile
  - Cargo.toml
  - examples/basics/hello.peak
  - tests/examples/basics/hello.out
  - tests/language/values.test.peak
  - tests/language/asserts.test.peak
  - crates/check/src/statements/bindings.rs
---

You need [Rust](https://rustup.rs), Make and a POSIX shell.

## Build from source

```sh
git clone https://github.com/ggonzalesd/peak-lang.git
cd peak-lang
cargo fetch
make
```

## Run the example

```sh
./build/peak examples/basics/hello.peak
```

The program prints `42`. Add the absolute path of the build directory to your `PATH` to use `peak` from other directories.

## Check which build you are running

If you have another installation, run `command -v peak` to identify the binary selected by the shell. At the repository root, `./build/peak` always chooses the local build.

When you change versions, record the output of `git rev-parse HEAD` with the result of your experiment. After fetching Rust dependencies with `cargo fetch`, run `make` again. If the editor and terminal disagree, check that both use the same binary.

## Check your first change

Run `./build/peak check examples/basics/hello.peak`. Once it passes, follow the [first program](../first-program/) to learn how to read a diagnostic for an operation that can fail.
