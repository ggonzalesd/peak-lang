# Biblioteca estándar y paquetes externos para scripts

Estos ejemplos exploran contratos pendientes. Cada fragmento se lee por
separado. Los nombres de los errores y las extensiones de sintaxis son
tentativos. El [borrador del lenguaje](lenguaje.md) recoge las reglas vigentes.

## cli, paquete externo

[std/process](scripts.md) expone process.args. El paquete cli interpreta los
argumentos, genera la ayuda y expone una descripción pública del comando.
Un script puede leer process.args directamente sin instalar paquetes.

```ts
import { cli } from "cli";
import { console } from "std/console";

@cli.command(name: "serve", description: "Inicia el servidor")
struct Args {
    @cli.option(short: "p", help: "Puerto de escucha")
    port: u16 = 8080,
    verbose: bool = false,
    config: Option<string>,
}

let parsed = cli.parse<Args>()?;
let args = parsed catch {
    console.log(cli.help<Args>())?;
    return 0;
};
console.log(args.port)?;
```

Probar parse<Args>() con retorno Option<Args> ! CliError. El primer ?
propaga argumentos inválidos. None solicita ayuda y el script decide dónde
imprimirla. La variante parse<Args>(argv) acepta argumentos explícitos para
pruebas. Un -- aislado termina las opciones. Los argumentos posicionales y
los subcomandos requieren un esquema adicional.

| Argumentos | Resultado esperado |
| --- | --- |
| Sin argumentos | Puerto 8080, verbose falso, config ausente |
| --port 3000 --verbose | Puerto 3000, verbose verdadero |
| --port 70000 | Error de rango que identifica --port y u16 |
| --port 0 --port 80 | Error de opción repetida para un campo escalar |
| --help | Ok(None) |

La versión tipada necesita inspeccionar campos, sus tipos y valores por
defecto y construir un struct. Probar primero un esquema explícito si la
reflexión de compilación se aplaza. Compartir esa capacidad con std/json.

### Metadatos y extensiones

cli.describe<Args>() consulta durante la compilación los nombres, tipos,
valores por defecto y atributos. El lector, la ayuda y las extensiones
comparten ese esquema. @cli.command describe el comando. @cli.option es
opcional y permite personalizar una opción. Por ejemplo, -p y --port
identifican el mismo campo. @cli.positional marca un argumento por posición.
Estos atributos conservan la firma del constructor.

Probar un paquete independiente para generar autocompletado. Un generador
de documentación también podría consumir la misma descripción.

```ts
import { completion } from "completion";

let command = cli.describe<Args>();
let script = completion.generate(command, shell: "zsh")?;
```

El ejemplo presupone los imports y el tipo Args del script anterior.
Generar el texto del script y activarlo en el shell son pasos separados.

### Integración con validate

El paquete externo validate puede transformar el constructor durante la
compilación. En este ejemplo la firma resultante de Args.new devuelve
Args ! ValidationError. La comprobación se ejecuta al construir la instancia.

```ts
import { validate } from "validate";
import { cli } from "cli";

@cli.command(name: "serve")
@validate
struct Args {
    @cli.option(short: "p")
    @validate.range(min: 1024, max: 65535)
    port: u16 = 8080,
}

let parsed = cli.parse<Args>()?;
```

Para este Args se propone que parse devuelva
`Option<Args> ! (CliError | ValidationError)`. Con --port 70000 falla la
conversión a u16. Con --port 80 falla la validación de Args.new. La opción
--help devuelve Ok(None) antes de construir el objeto. Queda por definir
cómo deducir los errores del constructor en una firma genérica.

## std/test

```ts
import { test } from "std/test";
import { assert } from "std/assert";
import { cli, CliError } from "cli";

struct Args { port: u16 = 8080 }

fn checkPort() -> void ! CliError {
    let parsed = cli.parse<Args>(["--port", "3000"])?;
    if let Some(args) = parsed {
        assert(args.port == 3000);
        return;
    }
    assert(false);
}

test("Puerto explícito", checkPort);
```

Para cauce test, descubrir archivos *.test.cau y ejecutar cada caso en un
proceso aislado si se conserva la semántica actual de panic. Un error
propagado falla el caso e imprime su traza. Una prueba async termina al
esperar su tarea. Queda por definir el registro de pruebas sin repetir
efectos del nivel superior al iniciar cada proceso.

## std/log

```ts
import { log } from "std/log";

log.info("Servidor iniciado", json { "port": 8080 })?;
log.warn("Reintento", json { "attempt": 2 })?;
```

Empezar con debug, info, warn y error. Usar stderr por defecto para que
stdout siga disponible para datos. Probar un destino configurable por
instancia y un formato JSON por línea. Una operación de escritura puede
fallar con IoError. Evitar que el registro de un error sustituya por
accidente el fallo que se estaba diagnosticando. Definir una política para
campos sensibles junto con [std/crypto](crypto.md).

## std/encoding

