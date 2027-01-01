---
title: "Option y valores ausentes"
description: "Distingue un valor vacío de uno ausente, encadena búsquedas y decide cuándo convertir la ausencia en error."
order: 29
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/results.peak
  - tests/language/options.test.peak
  - tests/language/option_result.test.peak
  - tests/errors/results.peak
  - crates/check/src/errors.rs
  - crates/check/src/expressions/failures.rs
---

Un tablero de reservas tiene dos asientos. La segunda persona dejó su nombre en blanco. Al consultar el tercer asiento pides uno que no existe. Si devuelves una cadena vacía en ambos casos pierdes esa distinción.

## Sigue los dos caminos

```peak
from "std/console" import { console };

fn label(names: string[], index: int) -> Option<string> {
  let name = names[index]?;
  return Some("Guest: {name}");
}

let names = ["Eva", ""];
console.log(label(names, 0) catch "Vacant")!;
console.log(label(names, 1) catch "Vacant")!;
console.log(label(names, 2) catch "Vacant")!;
```

Las líneas son `Guest: Eva`, `Guest: ` y `Vacant`. Al indexar la lista obtienes un `Option<string>`. El segundo asiento contiene `Some("")`. Solo la tercera consulta produce `None`.

Dentro de `label`, el signo de interrogación extrae el nombre de `Some`. Si encuentra `None`, devuelve en ese momento `None` desde **esa función**. La interpolación nunca se ejecuta para el asiento ausente. Quien llama elige qué texto mostrar. Otro consumidor podría conservar la opción y contar las plazas libres.

## Elige según el tipo de retorno

| Lo que tienes | Operación | Qué pasa si falta el valor |
| --- | --- | --- |
| Una función de T a U | `map` | Omite la función y conserva `None` |
| Una función de T a Option de U | `and_then` | Omite la consulta y conserva `None` |
| Una condición sobre T | `filter` | Omite el predicado. Si rechaza un valor también da `None` |
| Un reemplazo de tipo T | `catch valor` u `or_else(valor)` | Solo entonces calcula el reemplazo |
| Un motivo E | `ok_or(motivo)` | Solo entonces construye `Err(motivo)` |

Imagina que un asiento tiene una reserva opcional. Con `map` conservas dos preguntas: ¿existe el asiento? ¿Tiene reserva? El tipo es `Option<Option<Booking>>`. Usa `and_then` cuando ambas ausencias signifiquen lo mismo. Si ya tienes una opción anidada, `flatten()` elimina exactamente un nivel.

## Decide cuándo perder información

```peak
from "std/console" import { console };

let slots = [0, 4, 9];
let pick = (index: int) => slots[index]
  .filter(n => n > 0)
  .map(n => n * 2)
  .ok_or("No seats");

console.log(pick(1)!)!;
console.log(pick(0) catch -1)!;
console.log(pick(7) catch -1)!;
```

Imprime `8`, `-1`, `-1`. El filtro hace indistinguibles la capacidad cero y un índice inválido. Para diferenciarlos, aplica `ok_or("Unknown seat")` **antes** de comprobar la capacidad y usa otro error para el cero. Cambiar el mensaje al final ya no permite recuperar la causa.

## Diagnostica un error de tipos

`Some(1) catch "missing"` produce C209. El éxito es un entero y el reemplazo también debe serlo. Primero puedes convertir el éxito a texto con `Some(1).map(n => "{n}")`. Si el compilador carece de contexto para un `None` aislado, escribe `let seat: Option<int> = None;` para indicar qué contendría el valor presente.
