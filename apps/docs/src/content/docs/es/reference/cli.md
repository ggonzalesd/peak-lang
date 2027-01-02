---
title: "Línea de comandos"
description: "Elige un comando para archivos fuente, bytecode, paquetes y comprobaciones automáticas."
order: 50
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/hello.peak
  - tests/examples/basics/hello.out
  - tests/packages.sh
  - tests/run.sh
  - crates/cli/src/help.rs
  - crates/cli/src/commands.rs
  - crates/cli/src/testing/mod.rs
---

Ejecuta `peak help` para consultar los comandos del binario que tienes instalado. Usa `peak help test` o `peak help build` para ver una operación concreta.

## Del código fuente al bytecode

Usa el archivo del [primer programa](../../guide/first-program/).

```sh
peak check stock.peak
peak stock.peak -o stock.peakc
peak check stock.peakc
peak stock.peakc
```

La primera comprobación lee el código y las importaciones. La segunda valida el bytecode generado. Solo el último comando ejecuta el ejemplo e imprime `3 x 8 = 24`. Vuelve a compilar tras editar el código fuente. Ejecutar el bytecode guardado usa la versión que compilaste.

## Elige una comprobación

| Comando | Qué te dice |
| --- | --- |
| `peak check app.peak` | Si el archivo, las importaciones y las pruebas pasan las comprobaciones estáticas |
| `peak check .` | Qué archivos del árbol tienen diagnósticos. Omite directorios ocultos y vendor |
| `peak fmt app.peak` | Imprime el texto formateado y conserva el archivo original |
| `peak fmt --check .` | Enumera los archivos que requieren formato y falla si encuentra alguno |
| `peak test --ci` | Ejecuta las pruebas y detecta un `.only` accidental |

El análisis de tipos no evalúa la división. Por ejemplo, `let x = 1 / 0;` pasa la comprobación en esta versión y falla al ejecutarse. Usa [una prueba](../../guide/testing/) para el comportamiento que depende de valores.

## Trabaja con paquetes

Usa `peak init demo` para crear un paquete, entra al directorio y ejecuta `peak run`. Dentro de un espacio de trabajo, `peak run api -- --port 80` elige el miembro api y le pasa los argumentos restantes.

Usa `peak build` para un ordenador sin `peak`. Pone el programa y sus paquetes en un solo ejecutable, `build/<nombre>`. En la raíz de un espacio de trabajo construye todos los programas, y `peak build api -o server` construye uno. Para elegir el lugar de un paquete, escribe `output` en su `peak.toml`:

```toml
[build]
output = "dist/server"
```

| Objetivo | Comando |
| --- | --- |
| Añadir una dependencia | `peak add <source>` |
| Descargar las versiones de peak.lock | `peak install` |
| Elegir versiones nuevas deliberadamente | `peak update [name]` |
| Copiar las dependencias a vendor | `peak vendor` |

## Interpreta el código de salida

Cero indica éxito. Un comando ejecutado que falla devuelve 1. Un comando inválido devuelve 2. Las advertencias por sí solas permiten que `peak check` termine con éxito.
