---
title: Variables, tipos y alcance
description: Decide cuándo reasignar un valor, declarar un nombre nuevo o escribir el tipo.
order: 21
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/variables.peak
  - examples/basics/numbers.peak
  - tests/language/values.test.peak
  - tests/language/lists.test.peak
  - tests/errors/variables.peak
  - crates/check/src/statements/bindings.rs
  - crates/check/src/statements/assign.rs
---

Un teatro tiene 12 plazas. Al vender entradas cambia el número de plazas libres, la capacidad se mantiene y la taquilla necesita un texto como `"7/12"`. ¿Qué conviene guardar en cada variable?

## Seguir un nombre dentro de un bloque

Ejecuta cada bloque completo de esta página en un archivo independiente, como en [Primer programa](../first-program/). Antes de ejecutar este, intenta predecir qué valor de `free` leerá la última línea.


```peak
from "std/console" import { console };

const capacity = 12;
let free = capacity;
free -= 5;
let label = "{free} seats left";
{
  let free = "{free}/{capacity}";
  console.log(free)!;
}
console.log("{label}, {free + 1} after a cancellation")!;
```

```text
7/12
7 seats left, 8 after a cancellation
```

`const` fija el vínculo entre un nombre y su valor. Si escribes `capacity = 15;`, Peak lo rechaza. `let` permite reasignar, así que `free -= 5;` cambia el entero de la variable existente. Cada asignación debe respetar el tipo que Peak dedujo al leer la declaración. `free = "7/12";` produciría C288.

El segundo `let free` declara una variable nueva. Peak comprueba la expresión de la derecha antes de introducir el nombre. Por eso, las llaves de `"{free}/{capacity}"` leen los enteros exteriores. El resultado es un `string`. Dentro del bloque, `free` designa ese texto. Al cerrar el bloque vuelve a ser visible el entero exterior y `free + 1` suma dos números.

La etiqueta conserva el texto del momento en que la creaste. Si quieres mostrar siempre el recuento actual, construye la cadena cuando vayas a imprimirla.

## Cuándo escribir el tipo

Peak puede deducir que `12` es un `int`. Una lista vacía carece de elementos que indiquen su tipo. Del mismo modo, `None` por sí solo deja abierto el tipo del valor ausente. La anotación después de los dos puntos aporta ese contexto.


```peak
from "std/console" import { console };

let readings: int[] = [];
let last: Option<int> = None;
for sample in [12, 16, 15] {
  readings.push(sample);
  last = Some(sample);
}
let (sum, count) = (readings.reduce(0, (a, b) => a + b), readings.length);
console.log("{sum / count} average, {last.or_else(0)} latest")!;
```

```text
14 average, 15 latest
```

Las dos variables responden a preguntas distintas. `readings` admite muchas mediciones. `last` admite una o ninguna. En cada vuelta, `push` añade una lectura y `Some(sample)` reemplaza la opción anterior. Con estos datos, la suma es 43 y la división entera da 14. Si la entrada puede estar vacía, comprueba `count` antes de dividir. El valor de respaldo de `last` solo cubre la ausencia de la última medición.

La anotación también orienta el tipo de un literal. `let channel: u8 = 7;` es válido. Si antes escribes `let n = 7;`, entonces `n` ya tiene tipo `int`. Escribir después `let channel: u8 = n;` produce C241. Antes de convertir, decide qué hacer con los números fuera de rango.

## Desempaquetar una tupla

Una tupla mantiene sus elementos en orden. Usa `.0` o `.1` para consultar una posición, o asigna nombres a varios elementos a la vez.


```peak
from "std/console" import { console };

let a = 3;
let b = "seats";
let (b, a) = (a, b);
let (_, more) = (b, b + 1);
console.log("{b} {a}; next: {more}")!;
```

```text
3 seats; next: 4
```

La expresión de la derecha lee primero el par completo `(3, "seats")`. Después se declaran un nuevo entero `b` y una nueva cadena `a`. En la siguiente declaración, `_` descarta la primera posición. Debes indicar una posición por elemento o Peak devuelve C297.

## Interpretar un diagnóstico

| Código | Qué revisar | Cómo corregirlo |
| --- | --- | --- |
| C299 | ¿La lista está vacía y falta contexto? | Indica el tipo de elemento, por ejemplo `let ids: int[] = [];`. |
| C241 | ¿Coinciden el tipo inicial y el declarado? | Compara el tipo de la expresión con la anotación. |
| C288 | ¿Estás asignando un tipo distinto a la variable? | Separa el valor y el texto que lo representa. |
| C289 | ¿El destino es una constante, un parámetro o una variable del bucle? | Crea una variable local con `let` para el valor que cambia. |

Una constante puede apuntar a una estructura con campos modificables. En [Compartir y mover estructuras](../ownership/) verás la diferencia entre sustituir un valor y modificar uno de sus campos.
