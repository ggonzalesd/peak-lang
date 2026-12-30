# Cauce como lenguaje de scripts tipado

Borrador de diseño. El objetivo es ejecutar un archivo con `cauce app.cau`,
con instrucciones y `await` en el nivel superior, sin exigir una función principal.
La biblioteca estándar usa nombres en inglés. El prototipo actual se describe
en el [README](../README.md).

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
        if values[i] == target {
            return Some(i);
        }
    }
    return None;
}
```

El rango a..b excluye b y a..=b lo incluye. También se admiten
`for attempts > 0 { ... }` y `loop { ... }`. break sale del bucle
más cercano y continue pasa a la siguiente vuelta. return termina toda la función.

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

## Errores y limpieza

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
Una función con retorno T simple debe resolver los errores recuperables.
En el nivel superior, un error propagado imprime un diagnóstico con ubicación
en stderr y termina con código distinto de cero.

defer registra una acción al alcanzar la declaración. Al salir de cada bloque
se ejecutan sus acciones en orden inverso, incluso con return, fail, ?,
break y continue. El retorno se evalúa antes de la limpieza. Cada vuelta
tiene su propio bloque. panic aborta el proceso sin catch ni limpieza diferida.
Queda por decidir cómo tratar errores dentro de defer y desbordamientos.

## Tareas y generadores

```ts
async fn countdown(n: int) -> void {
    for n > 0 {
        console.log(n);
        await sleep(1000);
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

Una llamada async empieza inmediatamente y devuelve una tarea. await espera
su resultado y permite avanzar a otras tareas. Se propone diagnosticar tareas
descartadas que puedan fallar. all espera todas y selecciona el primer error
por orden de entrada. La forma explícita de esperar y propagar es
`(await readText(path))?`.

En gen el tipo de retorno describe cada elemento. yield suspende y conserva
los defer. return sin valor agota la secuencia. Salir con break cierra el
generador y ejecuta la limpieza pendiente. async gen combina ambos mecanismos.
La forma propuesta para propagar errores durante todo el recorrido es
`for await? user in users(ids) { console.log(user.name); }`.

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
