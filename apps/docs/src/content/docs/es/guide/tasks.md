---
title: Tareas, esperas y cancelación
description: Inicia operaciones independientes, conserva resultados parciales y decide quién cancela cada tarea.
order: 100
reviewedAt: '733a58e1086f4d1465ec4844dfe57a0ca8bd32a881f652bed0f70a7182cadd2b'
sources:
  - examples/basics/tasks.peak
  - tests/language/tasks.test.peak
  - tests/language/task_library.test.peak
  - tests/language/task_methods.test.peak
  - tests/language/cancel.test.peak
  - tests/errors/tasks.peak
  - libs/std/task/index.peak
  - libs/std/prelude/index.peak
  - crates/check/src/tasks.rs
  - crates/vm/src/exec/tasks.rs
  - crates/vm/src/exec/cancel.rs
---

Una herramienta debe etiquetar dos compilaciones con el mismo número de versión. El número llegará más tarde. ¿Tiene que esperar la segunda compilación a que termine la primera? Solo si necesita su resultado. En Peak decides cuándo **iniciar** una tarea al llamar a una función y cuándo **usar el resultado** con `.await`.

## Iniciar primero y esperar después

Guarda este programa en `release.peak` y ejecuta `peak release.peak`. La promesa representa el aviso de publicación de la versión. Permite observar el orden de los pasos sin depender de cuánto tarde un temporizador.

```peak
from "std/console" import { console };
from "std/task" import { Promise };

let gate: Promise<int, string> = Promise.forever();
let label = async (name: string) => {
  console.log("start {name}")!;
  let version = gate.task.await!;
  "{name}-{version}"
};

let a = label("api");
let b = label("web");
console.log("publish")!;
gate.resolve(7);
let (first, second) = (a, b).await;
console.log("{first}, {second}")!;
console.log(a.await)!;
```

```text
start api
start web
publish
api-7, web-7
api-7
```

1. Al llamar a `label("api")`, el cuerpo se ejecuta hasta `gate.task.await!`. Como la promesa sigue pendiente, el control vuelve al código que llamó a la función. Ocurre lo mismo con `web`.
2. `gate.resolve(7)` entrega el valor a ambas tareas. Solo cuenta la primera llamada a `resolve` o `reject` que completa la promesa. Los intentos posteriores devuelven `false`.
3. La tupla reúne las cadenas en el orden de los argumentos. La última línea vuelve a leer el resultado guardado de `a`. Solo aparece un `start api` porque esperar dos veces la misma tarea conserva su resultado.

Prueba a cambiar `let a = label("api");` por `let a = label("api").await;`. Ahora el programa se queda esperando antes de llegar a `gate.resolve(7)` y nunca publica la versión. Usa `Promise.forever()` cuando tengas claro quién la completará. Para un evento externo con un plazo, usa `Promise<int, string>.new(timeout: 5000, late: "missing version")`.

Una llamada `async` ordinaria ejecuta trabajo en el bucle de eventos de quien la llama. Un cálculo largo antes de la primera espera retrasa a quien llama y a las demás tareas de ese bucle. Para repartir cálculos independientes entre núcleos, usa [tareas en paralelo](../parallel/).

## Leer el tipo de retorno en dos pasos

| Declaración | Al llamar | Después de `.await` |
| --- | --- | --- |
| `async fn size() -> int` | `Task<int>` | `int` |
| `async fn size() -> int ! string` | `Task<int ! string>` | `Result<int, string>` |

El cuerpo devuelve un entero o usa `fail` para comunicar un error. Quien llama recibe la tarea. En `gate.task.await!`, el último `!` extrae el valor y detiene la ejecución si hay error. Usa `.await catch 0` si aceptas cero como valor alternativo o `.await?` para propagar el error desde una función compatible.

Puedes esperar en el nivel superior o dentro de una función asíncrona. Si una `fn` ordinaria necesita el valor, conviértela en asíncrona o pásale el valor ya resuelto. Usar `.await` sobre un entero o dentro de una función síncrona produce **C337**.

## Conservar las filas correctas

Un informe de inventario debe señalar los artículos que faltan y mostrar los importes disponibles. Cada unidad vale cuatro créditos. El primer `.map` crea una tarea por código. Dentro, `.map_ok` calcula el importe solo cuando la consulta tiene éxito y `.map_err` añade el código al mensaje de error.

