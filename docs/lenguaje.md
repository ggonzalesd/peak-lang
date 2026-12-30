# Cauce como lenguaje de scripts tipado

Borrador de diseño. El objetivo es ejecutar un archivo con `cauce app.cau`,
con instrucciones y `.await` en el nivel superior, sin exigir una función principal.
La biblioteca estándar usa nombres en inglés. El prototipo actual se describe
en el [README](../README.md).

La [propuesta de paquetes](paquetes.md) explora la resolución de módulos, workspaces e imports dinámicos.

## Sintaxis y tipos

Tipos estáticos en las firmas, inferencia local con `let` y memoria gestionada
automáticamente. Tipos iniciales propuestos: int, float, bool, string, void,
T[], Map<K, V>, struct y enum con datos asociados.

Los bloques llevan llaves obligatorias. Las condiciones y recorridos se
escriben sin paréntesis. Usamos for con condición o con iterador y loop
para repetición indefinida. Se descarta while.

```ts
fn indexOf(values: int[], target: int) -> Option<int> {
    for i in 0..values.length {
        let value = values[i]?;
        if value == target {
            return Some(i);
        }
    }
    return None;
}
```

El rango a..b excluye b y a..=b lo incluye. También se admiten
`for attempts > 0 { ... }` y `loop { ... }`. break sale del bucle
más cercano y continue pasa a la siguiente vuelta. return termina la función o tarea más cercana.

## Variantes y ausencia

```ts
enum Event {
    Exit,
    Message(string),
    Move { x: int, y: int },
}

fn describe(event: Event) -> string {
    return match event {
        Event.Exit => "Exit",
        Event.Message(text) => text,
        Event.Move { x, y } => "({x}, {y})",
    };
}
```

match exige cubrir todas las variantes. Para una sola variante se puede usar
`if let Some(value) = indexOf(values, 7) { ... }`.
Las variables deben inicializarse antes de leerse. Option<T> representa
Some(T) o None. El lenguaje carece de null y undefined como valores generales.
En una función que devuelve Option, aplicar ? a None devuelve None inmediatamente.
En Option<T>, `opt catch fallback` extrae el contenido de Some o evalúa
fallback si recibe None. Las formas con err y trace requieren Result.

## Errores

```ts
enum MathError { DivisionByZero }

fn divide(a: int, b: int) -> int ! MathError {
    if b == 0 {
        fail MathError.DivisionByZero;
    }
    return a / b;
}

let ratio = divide(10, 0) catch 0;
```

T ! E abrevia Result<T, E>. En esas funciones return produce Ok y fail
produce Err. El sufijo ? extrae el éxito o devuelve el error al llamador.
catch permite resolverlo localmente con un valor o un bloque.

### Captura y propagación

En `catch expresión`, la alternativa se evalúa solo si hay un error y
debe ser compatible con el tipo de éxito. Los paréntesis de llamada
distinguen invocar una función de usarla como valor.

```cau
let port = parsePort(text) catch 8080;
let other = parsePort(text) catch defaultPort();
let handler = loadHandler(name) catch defaultHandler;
handler(request);
```

Si defaultPort devuelve int, `parsePort(text) catch defaultPort` genera
un error de tipos porque la alternativa es una función y se espera int.

En `catch err`, err recibe directamente el error tipado. Una unión como
`IoError | JsonError` permite reconocer las variantes de ambos tipos con
if let o match. La forma `catch err, trace` expone además el diagnóstico.
El bloque se ejecuta solo en caso de fallo.

```ts
fn loadProfile(path: string) -> Profile ! (IoError | JsonError) {
    let text = blocking.readText(path)?;
    return decode<Profile>(text)?;
}

fn profileOrDefault(path: string) -> Profile ! (IoError | JsonError) {
    return loadProfile(path) catch err, trace {
        if let IoError.NotFound = err {
            return Profile.defaults();
        }
        console.error(trace.stack)?;
        fail err;
    };
}
```

El compilador verifica que la firma cubra los errores propagados. En el
ejemplo, err tiene tipo `IoError | JsonError`. Tanto if let como match
comparan directamente sus variantes. El último valor del bloque catch permite
recuperarse localmente. Un return termina la función que contiene el bloque.

### Propuesta de conversiones con From e Into

