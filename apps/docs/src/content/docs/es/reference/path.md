---
title: "std/path"
description: "Predice cómo combina Peak los segmentos, resuelve directorios superiores y separa el nombre de un archivo."
order: 40
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/modules/files.peak
  - tests/language/path.test.peak
  - libs/std/path/index.peak
---

El objeto `path` procesa cadenas con el separador `/`. Una ruta puede normalizarse aunque no exista en disco.

## Unir y normalizar

```peak
from "std/console" import { console };
from "std/path" import { path };

let file = path.join("reports/daily", "../sales.test.csv");
console.log(file)!;
console.log(path.stem(file))!;
console.log(path.extension(file) catch "unknown")!;
```

La salida, una línea por llamada, es `reports/sales.test.csv`, `sales.test`, `csv`.

`join(first, second)` coloca una barra entre las dos partes y llama a `normalize`. Si una parte está vacía normaliza la otra. Una barra inicial en la segunda parte **no** reemplaza una primera parte con contenido.

| Expresión | Resultado | Motivo |
| --- | --- | --- |
| `path.join("out", "/a")` | `"out/a"` | Las barras repetidas se reducen a una |
| `path.normalize("a/../../b")` | `"../b"` | Queda un nivel superior sin resolver |
| `path.normalize("/../b")` | `"/b"` | Una ruta absoluta conserva su raíz |
| `path.normalize("a/..")` | `"."` | La ruta relativa queda vacía |

## Extraer un componente

- `name("logs/api/")` devuelve `"api"`. La raíz tiene el nombre vacío.
- `stem("a.test.peak")` devuelve `"a.test"`. Solo quita la última extensión.
- Tanto `extension(".gitignore")` como `extension("v1.2/Makefile")` devuelven `None`. Solo importa el último componente.
- `parent("/etc")` devuelve `Some("/")`. Tanto `parent("/")` como `parent("main.peak")` devuelven `None`.
- `is_absolute("/etc")` devuelve `true`. La misma llamada con `"etc"` da `false`.

## Cuando una ruta sale de una carpeta

`path.join("uploads", "../draft")` produce `"draft"`. Si necesitas que el archivo quede dentro de uploads, unir los nombres por sí solo no lo garantiza. Una operación de texto tampoco puede averiguar a dónde apunta un enlace simbólico.
