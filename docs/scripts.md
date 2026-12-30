# Scripts y acceso al sistema

El archivo de entrada actúa como main implícito. Admite .await y return
en el nivel superior. Llegar al final o ejecutar `return;` entrega código 0.
`return 2;` entrega código 2 tras ejecutar los defer pendientes. Dentro de
una función, return devuelve el resultado a su llamador. En un módulo
importado, un return en el nivel superior es un error de compilación.

## std/process y std/env

```ts
import { process } from "std/process";
import { env } from "std/env";
import { console } from "std/console";

if process.args.length == 0 {
    console.error("Uso: cauce build.cau <modo>")?;
    return 2;
}

let mode = process.args[0]!;
let output = env.get("BUILD_DIR") catch "dist";
console.log("Compilando en modo {mode} hacia {output}")?;
```

Al ejecutar `cauce build.cau release`, process.args contiene ["release"].
process.script identifica la ruta del script de entrada. env.get devuelve
Option<string>. Una variable presente con valor vacío produce Some("").
Se prevé que process gestione el directorio de trabajo y los procesos hijos,
y que env permita listar y modificar variables de entorno.

## std/os

```ts
import { os, Platform, Arch } from "std/os";
import { fs } from "std/fs";
import { console } from "std/console";

if os.platform == Platform.Linux {
    console.log("Linux")?;
}

if os.arch == Arch.Arm64 {
    console.log("ARM de 64 bits")?;
}

let dir = os.configDir("cauce")?;
let file = dir.join("settings.json");
fs.createDir(dir, parents: true, existOk: true).await?;
fs.writeText(file, "{}", overwrite: false).await?;
```

| Operación | Tipo | Significado |
| --- | --- | --- |
| os.platform | Platform | Sistema operativo de ejecución |
| os.arch | Arch | Arquitectura del ejecutable de Cauce |
| os.tempDir() | Path | Directorio temporal predeterminado |
| os.homeDir() | Path ! OsError | Directorio personal del usuario |
| os.configDir(app) | Path ! OsError | Configuración de la aplicación |
| os.dataDir(app) | Path ! OsError | Datos persistentes de la aplicación |
| os.cacheDir(app) | Path ! OsError | Datos regenerables de la aplicación |
| os.availableCpuCount() | int ! OsError | Estimación de procesadores lógicos disponibles para el proceso |

Platform y Arch son enums. Las consultas de directorios devuelven rutas
según la plataforma. La creación corresponde a [std/fs](fs.md). En el ejemplo,
existOk permite reutilizar un directorio existente. Si el archivo ya existe,
writeText falla y conserva el contenido anterior.

## std/assert

```ts
import { assert } from "std/assert";

let a = [10, 20, 30];
let b = a.clone();
assert(a == b);
assert(!(a is b));
```

assert evalúa la condición una sola vez. Si resulta falsa, provoca panic
con la ubicación de la comprobación. Queda por elegir entre capturar los
operandos desde el compilador y ofrecer assert.equal(a, b) para mostrar
los valores y la primera diferencia.