En una llamada ordinaria a `foo(a: Class1)`, pasar un Class2 requiere
`foo(obj.into())` si solo existe una conversión. Para admitir `foo(obj)`,
la función declara `fn foo<T: Into<Class1>>(a: T)` y llama a `a.into()`.
Se propone tratar From e Into como restricciones de conversión. Las
interfaces ordinarias siguen comprobándose por estructura. Un método
llamado from o into por coincidencia de nombres nunca autoriza a ? a
transformar errores.

```cau
impl From<SqlError> for ApiError {
    fn from(err: SqlError) -> ApiError {
        return ApiError.Database(err);
    }
}
```

El módulo que define ApiError declara la conversión. El origen puede ser
un tipo externo. Para cada par origen y destino se admite una sola
implementación, pública junto con el destino. De ella se deduce
`SqlError: Into<ApiError>` sin añadir miembros a SqlError. El tipo
esperado determina el destino de `err.into()`. Si falta contexto, se
puede escribir `let api: ApiError = err.into();`. La conversión de un
tipo a sí mismo está disponible automáticamente.

Para cada alternativa de error propagada con ?, el compilador primero
comprueba si la firma ya la admite. En ese caso conserva el error intacto.
En otro caso exige una única conversión directa e infalible mediante From
hacia un tipo admitido. Si falta o hay ambigüedad, exige un catch explícito.
La conversión enlaza el error original como causa. Un catch local recibe
los errores de la expresión antes de la conversión de salida.

### Traza y causa

La traza registra el origen y los puntos de propagación, incluidos los cruces
de tareas con .await?. Al ejecutar fail err, Cauce conserva la traza y el
contexto asociados al fallo capturado y añade la ubicación de esa propagación.
Esta asociación se conserva también con `catch err`, aunque se omita trace.

| Expresión dentro de catch | Diagnóstico |
| --- | --- |
| `fail err;` | Continúa la traza del fallo capturado. |
| `fail ProfileError.Missing;` | Inicia una traza en esta línea. |
| `fail ProfileError.Missing cause err;` | Inicia una traza en esta línea y enlaza el fallo capturado con su propio contexto y traza. |

```ts
enum ProfileError { Missing, Unavailable, Corrupt }

fn openProfile(path: string) -> Profile ! ProfileError {
    let text = blocking.readText(path) catch err {
        if let IoError.NotFound = err {
            fail ProfileError.Missing cause err;
        }
        fail ProfileError.Unavailable cause err;
    };

    return decode<Profile>(text) catch err {
        fail ProfileError.Corrupt cause err;
    };
}
```

El llamador maneja ProfileError. Por ejemplo, si falta el archivo, el
diagnóstico muestra ProfileError.Missing y su causa IoError.NotFound.
La causa queda disponible para depurar sin ampliar la firma de openProfile.
Quedan abiertos el tipo concreto de trace, la API para recorrer las causas
y la sintaxis para añadir mensajes de contexto.

### Salida del programa

Una función con retorno T simple debe resolver los errores recuperables.
En el nivel superior, un error propagado imprime un diagnóstico con ubicación
en stderr y termina con código distinto de cero.

panic aborta el proceso. Queda por decidir cómo tratar desbordamientos.

### Decisión obligatoria al recibir un resultado

El compilador rechaza descartar un Result sin manejarlo. Se puede conservar
el resultado para examinarlo con match, resolver el fallo con catch, propagarlo
con ? o convertirlo explícitamente en panic con !. Ambos sufijos extraen el
valor de éxito. En caso de Err, ! conserva el error original y añade la
ubicación de la llamada. Sobre Option, ! provoca panic si recibe None.
Aplicar ! a un valor simple es un error de compilación.

```ts
import { console } from "std/console";

console.log("Start")?;
console.log("Ready")!;
```

En una firma, el separador de `T ! E` declara un error recuperable.
En una expresión, el sufijo de `operation()!` ordena abortar si falla.

## Clases e interfaces

Las clases comparten identidad por referencia. Asignar un struct copia su
valor. La memoria se gestiona automáticamente. La propuesta inicial admite
una clase base y varias interfaces.

