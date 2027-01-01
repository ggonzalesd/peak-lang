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
from "std/console" import { console };

parallel async fn normalize(samples: int[]) -> int[] ! TaskError {
  let own = samples;
  own.sort();
  return own;
}

let input = [8, 2, 4];
let job = normalize(input);
input.push(1);
let sorted = job.await!;
console.log(input.map(n => "{n}").join(","))!;
console.log(sorted.map(n => "{n}").join(","))!;
```

```text
8,2,4,1
2,4,8
```

La tarea recibe una instantánea **al llamar a la función**. Esperarla más tarde conserva esa entrada. La ordenación solo afecta a la lista de la tarea. Por eso el resultado tiene tres elementos y la lista original conserva su orden con un `1` al final.

Prueba a sustituir `own.sort();` por `samples.sort();`. Peak emite **C347** porque quien llamó a la función no podría observar ese cambio en el parámetro. La variable local `let own = samples;` aclara la intención de modificar la copia. La separación de los datos ya ocurrió durante la llamada.

Esto importa al medir el rendimiento. Si envías la grabación completa a cada tarea para que inspeccione un tramo pequeño, puedes acabar moviendo los mismos datos muchas veces. Pasa solo el bloque que necesita cada tarea. La máquina virtual puede compartir internamente datos inmutables, como un registro que solo contiene texto y enteros. Basa tu código en el valor y en su inmutabilidad, ya que la máquina también puede copiar valores pequeños.

## Limitar la cantidad de trabajo simultáneo

En un bloque con las muestras `3` y `4`, la suma de cuadrados es `3 * 3 + 4 * 4 = 25`. Cada bloque se puede evaluar de manera independiente. Sumar los tres resultados parciales da la misma respuesta que recorrer toda la grabación en un único bucle.

```peak
from "std/console" import { console };
from "std/task" import { all_limit };

parallel async fn energy(samples: int[]) -> int ! TaskError {
  let total = 0;
  for sample in samples {
    total += sample * sample;
  }
  return total;
}

let blocks = [[3, 4], [2, 2], [0, 1, 2]];
let values = all_limit(blocks, 2, block => energy(block)).await!;
for (index, value) in values.enumerate() {
  console.log("{index}: {value}")!;
}
console.log("total: {values.reduce(0, (a, b) => a + b)}")!;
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
| **C345** | Un valor pertenece a un bucle de eventos, por ejemplo una `Task`, una función o un lector de archivos | Pasa el dato ya resuelto, un enum que describa la operación o la ruta del archivo |
| **C346** | La tarea accede a un `let` global o a un objeto global mutable, incluso desde una función auxiliar | Pasa un argumento o usa una constante global inmutable |
| **C347** | Un método o asignación modifica la copia a través de un parámetro | Dale un nombre local a la copia y devuelve el valor nuevo |

Por ejemplo, `const samples = [3, 4];` permite cambiar el contenido de la lista. Sustituir el `let` global por `const` deja pendiente el problema **C346**. Pasa la lista como argumento. Si la tarea es responsable de un archivo, ábrelo y ciérralo en esa misma tarea. Así el recurso permanece en el bucle de eventos que lo usa.

## Inspeccionar un fallo antes de extraer el valor

Incluso una función con una sola operación aritmética necesita un tipo de error. Aquí un cálculo divide por cero. El otro todavía puede entregar su valor.

```peak
from "std/console" import { console };

parallel async fn ratio(sum: int, count: int) -> int ! TaskError {
  return sum / count;
}

let missing = ratio(1, 0);
let other = ratio(18, 3);
console.log(missing.await.is_err())!;
console.log(other.await!)!;
```

```text
true
6
```

La tarea informa de la interrupción mediante `TaskError.Stopped(message)`. El mensaje indica dónde ocurrió el fallo. Escribir `missing.await!` detendría al llamador antes de imprimir la segunda respuesta. Inspecciona el resultado si quieres aprovechar los demás trabajos.

Para un error de dominio, como un bloque vacío, incluye en tu tipo de error una variante que contenga `TaskError` e implementa `From<TaskError>`. Así puedes distinguir datos inválidos, fallos de ejecución y cancelaciones.

Una tarea paralela puede recibir una solicitud de cancelación incluso en un bucle sin `.await`. El entorno comprueba el bucle y puede ejecutar el cierre de recursos adquiridos con `using`. Espera a `job.cancel().await` antes de reutilizar esos recursos. Si ya había terminado, la tarea conserva el resultado original. La cancelación deja intactas las escrituras que ya llegaron al sistema operativo.
