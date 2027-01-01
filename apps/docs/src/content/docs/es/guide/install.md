---
title: Compilar y ejecutar Peak
description: Compila desde el código fuente y ejecuta el ejemplo incluido.
order: 10
---

Necesitas [Rust](https://rustup.rs), Make y una terminal con shell POSIX.

## Compilar desde el código fuente

```sh
git clone https://github.com/ggonzalesd/peak-lang.git
cd peak-lang
cargo fetch
make
```

## Ejecutar el ejemplo

```sh
./build/peak examples/basics/hello.peak
```

El programa imprime `42`. Añade la ruta absoluta del directorio `build` a tu `PATH` para usar `peak` desde cualquier directorio.