```ts
import { console } from "std/console";
import { IoError } from "std/io";

interface Handler {
    fn handle(message: string) -> void ! IoError;
}

abstract class Reporter {
    new(protected prefix: string) {}

    abstract fn send(message: string) -> void ! IoError;
}

class ConsoleReporter extends Reporter implements Handler {
    new(prefix: string, private enabled: bool) {
        super(prefix);
    }

    override fn send(message: string) -> void ! IoError {
        if enabled {
            console.log("{prefix}: {message}")?;
        }
    }

    fn handle(message: string) -> void ! IoError {
        send(message)?;
    }
}

let reporter = ConsoleReporter.new("Build", true);
let send = reporter.send;
send("Ready")?;

let sendTo = ConsoleReporter.send;
sendTo(reporter, "Ready")?;
```

- El constructor se declara con new y se invoca como Clase.new(...).
  Es síncrono. Si declara un error, se aplican las reglas de Result.
  Para creación asíncrona se usa un método de fábrica static async fn,
  por ejemplo `Config.load(path).await?`.
- Un parámetro del constructor con private, protected o public declara
  e inicializa un campo. Un parámetro simple solo existe en el constructor.
  super(...) inicializa la parte heredada.
- Los campos son privados y los métodos públicos por defecto. Los miembros
  de la instancia se usan directamente, sin this. Queda por definir cómo
  resolver nombres locales que coincidan con campos.
- abstract impide instanciar la clase. Una subclase concreta debe completar
  los métodos abstractos. override es obligatorio tanto para completarlos
  como para redefinir métodos heredados. implements es opcional y exige satisfacer las
  firmas de la interfaz sin repetir una marca en cada método.
- obj.method conserva la instancia incluso al pasarlo como callback.
  Class.method recibe la instancia como primer argumento explícito.
  Un método static fn se llama sin instancia.

## Tareas y generadores

```ts
import { console } from "std/console";

async fn countdown(start: int) -> void ! IoError {
    let n = start;
    for n > 0 {
        console.log(n)?;
        sleep(1000).await;
        n -= 1;
    }
}

gen fn even(limit: int) -> int {
    for i in 0..limit {
        if i % 2 == 0 {
            yield i;
        }
    }
}
```

### Ejecución local y paralela

Una llamada a `async fn` comienza inmediatamente en el hilo del llamador.
Ejecuta el cuerpo hasta el primer `.await` o hasta terminar. Tras la suspensión
se reanuda en ese mismo hilo. Entre dos puntos de suspensión ninguna otra tarea
local se intercala. Un cálculo largo sin esperas bloquea el avance de ese hilo.

```ts
async fn greet() -> void ! IoError {
    console.log("A")?;
    sleep(1000).await;
    console.log("B")?;
}

let task = greet();
console.log("C")?;
task.await?;
```

Si las escrituras tienen éxito, el orden local es A, C, B. Se propone que
incluso esperar una tarea ya resuelta ceda el turno, como en JavaScript.

Una llamada a `parallel async fn` envía la ejecución del cuerpo a un grupo
de hilos reales desde la primera instrucción. En la variante paralela de greet,
C podría aparecer antes de A. El compilador comprueba los argumentos, las
capturas y el resultado que cruzan entre hilos. Un método ligado también
transporta su instancia. Se rechaza compartir una instancia mutable ordinaria
entre hilos. Queda por concretar qué tipos permiten transferir la propiedad
o sincronizar el acceso.

El entorno reutiliza hilos con colas de tareas y reparto dinámico de trabajo
entre ellas. Las tareas locales permanecen en el hilo de origen. Se propone
un grupo separado y limitado para operaciones bloqueantes de la biblioteca.
La cantidad de trabajadores disponibles determina el paralelismo efectivo.

### Esperar resultados

Ambas clases de tarea usan la misma sintaxis. Se propone diagnosticar las
tareas descartadas que puedan fallar.

```ts
parallel async fn analyze(path: string) -> Report ! ImageError {
    let image = loadImage(path).await?;
    return analyzePixels(image);
}

let (left, right) = (
    analyze("left.png"),
    analyze("right.png"),
).await?;
```

La espera sobre una tupla conserva el tipo y la posición de cada resultado.
Si varias tareas fallan, espera a todas y propaga el primer error por orden
de entrada. Para una lista homogénea se propone `all(tasks).await?`.

El sufijo .await se escribe sin paréntesis. Primero se espera la tarea y
después se procesa el resultado. Estas líneas muestran alternativas independientes.

