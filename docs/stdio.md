# Entrada y salida en Cauce

Propuesta abierta. El objetivo es que un script breve resulte cómodo y que
un programa que produce datos para otro proceso controle exactamente su salida.

## Alternativas

| Interfaz | Ejemplo | Consecuencia |
| --- | --- | --- |
| Funciones globales | `print(value);` | Breve, pero el destino queda implícito y ocupa nombres globales. |
| Solo flujos | `stdout.writeLine(text)?;` | Control explícito de formato y errores incluso para depurar. |
| Consola y flujos | `console.log(value)?;` o `stdout.writeLine(text)?;` | Permite elegir entre inspeccionar valores y escribir datos exactos. |

Recomiendo la tercera. Ambos módulos se importan explícitamente.

## std/console

```ts
from "std/console" import { console };

let user = json { "name": "Ana", "active": true };
console.log("User", user)?;
console.error("Missing avatar")?;
```

log escribe en stdout y error en stderr. Aceptan varios valores, los separan
con un espacio y terminan la línea. Las cadenas se muestran sin comillas.
Las estructuras se inspeccionan para lectura humana. El formato puede cambiar
entre versiones. Ambos devuelven `void ! IoError`. El compilador exige manejar el error.
Con `console.log(value)?;` se propaga y con `console.log(value)!;` se provoca
panic si falla la escritura. También se puede resolver con catch.

## std/io

```ts
from "std/io" import { stdin, stdout, stderr };
from "std/json" import { parse, encode };

let count = 0;
for await? line in stdin.lines() {
    let value = parse(line)?;
    stdout.writeLine(encode(value)?)?;
    count += 1;
}
stdout.flush()?;
stderr.writeLine("Processed {count} records")?;
```

Este filtro acepta un documento JSON por línea. Si falla una línea, las
anteriores pueden haberse escrito. El resumen va a stderr para que otro
programa pueda leer stdout como JSON. Una línea vacía es una entrada real
y en este ejemplo produce un error de parseo.

| Operación | Contrato propuesto |
| --- | --- |
| `async readLine() -> Option<string> ! IoError` | Lee UTF-8 sin LF ni CRLF final. Some("") indica línea vacía y None indica fin de entrada. |
| `async gen lines() -> string ! IoError` | Repite readLine hasta None. Entrega también la última línea sin salto. |
| `write(text: string) -> void ! IoError` | Escribe UTF-8 sin añadir separadores. |
| `writeLine(text: string) -> void ! IoError` | Añade un LF. |
| `flush() -> void ! IoError` | Envía los datos pendientes al destino. |
| `isTerminal() -> bool` | Permite detectar redirecciones antes de mostrar un prompt. |

La consola y los escritores explícitos comparten los búferes de cada destino
para preservar el orden. Las escrituras síncronas pueden bloquear otras
tareas si el consumidor es lento. Queda abierta una API asíncrona para grandes
volúmenes y una interfaz binaria para datos que no sean texto UTF-8.

## Interacción

```ts
from "std/io" import { stdin, stderr };

if stdin.isTerminal() && stderr.isTerminal() {
    stderr.write("Name: ")?;
    stderr.flush()?;
}

if let Some(name) = stdin.readLine().await? {
    stderr.writeLine("Hello, {name}")?;
}
```

Un futuro `console.prompt("Name: ").await?` podría encapsular la escritura,
el vaciado y la lectura. Conservaría Option<string> y los errores de E/S.
Antes de incorporarlo conviene decidir cómo se comporta al redirigir la entrada.
