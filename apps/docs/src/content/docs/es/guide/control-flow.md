---
title: "Condiciones y bucles"
description: "Elige cuándo detener un recorrido, sigue las iteraciones omitidas y evita errores de límites en un rango."
order: 23
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/loops.peak
  - examples/basics/branches.peak
  - tests/language/control_flow.test.peak
  - tests/language/asserts.test.peak
  - tests/errors/control_flow.peak
  - crates/check/src/statements/loops.rs
  - crates/check/src/statements/conditional.rs
---

Un sensor envía números negativos mientras se calienta. Una lectura superior a diez marca el fin de la muestra. ¿Qué hacemos con las lecturas restantes?

## Saltar un valor o terminar la muestra

```peak
from "std/console" import { console };

let readings = [-1, 3, 0, 8, 21, 4];
let total = 0;
for n in readings {
  if n < 0 {
    continue;
  }
  if n > 10 {
    break;
  }
  total += n;
}
console.log(total)!;
```

| Lectura | Acción | Total después del paso |
| --- | --- | --- |
| -1 | `continue` omite la suma | 0 |
| 3, 0, 8 | Suma cada lectura | 11 |
| 21 | `break` sale del bucle | 11 |
| 4 | Nunca se visita | 11 |

La consola imprime **11**. Sustituye `break` por `continue` para descartar únicamente la lectura alta. Ahora también cuenta el último 4 y la suma da 15. Esa palabra expresa si el sensor dejó de funcionar o si solo envió un dato defectuoso.

## Elige un recorrido

| Forma | Cuándo usarla |
| --- | --- |
| `for value in values` | Procesar elementos sin llevar un índice |
| `for i in 0..count` | Visitar exactamente count índices si count es positivo |
| `for n in 1..=limit` | Incluir el último número, por ejemplo al numerar páginas |
| `for remaining > 0` | Comprobar una condición antes de cada vuelta, incluida la primera |
| `loop` | Decidir dentro del cuerpo cuándo salir con `break` o `return` |

`3..3` queda vacío. `3..=3` visita el 3 una vez. Empezar por encima del extremo final produce cero iteraciones incluso con un rango inclusivo. En una lista de longitud tres los índices válidos son 0, 1 y 2. Con `0..=3` también pedirías el índice 3.

## Evalúa una condición de forma segura

Un `if` o un `for` condicional requieren un booleano. Para un contador entero escribe `if count > 0`. Usar `if count` produce C216. Peak evalúa `&&` de izquierda a derecha y se detiene en el primer operando falso. En `divisor != 0 && total / divisor > 2`, el cero impide ejecutar la división.

## Sal del bucle correcto

```peak
from "std/console" import { console };

let rows = [[2, 4], [0, 8], [6, 7]];
let sum = 0;
'row: for row in rows {
  for value in row {
    if value == 0 {
      continue 'row;
    }
    sum += value;
  }
}
console.log(sum)!;
```

Imprime **19**. La etiqueta del bucle exterior indica a `continue` que salte el resto de la fila, incluido el 8. Sin la etiqueta solo se saltaría el cero y el resultado sería 27. Un `break` simple dentro del bucle interior también saltaría el 8 aquí. Usa `break 'row;` para dejar de procesar **todas** las filas con el primer cero.

Cambia la segunda fila a `[5, 0, 8]`. Al llegar al cero ya sumaste el cinco. Si un cero debe invalidar la fila completa, acumula un subtotal local y añádelo al total general solo cuando termine el bucle interior.
