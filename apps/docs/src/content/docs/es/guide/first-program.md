---
title: "Primer programa"
description: "Escribe un script, sigue un valor por el compilador y descubre por qué la impresión termina en un signo de exclamación."
order: 20
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/hello.peak
  - tests/examples/basics/hello.out
  - tests/language/values.test.peak
  - tests/errors/results.peak
  - crates/check/src/expressions/names.rs
  - crates/cli/src/help.rs
---

¿Cuántas piezas hay en tres cajas de ocho? Guarda este programa en `stock.peak`. El archivo es el punto de entrada. Peak ejecuta las sentencias de nivel superior en orden.

```peak
from "std/console" import { console };

let boxes = 3;
let per_box = 8;
let pieces = boxes * per_box;
console.log("{boxes} x {per_box} = {pieces}")!;
```

## Comprueba y ejecuta

```sh
peak check stock.peak
peak stock.peak
```

La comprobación lee las importaciones y verifica los tipos sin imprimir el inventario. La ejecución muestra **3 x 8 = 24**. Si compilaste desde el código fuente y no añadiste Peak al PATH, usa `./build/peak` desde la raíz del repositorio.

## Lee el programa en tres pasos

1. `from` elige el módulo de consola y `import` introduce el nombre `console` en este archivo. Aquí las llaves seleccionan nombres.
2. El compilador infiere dos enteros. El producto se calcula antes de la llamada. Dentro de una cadena, las llaves insertan los valores en el texto.
3. `console.log` escribe una línea y devuelve un resultado. El `!` final detiene el programa si falla la escritura. El punto y coma cierra la sentencia.

## Aprende de un diagnóstico

Quita el último `!` y ejecuta `peak check stock.peak`. C285 pide que manejes el resultado. Recupera el signo, cambia `boxes` a 5 y predice la salida antes de volver a ejecutar.

## Elige un recorrido

- **Aprender el lenguaje** — Empieza por [variables](../bindings/), sigue con [funciones](../functions/) y [control de flujo](../control-flow/).
- **Leer código ajeno** — Compara [valores ausentes](../options/) con [errores](../errors/) para entender `?`, `!` y `catch`.
- **Organizar un proyecto** — Separa archivos con [módulos](../modules/) y comprueba el comportamiento con [pruebas](../testing/).
- **Coordinar trabajo** — Empieza por [tareas](../tasks/) y continúa con [cálculo paralelo](../parallel/).