```ts
let text = fs.readText(path).await?;
let required = fs.readText(path).await!;
let fallback = fs.readText(path).await catch "";
let name = fs.readText(path).await?.trim();
```

En la última línea trim se ejecuta solo si la lectura tuvo éxito.

### Bloques, tareas y cancelación

Un bloque ordinario delimita variables. Dentro de una función async
puede usar .await en la tarea actual. Un bloque de control como if o for
permite salir de la función con return.

- `async { ... }` inicia una tarea local de un solo uso. Su return entrega
  el resultado de la tarea. `parallel async { ... }` usa el grupo de hilos.
- `async fn() { ... }` crea una función anónima reutilizable. Cada llamada
  inicia una tarea nueva.
- En cada salida del bloque, incluso por ?, el compilador comprueba que
  cada tarea se haya esperado, cancelado o transferido a otro responsable.
  Se descarta la política implícita de cancelar las hijas al salir.

```ts
let remote = searchRemote(id);
if let Some(user) = searchCache(id) {
    remote.cancel().await?;
    return user;
}
return remote.await?;
```

cancel solicita la cancelación cooperativa. Esperar su resultado incluye
la finalización de la tarea. La cancelación se atiende en puntos de suspensión,
sin panic ni reversión automática de efectos. Se propone distinguir
Cancelled y Completed(value) y propagar fallos reales mediante ?.

```ts
scope nocancel {
    tx.commit().await?;
    return tx.receipt();
}
```

Antes de entrar se atiende una cancelación ya pendiente. Dentro se aplaza
la cancelación de la tarea actual. Si el bloque produce return o fail,
prevalece ese resultado. Si termina normalmente, se atiende la solicitud
al salir del último bloque protegido. Una espera indefinida puede retrasar
la cancelación indefinidamente.

### Bloques con valor

La última expresión sin punto y coma aporta el valor del bloque. Un bloque
ordinario, incluso en una asignación o dentro de scope nocancel, conserva
el destino de return. Una función anónima o una tarea crea un destino nuevo.

```ts
fn describe(score: int) -> string {
    let label = {
        if score < 0 {
            return "Invalid";
        }
        "Score: {score}"
    };

    return "Result: {label}";
}
```

describe(-1) devuelve "Invalid" directamente. describe(7) asigna "Score: 7"
a label y devuelve "Result: Score: 7".

Queda por probar la salida anticipada con valor mediante un bloque etiquetado:
`let label = format: { break format "Invalid"; };`.
La declaración de constantes de compilación sigue pendiente.

### Generadores

En gen el tipo de retorno describe cada elemento. yield suspende el generador y conserva su estado.
return sin valor agota la secuencia. Salir con break cierra el
generador al terminar el recorrido. async gen combina ambos mecanismos.
La forma propuesta para propagar errores durante todo el recorrido es
`for await? user in users(ids) { console.log(user.name)?; }`.

## JSON explícito

```ts
import { parse, decode, encode } from "std/json";

struct User {
    name: string,
    avatar: Option<string>,
}

let name = "Ana";
let payload = json { "name": name, "avatar": null };
let text = encode(payload)?;
let data = parse(text)?;
let user = decode<User>(text)?;
```

Json es un enum con variantes Null, Bool, Number, String, Array y Object.
Object contiene un Map<string, Json>. El literal json permite null como
Json.Null. En el ejemplo, payload.get("avatar") devuelve Some(Json.Null)
y payload.get("email") devuelve None. decode valida la estructura e indica
la ruta del dato inválido. Para Option acepta tanto ausencia como null.

La [propuesta de entrada y salida](stdio.md) explora cómo presentar estos datos.
La [biblioteca de archivos y rutas](fs.md) describe std/fs y std/path.
El [catálogo de propuestas](bibliotecas.md) explora herramientas de scripts, texto, archivos comprimidos y sincronización.
Las propuestas de [red y transportes](red.md) y [criptografía](crypto.md) exploran nuevas APIs.
La [guía de scripts](scripts.md) cubre la salida del programa, std/process,
std/env, std/os y std/assert.

## Números, colecciones e iteradores