```peak
from "std/console" import { console };
from "std/task" import { settled };

async fn stock(code: int) -> int ! string {
  if code == 0 {
    fail "unknown item";
  }
  return code * 5;
}

let prices = [2, 0, 3].map(code => stock(code)
  .map_ok(units => units * 4)
  .map_err(reason => "{code}: {reason}"));
for result in settled(prices).await {
  match result {
    .Ok(total) => console.log("total {total}")!,
    .Err(message) => console.log(message)!
  }
}
```

```text
total 40
0: unknown item
total 60
```

`settled(prices).await` devuelve una lista de resultados individuales. Por eso el artículo 3 sigue apareciendo tras fallar el 0. Elige el método de la tarea según lo que necesite recibir la función:

- **`map`** recibe todo lo que entregaría `.await`, incluido el `Result` completo si la tarea puede fallar. Por ejemplo, `stock(0).map(result => result.is_ok()).await` devuelve `false`.
- **`map_ok`** y **`map_err`** transforman una de las dos variantes y conservan la otra.
- **`and_then`** inicia otra tarea que puede fallar solo si la primera tuvo éxito. Ambas deben tener el mismo tipo de error. Usa `map_err` antes si necesitas unificarlos.

Cada método devuelve una tarea nueva. La función se ejecuta como máximo una vez aunque varias tareas esperen la tarea derivada. Cancelar la tarea derivada deja disponible la original para otros consumidores.

## Elegir cómo reunir los resultados

Para una cantidad fija de tareas con distintos tipos de valor, usa una tupla. Para una cantidad variable de tareas del mismo tipo, importa una función de `std/task`.

| Expresión | Cuándo termina | Si falla una tarea |
| --- | --- | --- |
| `(a, b).await` | Al terminar ambas | Primer error de izquierda a derecha |
| `all(tasks).await` | Cuando todas tienen éxito o llega un error | Primer error observado |
| `settled(tasks).await` | Al terminar todas | Cada fallo conserva su posición |
| `race(tasks).await` | Al terminar la primera | Puede ganar un error |
| `any(tasks).await` | Con el primer éxito o el último fallo | Si todas fallan, los errores siguen el orden de entrada |

La tupla y `all` conservan el orden de los valores correctos. Si la segunda tarea falla primero y la primera falla después, la tupla informa del error de la primera **posición**, mientras que `all` puede informar del segundo. Las tareas de la tupla que puedan fallar deben compartir el tipo de error. Se pueden agrupar tareas que devuelven `void`, pero mezclarlas con tareas que entregan valores produce un error de compilación.

Con una lista vacía, `all` devuelve una lista vacía, `any` falla con una lista vacía y `race` se queda sin ganador. Comprueba si hay elementos antes de usar `race`. Estas funciones dejan que las demás tareas continúen.

## Distinguir el plazo de la cancelación

`timeout(task, ms).await` indica si el resultado llegó a tiempo. La tarea original puede seguir ejecutándose y escribir en un archivo después de vencer el plazo. Si su tipo es `Task<int ! string>`, el resultado exterior contiene un `TimeoutError` al expirar el plazo y el interior contiene el entero o el error de la propia operación. Distingue ambos casos antes de decidir si es seguro reintentar.

Si controlas la operación y quieres detenerla, pide su cancelación y espera la confirmación:

```peak
from "std/console" import { console };
from "std/time" import { sleep };

async fn refresh() -> int ! TaskCancelled {
  sleep(60_000).await;
  return 42;
}

let pending = refresh();
console.log(pending.cancel().await.is_none())!;
console.log(pending.await.is_err())!;
```

```text
true
true
```

- `pending.cancel().await` devuelve `None` si gana la cancelación. Si la operación ya había terminado, devolvería `Some` con el resultado original, incluso si fue un error.
- `pending.await` observa la tarea original. Recibe el error de cancelación, igual que los demás consumidores que la esperan.

Para cancelar hace falta un tipo de error compatible con la cancelación, como `TaskCancelled` (**C339**). Si una tarea espera directamente con `child().await`, cancelar la tarea padre puede cancelar también la hija. Una tarea guardada en una variable antes de esperarla puede tener otros consumidores, así que cancelar a quien espera deja esa tarea en marcha.

Usa `using group = TaskGroup.new();` de `std/task` y `group.add(task);` para cancelar las tareas pendientes al salir de un bloque. El tipo de error debe aceptar `TaskCancelled`. Si el resultado no te interesa, `.detach()` solo se admite en una tarea que no puede fallar (**C338**). El programa sigue esperándola al salir. Un fallo que nadie observó puede aparecer al final del programa.
