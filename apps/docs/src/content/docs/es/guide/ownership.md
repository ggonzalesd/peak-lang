---
title: Compartir y mover estructuras
description: Anticipa qué cambios verá cada variable y decide cuándo necesitas otra estructura o un propietario exclusivo.
order: 26
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/move.peak
  - examples/types/shared.peak
  - examples/types/records.peak
  - tests/language/ownership.test.peak
  - tests/language/views.test.peak
  - tests/language/records.test.peak
  - tests/errors/ownership.peak
  - tests/errors/closures.peak
  - tests/errors/variables.peak
  - crates/check/src/statements/bindings.rs
  - crates/check/src/statements/assign.rs
  - crates/check/src/ownership.rs
  - crates/check/src/effects.rs
---

Dos taquillas consultan la misma butaca. Cuando una vende la entrada, la otra debe ver la venta. Cuando una taquilla pasa a consultar otra butaca, la reserva original debe conservarse. Cada cambio requiere una operación distinta.

## ¿Modificar un campo o sustituir el valor de una variable?

Imagina una flecha desde cada variable hasta la estructura a la que apunta. Con `let desk = seat;` quedan dos flechas que terminan en la misma estructura. El segundo nombre es un *alias*.


```peak
from "std/console" import { console };

struct Seat {
  row: int,
  taken: bool
}

const seat = Seat { row: 2, taken: false };
let desk = seat;
desk.taken = true;
console.log(seat.taken)!;
desk = Seat { row: 3, taken: false };
console.log("{seat.row} {desk.row}")!;
```

```text
true
2 3
```

La primera asignación sigue la flecha desde `desk` y escribe en un campo. Ambas variables pueden leer el cambio. La siguiente asignación redirige la flecha de `desk` hacia una estructura nueva. Solo `desk` cambia de destino.

`const seat` impide reemplazar el valor de `seat`. Puedes escribir `seat.taken = true;` si el campo permite escritura. Esto también se aplica a los parámetros de una función. Aunque no puedas reasignar el parámetro, la función puede modificar campos de la estructura que recibió.

## Limitar qué puede cambiar cada usuario

Supón que la pantalla de reservas puede marcar una butaca como ocupada, pero solo la taquilla organiza las filas. Indica el campo protegido en el tipo de la vista.


```peak
from "std/console" import { console };

struct Seat {
  row: int,
  taken: bool
}

let seat = Seat { row: 2, taken: false };
let display: Seat { readonly row } = seat;
display.taken = true;
seat.row = 4;
console.log("{display.row} {seat.taken}")!;
```

```text
4 true
```

Prueba a sustituir `display.taken = true;` por `display.row = 5;`. Peak devuelve C271. La variable original `seat` conserva permiso de escritura. Por eso, al cambiar la fila desde `seat`, la pantalla lee inmediatamente el nuevo número. Si intentas llamar desde la vista a un método que necesita escribir en ese campo, recibirás C272.

## Conservar dos versiones

Para comparar dos planes con precios distintos, crea una segunda estructura con `...` y especifica el campo que cambia.


```peak
from "std/console" import { console };

struct Plan {
  price: int,
  guests: string[]
}

let morning = Plan { price: 8, guests: ["Ada"] };
let evening = Plan { ...morning, price: 10 };
evening.guests.push("Ray");
console.log("{morning.price} {evening.price} {morning.guests.length}")!;
```

```text
8 10 2
```

El precio original se mantiene en 8. ¿Por qué su lista de invitados tiene ahora dos personas? Al copiar los campos también se copia la referencia a la lista. Si cada plan debe gestionar sus invitados por separado, crea una lista nueva para el segundo, por ejemplo `guests: morning.guests.map(name => name)`. Para datos que deben permanecer inmutables, considera un `record` con campos de solo lectura y colecciones de valores inmutables.

## Transferir el acceso exclusivo

Cuando la taquilla termina una propuesta y emite la entrada, puedes pedirle a Peak que compruebe que los nombres anteriores dejan de acceder a la estructura. Escribe `move` delante de la variable que entregas.


```peak
from "std/console" import { console };

struct Seat {
  row: int,
  taken: bool
}

let proposed = Seat { row: 4, taken: false };
let preview = proposed;
let row = preview.row;
let ticket = move proposed;
ticket.taken = true;
proposed = Seat { row: 9, taken: false };
console.log("{row} {ticket.taken} {proposed.row}")!;
```

```text
4 true 9
```

El último uso de `preview` ocurre antes de la transferencia. `row` guarda un entero, así que imprimirlo después ya no requiere consultar la butaca. `ticket` controla ahora la estructura original. Asignar otra butaca a `proposed` permite volver a usar ese nombre para una butaca distinta.

El compilador rastrea qué nombres pueden referirse a la misma estructura. Una transferencia invalida el nombre anterior y sus alias. Peak puede admitir una llamada previa a una función si comprueba que esa función no se quedó con la estructura. Guardar la estructura en una lista puede impedir esa comprobación.

## Diagnosticar una transferencia rechazada

Prueba estos cambios por separado en el último ejemplo.

| Cambio | Motivo | Solución |
| --- | --- | --- |
| Leer `proposed.row` justo después de la transferencia. | C275. Ya se movió el valor de esa variable. | Lee `ticket.row` o asigna antes una estructura nueva. |
| Leer `preview.row` después de la transferencia. | C276. El alias anterior sigue en uso. | Guarda antes el número que necesitas. |
| Escribir `let n = move row;`. | C277. El origen debe ser una variable de tipo estructura. | Para un entero usa `let n = row;`. |
| Añadir `let saved = Some(proposed);` antes de la transferencia. | C278. La opción puede conservar otra referencia. | Si solo necesitas la fila, guarda `Some(proposed.row)`. |
| Mover dentro de un bucle una estructura creada fuera. | C279. Otra vuelta podría necesitarla. | Crea la estructura en el bucle o muévela al terminar. |

Si una rama mueve la estructura, puede que el nombre original deje de estar disponible al reunirse las ramas. Puedes salir de la función en la rama que transfiere el valor o asignar un valor nuevo en todas las rutas que vuelvan a necesitar la variable. Si quieres que ambas taquillas sigan editando la misma butaca, basta con compartirla.
