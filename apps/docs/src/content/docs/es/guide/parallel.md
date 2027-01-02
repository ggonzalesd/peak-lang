---
title: Trabajo en paralelo y propiedad de los datos
description: Divide un cálculo en lotes, identifica los valores que pueden cruzar entre hilos y recupera fallos de ejecución.
order: 110
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/parallel.peak
  - tests/language/parallel.test.peak
  - tests/language/task_library.test.peak
  - tests/errors/parallel.peak
  - libs/std/task/index.peak
  - libs/std/prelude/index.peak
  - crates/check/src/parallel.rs
  - crates/vm/src/parallel/launch.rs
  - crates/vm/src/parallel/runtime.rs
  - crates/vm/src/parallel/parcel.rs
---

Supón que quieres procesar una grabación mientras el editor sigue respondiendo. Leer la grabación y calcular con sus muestras tienen costes distintos. En una lectura pasas tiempo esperando datos. Elevar al cuadrado un millón de muestras mantiene ocupado al procesador.

| Trabajo | Qué usar | Por qué |
| --- | --- | --- |
| Dos lecturas independientes | Inicia ambas [tareas](../tasks/) antes de esperarlas | Durante cada espera el bucle de eventos puede avanzar con otras operaciones |
| Calcular un valor por bloque de muestras | `parallel async fn` | Los cálculos pueden ejecutarse en distintos núcleos |
| Actualizar el estado visible del proyecto | Reúne los resultados en el código que inició las tareas | Un único punto decide qué cambios conservar |

Una llamada paralela devuelve una tarea en cuanto envía sus argumentos. Cada tarea paralela tiene su propio bucle de eventos y puede llamar a funciones asíncronas. El entorno de ejecución distribuye el trabajo disponible entre un conjunto de hilos. Diez llamadas crean diez tareas y varias pueden turnarse en el mismo hilo.

## Cuándo se copia una lista

Guarda este ejemplo en `samples.peak` y ejecuta `peak samples.peak`. El editor recibe otra muestra mientras una tarea ordena las anteriores. Antes de ejecutar el programa, intenta predecir si aparecerá el `1` en la salida ordenada.

```peak
parallel async fn normalize(samples: readonly int[]) -> int[] ! TaskError {
  let own = samples.to_mutable();
  own.sort();
  return own;
}

let input = [8, 2, 4];
let job = normalize(input.to_readonly());
input.push(1);
let sorted = job.await!;
console.log(input.map(n => "{n}").join(","));
console.log(sorted.map(n => "{n}").join(","));
```

```text
8,2,4,1
2,4,8
```

`to_readonly()` hace una instantánea **al llamar a la función**, porque dos hilos nunca pueden tener una lista que cambia. Esperar la tarea más tarde conserva esa entrada. La ordenación solo afecta a la lista que crea `to_mutable()`. Por eso el resultado tiene tres elementos y la lista original conserva su orden con un `1` al final.

Prueba a quitar `readonly` del parámetro. Peak emite **C345** porque los dos hilos tendrían una lista que puede cambiar. Las dos copias se ven en el código, y el resultado no necesita ninguna: la tarea ya terminó, así que solo lo tiene quien la llamó.

Esto importa al medir el rendimiento. Si envías la grabación completa a cada tarea para que inspeccione un tramo pequeño, puedes acabar moviendo los mismos datos muchas veces. Pasa solo el bloque que necesita cada tarea. La máquina virtual puede compartir internamente datos inmutables, como un registro que solo contiene texto y enteros. Basa tu código en el valor y en su inmutabilidad, ya que la máquina también puede copiar valores pequeños.

## Limitar la cantidad de trabajo simultáneo

En un bloque con las muestras `3` y `4`, la suma de cuadrados es `3 * 3 + 4 * 4 = 25`. Cada bloque se puede evaluar de manera independiente. Sumar los tres resultados parciales da la misma respuesta que recorrer toda la grabación en un único bucle.

```peak
from "std/task" import { all_limit };

parallel async fn energy(samples: readonly int[]) -> int ! TaskError {
  let total = 0;
  for sample in samples {
    total += sample * sample;
  }
  return total;
}

let blocks: (readonly int[])[] = [[3, 4], [2, 2], [0, 1, 2]];
let values = all_limit(blocks, 2, block => energy(block)).await!;
for (index, value) in values.enumerate() {
  console.log("{index}: {value}");
}
console.log("total: {values.reduce(0, (a, b) => a + b)}");
```

