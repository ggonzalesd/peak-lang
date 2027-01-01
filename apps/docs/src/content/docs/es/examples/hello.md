---
title: hello.peak
description: Sigue un cálculo e imprime el resultado.
order: 60
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/hello.peak
  - tests/examples/basics/hello.out
  - tests/language/values.test.peak
  - tests/language/asserts.test.peak
  - crates/check/src/statements/bindings.rs
  - crates/check/src/expressions/names.rs
---

Ejecuta el archivo desde la raíz del repositorio.

```peak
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

## Sigue el dato y predice el cambio

| Nombre | Expresión | Valor |
| --- | --- | --- |
| `value` | Literal inicial | 7 |
| `twice` | `value * 2` | 14 |
| `result` | `twice * 3` | 42 |

Cambia el 7 inicial a 8. ¿Se actualizarán los otros dos nombres? Si editas la primera línea del cálculo y vuelves a ejecutar, obtendrás 48. Si en cambio añades `value = 8;` justo antes de imprimir, seguirás viendo 42. La multiplicación ya terminó y el entero de `result` conserva el valor calculado.

## Comprueba la hipótesis

Inserta `assert(result == value * 6);` antes de imprimir y después de la reasignación. En la segunda versión la aserción falla porque compara 42 con 48. Mueve la reasignación antes de calcular `twice` para que vuelva a cumplirse.

Revisa [variables y alcance](../../guide/bindings/) para entender cuándo cambia un nombre y [propiedad](../../guide/ownership/) para comparar este caso con dos nombres que apuntan a una estructura.
