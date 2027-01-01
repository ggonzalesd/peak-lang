---
title: Listas, arreglos y recorridos
description: Elige una colección según su tamaño, maneja posiciones ausentes y decide cuándo termina un recorrido.
order: 25
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/lists.peak
  - tests/language/lists.test.peak
  - tests/language/list_functions.test.peak
  - tests/errors/lists.peak
  - libs/std/prelude/index.peak
  - crates/check/src/expressions/member.rs
  - crates/check/src/lists.rs
  - crates/vm/src/exec/list.rs
---

En un juego, cada participante tiene tres espacios para equipamiento y una bolsa que puede crecer. Ambos guardan cadenas. Solo la cantidad de espacios forma parte de las reglas.

## Elegir según el tamaño

Usa `string[3]` para guardar exactamente tres cadenas. Una lista `string[]` puede crecer y reducirse. El literal `["coin"]` crea una lista cuando Peak carece de un contexto que exija un tamaño fijo. Para empezar con una lista vacía, indica el tipo de sus elementos con `let bag: string[] = [];`.

```peak
from "std/console" import { console };

let slots: string[3] = ["map", "lamp", "key"];
let first: string = slots[0];
let i = 3;
let picked: Option<string> = slots[i];
let bag = ["coin"];
bag.push("gem");
console.log("{first} / {picked catch "empty"} / {bag.length}")!;
```

Salida

```text
map / empty / 2
```

Las posiciones empiezan en cero. El tipo de la lectura depende de lo que el compilador sabe **al evaluar el índice**.

| Lectura | Tipo | Motivo |
| --- | --- | --- |
| `slots[0]` | `string` | El literal está dentro del tamaño fijo. |
| `slots[i]` | `Option<string>` | La posición viene de una variable. |
| `bag[0]` | `Option<string>` | La bolsa podría estar vacía. |

Si cambias `slots[0]` por `slots[3]`, el compilador rechaza el programa (C304). Con una variable que vale 3, la lectura devuelve `None`. Aquí `catch "empty"` elige una etiqueta para ese caso. Si necesitas distinguir un espacio vacío de un objeto llamado "empty", conserva el `Option` y usa `match`.

Un tamaño fijo permite reemplazar un elemento. La llamada `slots.push("hat")` cambiaría la longitud y produce C301. Usa `readonly string[3]` si también quieres impedir que se reemplacen elementos a través del arreglo.

## Reemplazar, añadir o copiar

Una asignación como `shared = row` da otro nombre a la misma lista. Una escritura a través de cualquiera de los nombres afecta lo que se lee desde el otro. Si necesitas conservar las posiciones originales, llama a `clone()` antes de ordenar o sustituir un elemento.

```peak
from "std/console" import { console };

let row = [3, 6];
let shared = row;
let copy = row.clone();
shared[0] = 8;
if let .Err(_) = row.set(2, 9) {
  console.log("no slot")!;
}
console.log("{row[0]!} / {copy[0]!} / {row.length}")!;
```

Salida

```text
no slot
8 / 3 / 2
```

La escritura a través de `shared` llegó a `row`. La copia conservó el número anterior. Al clonar se copia el contenedor, así que dos listas todavía pueden compartir un mismo `struct` almacenado en ellas.

- `row[i] = value` exige una posición existente. Si falta, la ejecución se detiene.
- `row.set(i, value)` devuelve un resultado. El ejemplo maneja su error y continúa con la longitud original.
- `row.push(value)` añade una posición al final.

Ten cuidado al repetir un valor. Peak rechaza `[[0; 3]; 2]` con C306 porque ambas posiciones compartirían una fila mutable. Crea una fila en cada vuelta.

```peak
from "std/console" import { console };

let grid: int[][] = [];
for _ in 0..2 {
  grid.push([0; 3]);
}
grid[0]![1] = 7;
console.log("{grid[0]![1]!} / {grid[1]![1]!}")!;
```

Salida

```text
7 / 0
```

El primer `!` de `grid[0]![1]` extrae la fila de la lectura opcional. Sabemos que existe porque acabamos de insertar dos. Si un usuario elige la columna, conviene usar `set`.

## Recorrer una vez con un bucle

En un bucle sobre pares, `(name, weight)` separa cada tupla en dos variables. Así puedes descartar un objeto pesado antes de guardar su peso.

```peak
from "std/console" import { console };

let weights: int[] = [];
for (name, weight) in [("map", 1), ("stone", 9), ("lamp", 3)] {
  if weight > 5 {
    continue;
  }
  weights.push(weight);
  console.log(name)!;
}
let load = weights.reduce(0, (total, kg) => total + kg);
console.log("{load} kg")!;
```

Salida

```text
map
lamp
4 kg
```

Al recorrer una lista, el bucle toma su longitud inicial. Los elementos que añades durante el recorrido quedan para otra pasada.

```peak
from "std/console" import { console };

let jobs = [2, 4];
for job in jobs {
  jobs.push(job + 1);
}
console.log(jobs.map(n => "{n}").join(", "))!;
```

Salida

```text
2, 4, 3, 5
```

Solo 2 y 4 generaron nuevos trabajos. Para una cola que también deba procesar las altas, mantén una posición y comprueba `position < jobs.length` en cada vuelta. Decide en qué momento dejarán de aparecer trabajos nuevos. En este ejemplo cada trabajo crea otro, así que ese recorrido nunca terminaría.

## Elegir un método según la respuesta que necesitas

Usa `filter` para conservar ciertos elementos y `map` para producir un valor por cada elemento. Ambos crean una lista nueva. Ordenar modifica la lista que recibe la llamada, así que al ordenar el resultado del filtro conservas la secuencia original para otro informe.

```peak
from "std/console" import { console };

let times = [8, 2, 6, 5];
let fast = times.filter(t => t < 7);
fast.sort();
let labels = fast.map(t => "{t} ms");
console.log(labels.join(" | "))!;
console.log(times[0] catch 0)!;
```

Salida

```text
2 ms | 5 ms | 6 ms
8
```

Para buscar el primer tiempo que cumple la condición, `times.find(t => t < 7)` devolvería `Some(2)`. Puede detenerse al encontrar la primera coincidencia. Para obtener un total, `reduce` pasa el acumulador y el siguiente elemento a tu función, empezando por el valor inicial que elijas.

Una entrada vacía permite probar un requisito como «todas las lecturas deben ser positivas». ¿Qué debe pasar si el sensor dejó de enviar datos?

```peak
from "std/console" import { console };

let data: int[] = [];
console.log(data.any(n => n > 0))!;
console.log(data.all(n => n > 0))!;
console.log(data.reduce(10, (acc, n) => acc + n))!;
console.log(data.find(n => n > 0) catch -1)!;
```

Salida

```text
false
true
10
-1
```

Como `all` no encuentra ningún contraejemplo, devuelve `true`. Si además exiges una medición, escribe `!data.is_empty() && data.all(n => n > 0)`. El valor inicial de `reduce` se conserva y `find` devuelve `None`. La última línea usa -1 solo para mostrar la ausencia de datos.