```text
0: 25
1: 8
2: 5
total: 38
```

El límite de dos se aplica a las **llamadas en curso**. Si todo sale bien, el tercer bloque empieza cuando se libera un puesto. Los resultados conservan el orden de entrada, así que la línea 0 siempre corresponde al primer bloque aunque otra tarea termine antes.

Tres detalles afectan al diseño del lote:

1. `all_limit` recibe **elementos y una acción**. Si primero llamas a `blocks.map(block => energy(block))`, ya habrás lanzado todos los trabajos antes de poder limitarlos.
2. Cuando falla la acción, la cola deja de iniciar trabajos nuevos. Los trabajos en curso pueden terminar. Si necesitas un informe de cada bloque, usa `settled` sobre una lista de tareas. Recuerda que al crear la lista completa ya se habrán lanzado todas.
3. Un límite inferior a uno equivale a uno. Para pausar la cola hace falta otra estrategia. Elige un bloque lo bastante grande para compensar el coste de la llamada, el traslado de datos y la recolección del resultado. Compara con un único bucle usando los mismos datos para saber si hay una mejora.

Para ver un cálculo dividido por intervalos numéricos, consulta el [conteo de primos en paralelo](../../examples/parallel/). Basta con dos enteros para describir un intervalo, así que cada tarea puede generar su propia entrada.

## Qué puede cruzar de un hilo a otro

Peak comprueba los parámetros y el valor devuelto, incluidos los campos anidados. Al depurar una firma rechazada, distingue qué datos necesita **conocer** la tarea y qué recursos debe **abrir** por su cuenta.

| Diagnóstico | Causa | Cómo resolverlo |
| --- | --- | --- |
| **C344** | La función paralela no puede comunicar un fallo de ejecución | Declara `! TaskError` o implementa `From<TaskError>` para tu error |
| **C345** | Un parámetro puede cambiar, por ejemplo `int[]` | Escribe `readonly int[]` y llama a la función con `to_readonly()` |
| **C345** | Un valor pertenece a un bucle de eventos, por ejemplo una `Task`, una función o un lector de archivos | Pasa el dato ya resuelto, un enum que describa la operación o la ruta del archivo |
| **C346** | La tarea accede a un `let` global o a un objeto global mutable, incluso desde una función auxiliar | Pasa un argumento o usa una constante global inmutable |
| **C370** | Un campo de un `parallel struct` puede cambiar sin orden | Escribe `readonly` antes de su tipo, o usa un `Mutex` o un `SharedMap`, un `SharedList` |

Por ejemplo, `const samples = [3, 4];` permite cambiar el contenido de la lista. Sustituir el `let` global por `const` deja pendiente el problema **C346**. Pasa la lista como argumento. Si la tarea es responsable de un archivo, ábrelo y ciérralo en esa misma tarea. Así el recurso permanece en el bucle de eventos que lo usa.

## Compartir algo que cambia

Un `parallel struct` puede estar en varios hilos a la vez, y todos ven el mismo. Peak comprueba cada campo: o nunca cambia, o pone orden en sus propios cambios, como un `Atomic`, un `Mutex`, un `Channel`, un `SharedMap`, un `SharedList` u otro `parallel struct`.

```peak
from "std/sync" import { Atomic, SharedMap };

parallel struct Progress {
  name: string,
  blocks: Atomic<int>,
  scores: SharedMap<string, int>
}

parallel async fn score(progress: Progress, key: string, value: int) -> void ! TaskError {
  progress.scores.set(key, value * value);
  progress.blocks.add(1);
}

let progress = Progress {
  name: "recording",
  blocks: Atomic.new(0),
  scores: SharedMap.new()
};
(score(progress, "a", 3), score(progress, "b", 4)).await!;
console.log("{progress.name}: {progress.blocks.load()} blocks");
console.log(progress.scores.get("b").or_else(0));
```

```text
recording: 2 blocks
16
```

Un campo como `string[]` produce **C370**. La comprobación protege la memoria, pero no la lógica: `blocks.store(blocks.load() + 1)` puede perder el cambio de otro hilo, y `blocks.add(1)` no.

## Llamar a funciones de otro hilo

Hay cosas que son de un solo hilo: un archivo abierto, una base de datos, una lista normal. Un `Bridge` permite que los otros hilos las usen sin moverlas. La función se queda en el hilo que la expone, y los otros envían sus argumentos y esperan el resultado.

