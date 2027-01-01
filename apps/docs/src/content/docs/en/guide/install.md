---
title: Build and run Peak
description: Build from source and run the included example.
order: 10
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