Enteros con signo i8, i16, i32, i64 y sin signo u8, u16, u32, u64.
Se proponen int como alias de i64 y float como alias de f64, además de f32.
El decimal de precisión y escala fijas se escribe provisionalmente
`Decimal<10, 2>` para diez dígitos totales, dos de ellos fraccionarios.
Quedan pendientes el redondeo y las reglas de desbordamiento.

Un array T[N] tiene exactamente N elementos. Si el compilador demuestra
que el índice es válido, el acceso entrega T. Si demuestra que está fuera
del rango, rechaza el acceso. En los demás casos entrega Option<T>.

```ts
fn portAt(ports: u16[3], index: int) -> Option<u16> {
    let first = ports[0];
    let selected = ports[index]?;
    return Some(selected);
}
```

La colección dinámica List<T> admite crecimiento. T[] es un alias de List<T>.
Toda lectura por índice en una lista devuelve Option<T>, incluso con un
índice literal o tras comprobar la longitud. Otra referencia puede acortar
la lista durante un .await. El tipo de la expresión permanece estable aunque
el compilador pueda optimizar la comprobación de límites.

```ts
let fixed: int[2] = [10, 20];
let dynamic: int[] = [10, 20];
let a = fixed[0];    // int
let b = dynamic[0];  // Option<int>, Some(10)
let c = dynamic[9];  // Option<int>, None
```