```ts
import { hex, base64, base64url } from "std/encoding";
import { bytes } from "std/bytes";

let data = bytes.utf8("Ana");
let encoded = hex.encode(data);          // "416e61"
let restored = hex.decode(encoded)?;     // [65, 110, 97]
let text = base64.encode(data);          // "QW5h"
let token = base64url.encode(data);
```

Las funciones encode aceptan Slice<u8> y devuelven string. decode devuelve
u8[] ! EncodingError con posición del dato inválido. Probar Base64 con
relleno y Base64 URL sin relleno por defecto. Documentar si se admiten
espacios y formatos alternativos. std/bytes controla la validación UTF-8.

## std/string

```ts
import { console } from "std/console";

let text = "👩‍💻";
for part in text.graphemes() {
    console.log(part)?;
}
```

Probar tres recorridos explícitos. Para esta secuencia, graphemes entrega
un grupo, scalars entrega tres valores Unicode y bytes entrega once bytes
UTF-8. Mantener abiertas las unidades de length y text[i]. Un recorrido
por grafemas puede requerir examinar varios valores por elemento.

Probar trim, split, contains, replace y normalize. Para comparar texto
normalizado, comprobar que la letra é precompuesta y la secuencia e seguida
de acento combinante coinciden al normalizar ambas a NFC. Definir si la
igualdad ordinaria compara la secuencia exacta.

## std/regex

```ts
import { console } from "std/console";
import { Regex } from "std/regex";

let route = Regex.compile("^/users/([0-9]+)$")?;
if let Some(hit) = route.find("/users/42") {
    let id = hit.group(1)!;
    console.log(id)?;
}
```

Distinguir patrón inválido de búsqueda sin coincidencia. Probar capturas
por nombre, findAll y replace. Indicar las unidades de los rangos. Si se
usan bytes, ofrecer hit.text para evitar indexar manualmente una cadena.
Definir cómo avanza findAll tras una coincidencia vacía. Queda pendiente
elegir motor, límites de trabajo y sintaxis de capturas.

## std/math y std/random

```ts
import { assert } from "std/assert";
import { math } from "std/math";
import { Random } from "std/random";

let distance = math.hypot(3.0, 4.0);  // 5.0
let a = Random.seeded(42);
let b = Random.seeded(42);
let first = a.int(1..=6)?;
let second = b.int(1..=6)?;
assert(first == second);
```

Para math, empezar con min, max, clamp, abs, sqrt, hypot y round.
Probar abs con el mínimo i64 y sqrt con valores negativos antes de fijar
sus errores. Para random, cada instancia conserva su estado. Un intervalo
vacío devuelve error. Decidir si una semilla conserva la secuencia entre
versiones. Para tokens usar [std/crypto](crypto.md).

## std/archive

```ts
import { ZipReader } from "std/archive";
import { console } from "std/console";

using archive = ZipReader.open("build.zip").await?;
for await? entry in archive.entries() {
    console.log(entry.name)?;
}
```

Separar inspección y extracción. Probar copiar una entrada a un AsyncWriter
con un límite de bytes descomprimidos. Para extracción a disco, comprobar
rutas absolutas, escapes por .., enlaces y destinos preexistentes. Aplicar
límites al total emitido y al número de entradas. Probar TAR sobre un lector
secuencial y ZIP con acceso a posiciones del archivo. Definir si avanzar
el iterador invalida la entrada previa.

## std/sync

```ts
import { console } from "std/console";
import { Channel } from "std/sync";

let (sender, receiver) = Channel<int>.new(capacity: 2);
sender.send(10).await?;
sender.send(20).await?;
sender.close();

for await value in receiver {
    console.log(value)?;
}
```

Probar un canal con un emisor y un receptor. Al llenarse, send espera espacio.
Tras cerrar el emisor, se consumen los elementos pendientes y luego llega
None. Si el receptor se cierra, los envíos pendientes deben despertar con
un error. Definir el punto en que la cancelación deja de retirar un envío.
Empezar con int para aislar las reglas de transferencia entre hilos.

Para Mutex<T> probar una sección síncrona sin .await y sin referencias
mutables que escapen. Para Semaphore probar un permiso gestionado por using.

```ts
using permit = slots.acquire().await?;
return fetchUser(id).await?;
```

Un semáforo limita cuántas tareas entran. Un canal acotado limita cuántos
mensajes esperan. Los dos límites pueden coexistir en un servidor.

## Pruebas de integración para el diseño

1. Ejecutar la misma validación de argumentos en un script y en una prueba
   con argv explícito. Comparar el diagnóstico con la ayuda generada.
2. Leer nombres de un ZIP con Unicode, filtrarlos con regex y escribir
   eventos JSON en stderr sin mezclar el informe de stdout.
3. Repetir una simulación con semilla fija y varias tareas. Asignar a cada
   tarea su propio generador para que el orden de ejecución conserve el resultado.
4. Cancelar un consumidor con el canal lleno y comprobar que el productor
   puede terminar y los permisos de semáforo se recuperan.
