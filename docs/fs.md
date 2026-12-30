# Archivos y rutas en Cauce

## Escritura y creación

`fs.writeText(path, text)` crea un archivo nuevo. Si el destino existe,
devuelve un IoError y conserva el contenido anterior. La creación debe ser
exclusiva incluso cuando dos tareas intentan crear la misma ruta a la vez.
Comprobar la existencia antes de escribir dejaría una carrera entre ambas.

```ts
import { fs } from "std/fs";

fs.writeText("notes.txt", "Primera entrada").await?;
fs.appendText("notes.txt", "\nSegunda entrada").await?;
fs.writeText("notes.txt", "Reinicio", overwrite: true).await?;
```

overwrite permite reemplazar el contenido. Quedan pendientes las garantías
ante escrituras parciales y la política de appendText si falta el archivo.

## Lectura y recorrido

```ts
import { fs } from "std/fs";
import { console } from "std/console";

let text = fs.readText("settings.json").await catch err {
    match err {
        IoError.NotFound => "{}",
        _ => fail err,
    }
};

for await? line in fs.lines("server.log") {
    if line.contains("ERROR") {
        console.log(line)?;
    }
}
```

lines abre el archivo al iniciar el recorrido. Lo cierra al agotarse y
al salir por break, return o propagación de un fallo. Usa el protocolo
AsyncIterator<string, IoError> que también emplea stdin.lines().

| Operación de std/fs | Resultado tras .await? |
| --- | --- |
| readText(path) | string |
| readBytes(path) | u8[] |
| writeText(path, text, overwrite: false) | void |
| appendText(path, text) | void |
| copy(from, to) | void |
| move(from, to) | void |
| remove(path) | void |
| createDir(path, parents: true, existOk: true) | void |
| metadata(path) | Metadata |

Las operaciones de la tabla admiten errores IoError. Los argumentos con
nombre muestran opciones de llamada. La política de reemplazo de copy y
move sigue abierta.

## Rutas

Path es un struct inmutable. Path.new une segmentos según la plataforma.
La llamada dir.join(name) devuelve una nueva ruta con el segmento añadido.
Las operaciones de archivos aceptan tanto string como Path. Consultar las
partes de una ruta se resuelve sin acceder al sistema de archivos.

```ts
import { Path } from "std/path";
import { fs } from "std/fs";
import { console } from "std/console";

let file = Path.new("src", "users", "profile.cau");
console.log(file.name, file.stem)?;  // profile.cau profile
console.log(file.extension)?;        // Some("cau")
console.log(file.parent)?;           // Some con la ruta del directorio

for await? entry in fs.walk("src", recursive: true) {
    if entry.isFile() && entry.path.extension == Some("cau") {
        console.log(entry.path)?;
    }
}
```

## Variante síncrona propuesta

Probar un módulo separado para las llamadas que bloquean el hilo.
La sintaxis de alias de importación queda pendiente de revisión.

```ts
import { fs } from "std/fs";
import { fs as blocking } from "std/fs/sync";

let a = fs.readText("a.txt").await?;
let b = blocking.readText("b.txt")?;
```
