---
title: Compilar y ejecutar Peak
description: Compila desde el código fuente y ejecuta el ejemplo incluido.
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

## Comprueba qué versión estás ejecutando

Si tienes otra instalación, ejecuta `command -v peak` para identificar el binario que selecciona la terminal. En la raíz del repositorio, `./build/peak` elige siempre la compilación local.

Cuando cambies de versión, guarda el resultado de `git rev-parse HEAD` junto a la salida de tu prueba. Después de actualizar las dependencias de Rust con `cargo fetch`, ejecuta `make` de nuevo. Si el editor y la terminal discrepan, comprueba que ambos usan el mismo binario.

## Comprueba tu primer cambio

Ejecuta `./build/peak check examples/basics/hello.peak`. Si la comprobación pasa, sigue con el [primer programa](../first-program/) para aprender a leer el diagnóstico de una operación que puede fallar.
