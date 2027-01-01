---
title: hello.peak
description: Sigue un cálculo e imprime el resultado.
order: 60
---

Ejecuta el archivo desde la raíz del repositorio.

```text
from "std/console" import { console };

let value = 7;
let twice = value * 2;
let result = twice * 3;
console.log(result)!;
```

```sh
./build/peak examples/basics/hello.peak
```

Salida → `42`.
