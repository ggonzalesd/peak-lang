---
title: Enums y patrones con match
description: Representa alternativas con sus datos, combina condiciones y deja que el compilador encuentre los casos que faltan.
order: 28
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/enums.peak
  - examples/basics/match.peak
  - tests/language/match.test.peak
  - tests/language/match_nested.test.peak
  - tests/language/match_values.test.peak
  - tests/errors/match_values.peak
  - crates/check/src/matching/deep.rs
  - crates/check/src/matching/variants.rs
  - crates/check/src/matching/useful.rs
---

Un evento puede ser gratuito, tener plazas a la venta o estar cerrado por algún motivo. Dos indicadores como `free` y `closed` podrían estar activos a la vez. Un campo `reason` podría conservar un motivo de cierre después de reabrir. Dale a cada estado su propia variante para que el estado determine qué datos están disponibles.

## Construir un valor y extraer sus datos

Usa `Entry.Free` para un caso sin datos adicionales. `Entry.Closed("snow")` lleva una cadena. El constructor `Entry.Seats` espera un entero. Decide qué representa el número antes de escribir los patrones. Aquí indica cuántas plazas quedan.

```peak
from "std/console" import { console };

enum Entry {
  Free,
  Seats(int),
  Closed(string)
}

fn label(entry: Entry) -> string {
  return match entry {
    .Free => "walk in",
    .Seats(0) => "sold out",
    .Seats(n) => {
      let price = n * 5;
      "{n} seats, {price} credits"
    },
    .Closed(reason) => "closed: {reason}"
  };
}

for entry in [Entry.Free, Entry.Seats(0), Entry.Seats(3), Entry.Closed("snow")] {
  console.log(label(entry))!;
  if let Entry.Closed(reason) = entry {
    console.log("alert: {reason}")!;
  }
}
```

Salida

```text
walk in
sold out
3 seats, 15 credits
closed: snow
alert: snow
```

La función usa `match` como expresión. Peak evalúa el valor de entrada una vez y ejecuta la primera rama que coincide. Dentro del patrón, el punto inicial toma el tipo del enum de la entrada. Fuera del `match`, el ejemplo usa el nombre completo `Entry.Closed`.

Fíjate en la diferencia entre dos patrones.

- `.Seats(0)` comprueba un literal. Cubre un evento con las entradas agotadas.
- `.Seats(n)` da nombre al número que contiene esa variante. También aceptaría el cero, así que debe ir después del caso específico. El nombre solo existe dentro de esa rama.

El bloque calcula el precio y termina con una expresión de cadena **sin punto y coma**. Esa cadena aporta el valor de la rama. Un `return` dentro del bloque sale de la función completa.

Piensa qué pasaría con `Entry.Seats(-1)`. El tipo lo admite. Una variante relaciona un estado con el tipo de sus datos. Para garantizar cantidades no negativas, valida la entrada antes de pasársela a `label`.

## Decidir cuántos casos cubrir

Todos los eventos necesitan una etiqueta. La alerta solo interesa para un cierre. Por eso el ejemplo usa `match` para la etiqueta e `if let Entry.Closed(reason) = entry` para la alerta. Cuando la condición falla, la ejecución continúa después del bloque.

¿Qué ocurre si el próximo mes añadimos la variante `Postponed(string)`? El compilador pedirá que le asignemos una etiqueta (C249). La alerta seguirá siendo específica de los cierres. Una rama genérica `_` en la etiqueta asignaría al nuevo estado una política existente sin avisar. Enumera cada variante cuando añadir un estado deba exigir una decisión.

## Probar los límites antes de añadir un caso general

Un rango `inicio..fin` excluye el extremo superior. Con `..=` lo incluye. Si la entrada es un entero, prueba los números a ambos lados del límite.

```peak
from "std/console" import { console };

fn band(minutes: int) -> string {
  return match minutes {
    0 => "now",
    1..5 => "soon",
    5..=15 => "later",
    _ => "check the time"
  };
}

for value in [0, 4, 5, 15, 16] {
  console.log(band(value))!;
}
```

Salida

```text
now
soon
later
later
check the time
```

Al llegar a 5 el primer rango ya terminó. El segundo incluye el 15. El `_` final acepta los demás enteros, incluidos los minutos negativos. Si los valores negativos indican un fallo, manéjalos antes de recurrir a una respuesta predeterminada.

## Combinar condiciones con una tupla

Considera un servicio de reservas que a veces desconoce cuántas plazas quedan. Tanto el cero como la ausencia de datos envían al usuario a una lista de espera. Los socios tienen prioridad cuando quedan de una a tres plazas.

```peak
from "std/console" import { console };

fn offer(seats: Option<int>, member: bool) -> string {
  return match (seats, member) {
    (.None, _) | (.Some(0), _) => "wait",
    (.Some(1..=3), true) => "priority",
    (.Some(n), _) => "available: {n}"
  };
}

console.log(offer(None, true))!;
console.log(offer(Some(3), true))!;
console.log(offer(Some(4), true))!;
console.log(offer(Some(2), false))!;
```

Salida

```text
wait
priority
available: 4
available: 2
```

Puedes leer los patrones como una tabla de decisiones.

| Plazas | Socio | Resultado |
| --- | --- | --- |
| Desconocidas o cero | Da igual | Esperar |
| De 1 a 3 | Sí | Prioridad |
| De 1 a 3 | No | Mostrar la cantidad |
| 4 o más | Da igual | Mostrar la cantidad |

La tupla exige que coincidan ambas partes. El operador `|` acepta cualquiera de los patrones. Dentro de `.Some(1..=3)`, el rango comprueba el número que contiene la opción. Cada `_` descarta una parte. El último `.Some(n)` recoge las cantidades restantes, incluida una cantidad pequeña para alguien que carece de membresía.

Prueba a cambiar el último patrón por `(.Some(n), false)`. Ahora un socio que consulta cuando quedan cuatro plazas se queda sin respuesta. Peak puede detectar combinaciones ausentes incluso si todos los nombres de las variantes aparecen en algún punto del `match`.

## Leer un diagnóstico como caso de prueba

- **C249** indica que alguna entrada carece de rama. Busca una tupla o variante anidada que falte y prueba esa entrada.
- **C247** indica que una rama anterior ya cubre el caso. Mueve el caso más específico al principio o elimina el redundante. Por ejemplo, colocar `.Seats(n)` antes de `.Seats(0)` vuelve inalcanzable la segunda rama.
- **C248** indica que los resultados tienen tipos diferentes. Si una rama produce un número y las demás producen cadenas, elige un tipo de retorno común o envuelve los distintos resultados en otro enum.
- **C246** puede indicar un patrón con el tipo o la sintaxis incorrectos. Dentro de un patrón de opciones, escribe `.Some(.None)` para representar una opción que contiene otra vacía. El punto identifica la variante anidada.
