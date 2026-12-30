# Biblioteca estándar y paquetes externos para scripts

Estos ejemplos exploran contratos pendientes. Cada fragmento se lee por
separado. Los nombres de los errores y las extensiones de sintaxis son
tentativos. El [borrador del lenguaje](lenguaje.md) recoge las reglas vigentes.

## cli, paquete externo

[std/process](scripts.md) expone process.args. El paquete cli interpreta los
argumentos, genera la ayuda y expone una descripción pública del comando.
Un script puede leer process.args directamente sin instalar paquetes.

```ts
from "cli" import { cli };
from "std/console" import { console };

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
from "completion" import { completion };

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
from "caux/validate" import { validate };
from "cli" import { cli };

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

## caux/validate y tipos propios

Propuesta de sintaxis nominal pendiente de distinguir de los alias.
ProductId y UserId serían incompatibles aunque ambos representen enteros.

```cau
from "caux/validate" import { validate };

type ProductId = int;
type UserId = int;

@validate(min: 0)
type Stock = int;

@validate
struct Product {
    id: ProductId,
    @validate.minLength(1)
    name: string,
    stock: Stock,
}
```

El decorador transforma el constructor al compilar. En ejecución,
`Stock.new(-5)` falla con ValidationError. Product.new comprueba el nombre
y las reglas que dependan de varios campos. Los campos sujetos a esas reglas
son de solo lectura y se cambian construyendo una copia validada. Con acceso
mutable se admite `product.stock = Stock.new(8)?;` porque Stock garantiza
su propia restricción.

## std/test

```ts
from "std/test" import { test };
from "std/assert" import { assert };
from "cli" import { cli, CliError };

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

Probar dos entradas de registro, test(name, callback) y test.asyncCase(name,
callback). La segunda espera la tarea devuelta. Ambas aceptan funciones
infalibles y funciones con error tipado. Un error propagado falla el caso
con su traza. El runner imprime el resumen y termina con código distinto
de cero si algún caso falla.

Para la primera versión, cauce test descubre archivos *.test.cau. Un proceso
por archivo permite registrar las funciones una vez. El coste es que un panic
interrumpe los casos restantes de ese archivo. Para ejecutar todos, probar
un proceso por caso con funciones identificadas al compilar. Evitar repetir
efectos del nivel superior exige restringir el registro o separar inicialización
y descubrimiento. Esta decisión afecta al diseño de módulos.

Caso de prueba: tres casos, el primero propaga un error, el segundo provoca
panic y el tercero escribe un marcador. Verificar si el informe diferencia
fallo, aborto y caso pendiente.

## std/log

```ts
from "std/log" import { log };

log.info("Servidor iniciado", json { "port": 8080 })?;
log.warn("Reintento", json { "attempt": 2 })?;
```

Probar debug, info, warn y error en orden de gravedad. Cada operación devuelve
void ! IoError. log usa stderr y formato de texto. Para evitar configuración
global mutable entre pruebas, ofrecer instancias independientes.

```ts
from "std/log" import { Logger, Level, Format };
from "std/io" import { stderr };

let audit = Logger.new(stderr, level: Level.Warn, format: Format.Json);
audit.info("Inicio")?;
audit.warn("Reintento", json { "attempt": 2 })?;
```

El primer mensaje se filtra y el segundo genera una línea JSON. Los campos
del usuario se agrupan bajo fields para impedir que reemplacen level o message.
Probar que dos tareas escriban líneas completas sin intercalar fragmentos.
Definir una política para campos sensibles junto con [std/crypto](crypto.md).

## std/encoding

```ts
from "std/encoding" import { hex, base64, base64url };
from "std/bytes" import { bytes };

let data = bytes.utf8("Ana");
let encoded = hex.encode(data);          // "416e61"
let restored = hex.decode(encoded)?;     // [65, 110, 97]
let text = base64.encode(data);          // "QW5h"
let token = base64url.encode(data);
```

| Operación | Retorno propuesto |
| --- | --- |
| encode(data: Slice<u8>) | string |
| decode(text: string) | u8[] ! EncodingError |

Aceptar arrays y listas mediante una vista de lectura. Probar decodificación
estricta con posición en bytes desde cero. Hex admite ambos casos y emite
minúsculas. Base64 exige relleno cuando corresponde. Base64 URL omite el
relleno. Rechazar espacios internos. std/bytes valida UTF-8 al convertir
el resultado a texto.

| Entrada | Operación | Resultado |
| --- | --- | --- |
| "41ff" | hex.decode | [65, 255] |
| "4g" | hex.decode | Error en el byte 1 |
| "QQ==" | base64.decode | [65] |
| "QQ" | base64url.decode | [65] |
| "" | Cualquier decode | Lista vacía |

## std/string

```ts
from "std/console" import { console };

let text = "👩‍💻";
for part in text.graphemes() {
    console.log(part)?;
}
```

Probar length como número de grafemas y byteLength como tamaño en UTF-8.
La segmentación puede recorrer la cadena entera. Para consultas por posición
preferir text.graphemeAt(i) con Option<string> y aplazar text[i]. Las
operaciones básicas podrían estar disponibles como métodos de string.
Reservar std/string para normalización y otras operaciones especializadas.