Para std/collections se contemplan List, LinkedList, Stack, Queue,
Deque, PriorityQueue, Map, TreeMap, Set y TreeSet. TreeMap y TreeSet mantienen
el orden de claves y elementos respectivamente.
Map conserva el orden de inserción. La [propuesta de colecciones](bibliotecas.md#stdcollections) detalla el acceso por clave y los requisitos de igualdad.

| Tipo | Operación | Resultado |
| --- | --- | --- |
| Iterator<T> | next() | Option<T> |
| AsyncIterator<T> | next().await | Option<T> |
| AsyncIterator<T, E> | next().await | Option<T> ! E |

En el último caso for await? propaga Err, termina con None y entrega el
contenido de cada Some al cuerpo del bucle.

### Identidad de arrays fijos y listas dinámicas

```ts
let a: int[3] = [10, 20, 30];
let b = a;
b[0] = 99;
```

Tanto en T[N] como en List<T>, la asignación copia la referencia al
contenedor. Cada variable conserva su propio vínculo. En el ejemplo,
b tiene tipo int[3] y ambas variables ven 99 en la primera posición.

```ts
b = [4, 5, 6];
console.log(a)?;  // [99, 20, 30]
console.log(b)?;  // [4, 5, 6]

let c = a.clone();
c[0] = 7;
console.log(a)?;  // [99, 20, 30]
console.log(c)?;  // [7, 20, 30]
```

clone() crea un contenedor independiente. Los elementos se copian según
las reglas de asignación de su tipo. Si un elemento es una instancia de
clase, ambas colecciones conservan una referencia a esa instancia.

### Parámetros de lectura y escritura

Por defecto, una función recibe acceso de lectura a sus parámetros.
La marca mut en la firma permite modificar el contenido del argumento.
Las variables locales declaradas con let permiten escritura por defecto.

```ts
fn first(values: List<int>) -> Option<int> {
    return values[0];
}

fn append(values: mut List<int>, item: int) -> void {
    values.push(item);
}

let numbers = List<int>.new();
append(numbers, 42);
let head = first(numbers);  // Some(42)
```

La restricción de lectura se conserva al asignar una referencia a otra
variable local. Dentro de first, tras escribir `let other = values;`,
el compilador rechaza tanto `other.push(1)` como `append(other, 1)`.
Una copia con clone() permite editar el nuevo contenedor.

La marca mut permite modificar el contenedor compartido. Reasignar una
variable local sigue afectando únicamente a esa variable. Otras referencias
con permiso de escritura pueden cambiar el contenido durante un .await.

## Genéricos y comptime

Los argumentos entre ángulos se conocen durante la compilación. Un parámetro
como T representa un tipo y N: int representa un valor entero. El compilador
puede deducir ambos del tipo de un argumento.

```ts
fn reversed<T, N: int>(values: T[N]) -> T[N] {
    let result = values.clone();
    for i in 0..N {
        result[i] = values[N - 1 - i];
    }
    return result;
}

let ports: u16[3] = [80, 443, 8080];
let result = reversed(ports);  // T = u16, N = 3
```

El ejemplo presupone que el compilador demuestra que ambos índices están
dentro del rango. Con N igual a cero el bucle queda vacío. El contenido
del array puede obtenerse durante la ejecución. En List<T> también se
conoce T al compilar y la longitud puede variar durante la ejecución.

La expresión comptime obliga a evaluar un bloque al compilar. Cada ejecución
de la declaración siguiente recibe su propio array editable.

```ts
let squares = comptime {
    let table: int[4] = [0, 0, 0, 0];
    for i in 0..4 {
        table[i] = i * i;
    }
    table
};
```

### Interfaces estructurales y restricciones genéricas

Un tipo satisface una interfaz si ofrece todos sus miembros públicos con
firmas compatibles. Puede ofrecer miembros adicionales. Declarar implements
pide verificar el contrato en la declaración de la clase. Si se omite, el
compilador comprueba la compatibilidad al usar el tipo donde se exige la interfaz.

```ts
interface Comparable<T> {
    fn compare(other: T) -> int;
}

class Score {
    new(public points: int) {}

    fn compare(other: Score) -> int {
        if points < other.points {
            return -1;
        }
        if points > other.points {
            return 1;
        }
        return 0;
    }
}

fn smaller<T: Comparable<T>>(a: T, b: T) -> T {
    if a.compare(b) < 0 {
        return a;
    }
    return b;
}

let low = smaller(Score.new(8), Score.new(3));  // Score con 3 puntos
```

Los permisos de los parámetros forman parte del contrato. Si la interfaz
promete leer un argumento, un método que exige mut para ese argumento
es incompatible.

### Vistas de colecciones

Slice<T> representa una región de longitud fija de un array o una lista.
Comparte los elementos con el contenedor original y sus índices empiezan
en cero. Un parámetro mut Slice<T> permite escribir en las posiciones de
la vista. La vista carece de operaciones para añadir o quitar posiciones.

```ts
let a: int[4] = [10, 20, 30, 40];
let middle: Slice<int> = a[1..3]!;
middle[0] = 99;
console.log(a)?;  // [10, 99, 30, 40]
```

Queda por definir qué sucede al cambiar la longitud de una lista con vistas
activas y cuándo puede omitirse ! en un rango comprobado al compilar.

## Igualdad e identidad

El operador == compara arrays y listas por longitud y elementos en orden,
structs por sus campos y enums por su variante y los datos asociados.
Cada comparación de elementos o campos sigue las reglas de su tipo.
Las clases se comparan por identidad salvo que definan una igualdad propia.
Queda por decidir la firma de esa operación y el tratamiento de ciclos.

El operador is comprueba si dos referencias apuntan al mismo objeto.

```ts
let a = [1, 2];
let b = a;
let c = a.clone();

console.log(a == c)?;  // true
console.log(a is b)?;  // true
console.log(a is c)?;  // false
```

## Argumentos con nombre

Propuesta en revisión. La etiqueta identifica el parámetro de la firma.
Los argumentos se evalúan en el orden escrito. Los posicionales van primero
y cada parámetro obligatorio debe recibir un valor exactamente una vez.

```ts
fn describe(age: int, text: string) -> string {
    return "{text}: {age}";
}

let some = describe(age: 100, text: "some");
let other = describe(text: "some", age: 100);
let mixed = describe(100, text: "some");
```

Queda por decidir cómo conservar las etiquetas al pasar funciones como
valores y al verificar interfaces estructurales.

## Recursos con using

Una declaración using registra el cierre del recurso cuando su inicialización
tiene éxito. El recurso permanece abierto durante las suspensiones .await.
Al abandonar el bloque, incluso por return, fail, ?, break, continue o
cancelación cooperativa, se cierran los recursos en orden inverso al de
adquisición. Cada iteración tiene su propio bloque.

```ts
import { TcpListener } from "std/net";
import { http } from "std/http";

using server = TcpListener.bind("127.0.0.1", port: 8080).await?;
for await? client in server.incoming() {
    http.serveConnection(client, handle).await?;
}
```

Aquí using cierra el listener y serveConnection se encarga de cada cliente.
Quedan pendientes el contrato para recursos propios, los cierres asíncronos
o con errores y la transferencia explícita de responsabilidad mediante move.

La forma con llaves delimita la vida del recurso. El siguiente bloque
equivale a declarar el recurso al inicio de un bloque ordinario.

```cau
using tx = db.begin()? {
    saveOrder(tx, order)?;
    tx.commit()?;
}
```

Un return interno sale de la función. Para cierres asíncronos se propone
`using async`, que espera el cierre antes de continuar.

## Literales con prefijo

Se admiten las formas `foo"..."` y `foo`...``. El prefijo va unido
a la primera comilla. Los backticks permiten escribir varias líneas, también sin prefijo.
Si el texto empieza con un salto de línea y el cierre ocupa su propia línea,
se omiten los saltos de los extremos y se quita la sangría del cierre a
cada línea con contenido. Una sangría insuficiente genera un diagnóstico.
El prefijo determina el tipo del valor producido.

```ts
import { re } from "regex";
import { sql } from "caux/sql";

let route = re"^/users/([0-9]{2,4})$";
let id = 42;
let query = sql`
    SELECT name
    FROM users
    WHERE id = {id}
    `;
```

Propuesta para paquetes externos: cada prefijo declara si acepta interpolación.
En re las llaves forman parte del patrón. En sql el compilador entrega los
fragmentos de texto y las expresiones por separado para que el paquete pueda
enlazar valores como parámetros de consulta. El texto fijo se puede analizar
al compilar y el valor de id puede obtenerse en ejecución.

Quedan por definir la declaración del prefijo, el tratamiento de escapes,
la sangría y los saltos inicial y final en la forma multilínea.

## Argumentos variádicos

Para la primera etapa se propone un único parámetro variádico al final
de la firma. Dentro de la función, `...values: int` ofrece un Slice<int>
de lectura. En una llamada, el prefijo ... expande los elementos de un
array o una lista como argumentos individuales.

```ts
fn sum(...values: int) -> int {
    let total = 0;
    for value in values {
        total += value;
    }
    return total;
}

let numbers: int[] = [10, 20, 30];
let a = sum(10, 20, 30);
let b = sum(...numbers);
let c = sum();  // 0
```

Para aceptar valores de tipos distintos, probar una interfaz común como
Display para la consola o SqlParam para los parámetros de consultas.
Cada argumento debe satisfacer la interfaz. Queda pendiente definir cómo
se representan los elementos de una vista de interfaces y cómo se combinan
los argumentos con nombre con la expansión.

### Ampliación futura: genéricos variádicos

Reservar el diseño de `<...T>` para funciones que necesitan conservar el
tipo de cada posición, especialmente cuando el retorno depende de la
secuencia de tipos de entrada.

```ts
fn pack<...T>(...values: T) -> (...T) {
    return values;
}

let row = pack("Ana", 42, true);  // (string, int, bool)
let copy = pack(...row);
```

La expansión de una tupla conserva los tipos en orden. Una lista de
longitud dinámica carece de la aridad conocida al compilar que requiere
esta firma. Otro caso para explorar es la espera conjunta de tareas con
resultados heterogéneos. La espera de tuplas ya tiene sintaxis propia.

## Capturas de funciones anónimas

Una función anónima captura por defecto las variables externas que usa
con permiso de lectura. Lee el valor actual de cada variable al ejecutarse.
La lista entre corchetes permite cambiar la captura de variables concretas.
Las demás mantienen la regla implícita.

```ts
let count = 0;
let read = () => count;
let initial = [move count]() => count;

count = 10;
console.log(read())?;     // 10
console.log(initial())?;  // 0

let names: string[] = ["Ana"];
let next = [move names, mut count]() => {
    count += 1;
    return names[0];
};

let first = next();       // Some("Ana")
console.log(read())?;     // 11
```

- mut permite escribir en la variable compartida. Otras funciones que
  la capturan para lectura ven el cambio.
- move captura el valor al crear la función. Un int se copia. Para una
  lista mutable se transfiere el contenedor y se rechaza el uso posterior
  de la referencia original. Si otra referencia sigue en uso y compromete
  la exclusividad, el compilador rechaza la transferencia.
- Al pasar la función a parallel async se comprueban también sus capturas.
  mut por sí solo carece de garantías de sincronización entre hilos.

Queda por definir cómo combinar transferencia y escritura sobre una misma
captura y cómo comprobar la exclusividad de referencias anidadas.