```peak
from "std/sync" import { Bridge };

record Scores {
  add: readonly fn(string, int) -> Task<int>,
  names: readonly fn() -> AsyncGenerator<string>
}

async gen fn all_names(names: string[]) yield string {
  yield* names;
}

parallel async fn play(scores: Scores, name: string) -> void ! TaskError {
  for points in 1..=3 {
    scores.add(name, points).await;
  }
}

let (total, names): (int, string[]) = (0, []);
{
  using bridge = Bridge.new();
  let scores = Scores {
    add: bridge.expose(async (name: string, points: int) => {
      total += points;
      names.push(name);
      total
    }),
    names: bridge.stream(() => all_names(names))
  };
  (play(scores, "Ana"), play(scores, "Luis")).await!;
}
console.log(total, names.length);
```

```text
12 6
```

- **Lo que entra y sale** no cambia nunca, o pone orden en sus propios cambios, como un `Atomic`. Un `User` que puede cambiar da **C340**: envía `user.to_readonly()`.
- **Un error** de la función llega a quien la llama. Si la función misma se rompe, se detiene su propio hilo.
- **Después de cerrar**, las llamadas que empezaron reciben su respuesta. Un `parallel` que llama más tarde se detiene, y quien lo espera recibe un `TaskError`.
- **`limit: 1`** ejecuta una llamada cada vez. Sin él, puede entrar otra mientras una espera en un `.await`.
- **`stream`** da un generador. Espera a un lector lento, y se cierra cuando el lector sale de su `for`.

## Avisar a todos los hilos

Un mensaje de un `Channel` llega a un solo receptor. Un mensaje de un `Topic` llega a todos los suscritos.

```peak
from "std/sync" import { Channel, Topic };

parallel async fn listen(chat: Topic<string>, ready: Channel<bool>, name: string) -> string ! TaskError {
  using messages = chat.subscribe();
  ready.send(true).await!;
  let text = name;
  for message.await in messages {
    text += " " + message;
  }
  text
}

let chat = Topic<string>.new();
let ready: Channel<bool> = Channel.new(2);
let (ana, luis) = (listen(chat, ready, "Ana:"), listen(chat, ready, "Luis:"));
for _ in 0..2 {
  const _ = ready.receive().await;
}
chat.send("hello").await!;
chat.send("bye").await!;
chat.close();
console.log(ana.await!);
console.log(luis.await!);
```

```text
Ana: hello bye
Luis: hello bye
```

- **Solo desde ahora.** Un mensaje llega a quien ya está suscrito, y por eso este programa espera a los dos antes de enviar.
- **Un suscriptor lento** hace esperar a `send`, así que nadie pierde mensajes. Con `subscribe(keep: 10, drop_old: true)` solo guarda los últimos, y `missed()` dice cuántos se perdieron.
- **Cerrar el topic** termina cada `for` después de los mensajes que quedan. Cerrar una suscripción deja el topic.
- **Los mensajes** no cambian nunca, y una suscripción es del hilo que la creó.

## Inspeccionar un fallo antes de extraer el valor

Incluso una función con una sola operación aritmética necesita un tipo de error. Aquí un cálculo divide por cero. El otro todavía puede entregar su valor.

```peak
parallel async fn ratio(sum: int, count: int) -> int ! TaskError {
  return sum / count;
}

let missing = ratio(1, 0);
let other = ratio(18, 3);
console.log(missing.await.is_err());
console.log(other.await!);
```

```text
true
6
```

La tarea informa de la interrupción mediante `TaskError.Stopped(message)`. El mensaje indica dónde ocurrió el fallo. Escribir `missing.await!` detendría al llamador antes de imprimir la segunda respuesta. Inspecciona el resultado si quieres aprovechar los demás trabajos.

Para un error de dominio, como un bloque vacío, incluye en tu tipo de error una variante que contenga `TaskError` e implementa `From<TaskError>`. Así puedes distinguir datos inválidos, fallos de ejecución y cancelaciones.

Una tarea paralela puede recibir una solicitud de cancelación incluso en un bucle sin `.await`. El entorno comprueba el bucle y puede ejecutar el cierre de recursos adquiridos con `using`. Espera a `job.cancel().await` antes de reutilizar esos recursos. Si ya había terminado, la tarea conserva el resultado original. La cancelación deja intactas las escrituras que ya llegaron al sistema operativo.