| Recorrido | Valor por paso | Pasos para el ejemplo |
| --- | --- | --- |
| text.graphemes() | string | 1 |
| text.scalars() | u32 | 3 |
| text.bytes() | u8 | 11 |

Probar igualdad exacta de secuencias. Para comparar representaciones
equivalentes, normalizar explícitamente ambas cadenas a NFC. Una prueba
debe comparar é precompuesta con e seguida de acento combinante.
Probar split como Iterator<string> que conserva partes vacías, incluido
el último elemento de "a,b,". Decidir si un separador vacío es válido.

## std/regex

Para patrones fijos se propone [re con prefijo](lenguaje.md#literales-con-prefijo).
Regex.compile permite recibir un patrón durante la ejecución.

```ts
from "std/console" import { console };
from "std/regex" import { Regex };

let route = Regex.compile("^/users/([0-9]+)$")?;
if let Some(hit) = route.find("/users/42") {
    let id = hit.group(1)!;
    console.log(id)?;
}
```

| Operación | Retorno propuesto |
| --- | --- |
| Regex.compile(pattern) | Regex ! RegexError |
| route.find(text) | Option<Match> |
| route.findAll(text) | Iterator<Match> |
| hit.group(index) | Option<string> |
| route.replaceAll(text, replacement) | string |

Los rangos byteStart y byteEnd usan bytes UTF-8 con fin exclusivo. hit.text
devuelve el fragmento coincidente. Un patrón que encuentra un valor Unicode
puede coincidir con parte de un grafema. Tras una coincidencia vacía avanzar
un valor Unicode y permitir una sola coincidencia vacía al final. Ejemplo
de prueba: patrón vacío sobre "é" en posiciones 0 y 2.

La firma de find presupone que los errores del motor se resuelven al compilar
el patrón. Si se elige un motor que puede agotar un presupuesto durante la
búsqueda, revisar la firma para propagar ese fallo. Evaluar std/regex como
paquete externo si su motor complica la distribución del ejecutable en C.

## std/math y std/random

```ts
from "std/assert" import { assert };
from "std/math" import { math };
from "std/random" import { Random };

let distance = math.hypot(3.0, 4.0);  // 5.0
let a = Random.seeded(42);
let b = Random.seeded(42);
let first = a.int(1..=6)?;
let second = b.int(1..=6)?;
assert(first == second);
```

| Operación | Propuesta para probar |
| --- | --- |
| math.abs(i64) | i64 ! MathError. El mínimo i64 da Overflow. |
| math.sqrt(f64) | f64 ! MathError. Un argumento negativo da Domain. |
| math.hypot(f64, f64) | f64. Probar aproximación con tolerancia. |
| math.clamp(value, low, high) | Error si low supera high. |
| rng.int(1..6) | int ! RangeError entre 1 y 5. |
| rng.int(1..=6) | int ! RangeError entre 1 y 6. |

Probar que un rango vacío falle sin consumir estado. Cada Random conserva
su propia secuencia. Garantizar repetibilidad con la misma versión y las
mismas llamadas. Para simulaciones que deban sobrevivir cambios del generador
explorar un algoritmo con versión explícita. Para tokens usar [std/crypto](crypto.md).

## std/archive

```ts
from "std/archive" import { ZipReader };
from "std/console" import { console };

using archive = ZipReader.open("build.zip").await?;
for await? entry in archive.entries() {
    console.log(entry.name)?;
}
```

Probar la separación entre metadatos estables y contenido secuencial.
Una entrada conserva nombre y tamaño declarado tras avanzar el iterador.
Para TAR, leer el contenido antes de avanzar. Para ZIP, permitir reabrir
por identificador de entrada mientras el archivo esté abierto. Dos nombres
iguales pueden identificar entradas distintas.

Probar entry.copyTo(writer, maxBytes: limit).await? con AsyncWriter de
[std/io](red.md). Contar los bytes efectivamente descomprimidos. Al superar
el límite, detener la operación antes de escribir el exceso. El destino puede
haber recibido datos parciales.

Dejar la extracción a disco para una segunda etapa. Probar primero rutas
absolutas, escapes por .., enlaces, destinos preexistentes, límites al total
emitido y al número de entradas. Evaluar ZIP y TAR como paquetes externos
sobre lectores y escritores estándar para mantener pequeño el runtime.

## std/sync

```ts
from "std/console" import { console };
from "std/sync" import { Channel };

let (sender, receiver) = Channel<int>.new(capacity: 2);
sender.send(10).await?;
sender.send(20).await?;
sender.close();

for await value in receiver {
    console.log(value)?;
}
```

Probar un canal con un emisor y un receptor.

| Operación | Contrato |
| --- | --- |
| sender.send(value).await | void ! SendError si se cierra el canal antes de aceptar el mensaje |
| receiver.next().await | Option<T> con entrega en orden de aceptación |
| sender.close() | Termina los envíos y permite consumir lo pendiente |
| receiver.close() | Despierta a los emisores bloqueados con error |

El canal acepta un mensaje al insertarlo en la cola o entregarlo directamente.
Cancelar un envío anterior a ese punto retira la espera. Después de la
aceptación el mensaje permanece entregado aunque se cancele la tarea.
Para probar el bloqueo iniciar el tercer envío con la cola llena y consumir
un elemento antes de esperar la tercera tarea. Empezar con int para aislar
las reglas de transferencia entre hilos. Definir si se admite capacidad cero.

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

## std/collections

### Map y TreeMap

Map<K, V> recorre las entradas en orden de inserción. TreeMap<K, V> las
recorre por clave ascendente. La lectura por clave devuelve Option<V>.
La asignación inserta o reemplaza. Probar que reemplazar una entrada
conserve su posición y que quitarla y volver a insertarla la lleve al
final de un Map.

```ts
from "std/collections" import { Map };
from "std/console" import { console };

let counts = Map<string, int>.new();
for word in ["sol", "agua", "sol"] {
    let count = counts[word] catch 0;
    counts[word] = count + 1;
}

for (word, count) in counts {
    console.log("{word}: {count}")?;
}
```

Map entrega sol con 2 y luego agua con 1. Con TreeMap, agua aparece primero.
Probar `counts.update(word, current => (current catch 0) + 1)` para actualizar
en una búsqueda. El callback recibe Option<V> y devuelve V. Queda por decidir
cómo impedir cambios al mismo mapa durante el callback o el recorrido.

### Claves y elementos únicos

La igualdad y el hash de una clave deben permanecer estables mientras está
almacenada. Empezar por enteros, bool, string y tuplas, structs y enums cuyos
componentes también cumplan el contrato. Un struct con una lista conserva
una referencia a la lista al copiarse. Rechazarlo como clave aunque el
struct se copie por valor. Para TreeMap y TreeSet exigir además un orden
total compatible con la igualdad. Dejar pendientes los flotantes y NaN.

### Propuesta para Set y TreeSet

```ts
from "std/collections" import { Set };
from "std/console" import { console };

let seen = Set<string>.new();
for word in ["sol", "agua", "sol"] {
    if seen.add(word) {
        console.log(word)?;
    }
}
```

Probar add(value) con retorno bool que indica si se insertó un elemento.
El ejemplo imprime sol y agua una vez cada uno. Probar contains y remove
con retorno bool. Set conservaría el orden de inserción y TreeSet usaría
el orden de los elementos. Explorar IdentityMap para asociar datos a una
instancia según el operador is aunque sus campos cambien.

### AtomicMap<K, V> en std/sync

AtomicMap integra la sincronización de un mapa compartido entre hilos.
La lectura y la escritura individuales son atómicas. Para leer, transformar
y escribir una entrada en una sola operación se usa update.

```ts
from "std/sync" import { AtomicMap };

let counts = AtomicMap<string, int>.new();
counts.update("visitas", current => (current catch 0) + 1);
```

Dos actualizaciones completadas sobre una clave inicialmente ausente dejan
el contador en 2. Una lectura y una asignación por separado pueden perder
un incremento. El callback debe ejecutarse sin .await. Quedan por decidir
la reentrada al mismo mapa, las restricciones de transferencia de claves
y valores y el atajo increment para tipos numéricos.

## caux/sql y caux/sqlite

Propuesta de paquetes oficiales opcionales. caux/sql define el literal sql
y los contratos comunes. caux/sqlite ofrece Database con operaciones síncronas.
El ejemplo usa un driver asíncrono.

Para one<T> y all<T> se propone generar el decodificador con comptime.
En ejecución comprueba cada columna por nombre, tipo y rango antes de
invocar los constructores de los campos y de la fila. Para Product,
stock de tipo texto produce SqlError.Decode y un entero negativo produce
ValidationError. El diagnóstico incluye fila y campo. El catch recibe
`SqlError | ValidationError` si la construcción puede fallar por validación.

```cau
let order = db.transaction(async (tx) => {
    let created = saveOrder(tx, cart).await?;

    tx.savepoint(async (sp) => {
        applyCoupon(sp, created.id, coupon).await?;
    }).await catch err {
        if err.kind == CouponError.Expired {
            return created;
        }
        fail err;
    };

    return created;
}).await?;
```

- transaction confirma al retornar con éxito, incluso con false, y entrega
  el valor después de confirmar. Un error o cancelación antes de confirmar
  inicia la reversión.
- savepoint devuelve el valor de su función al liberar el punto. Los cambios
  siguen sujetos a la transacción exterior. Si la función falla, el driver
  revierte hasta el punto y lo libera antes de entregar el error recuperable.
  Si falla esa limpieza, se invalida la transacción y se impide confirmar.
- En el ejemplo, un cupón vencido permite confirmar el pedido sin descuento.
  Cualquier otro error propagado revierte también el pedido.
- Para control manual, `using tx = db.begin()?;` requiere `tx.commit()?;`.
  El cierre revierte una transacción abierta. Si se pierde la respuesta
  y el resultado es incierto, CommitUnknown evita asumir que se revirtió.
