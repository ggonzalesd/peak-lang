---
title: Structs y registros
description: Decide quién puede editar un valor, qué campos se comparten al copiar y cómo conservar versiones anteriores.
order: 27
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/anonymous.peak
  - examples/types/structs.peak
  - examples/types/records.peak
  - tests/language/structs.test.peak
  - tests/language/records.test.peak
  - tests/language/ownership.test.peak
  - tests/errors/records.peak
  - tests/errors/structs.peak
  - crates/check/src/records.rs
  - crates/check/src/statements/assign.rs
---

Imagina un editor de mapas. Dos paneles pueden editar el mismo borrador. El historial para deshacer debe conservar lo que el usuario veía hace cinco minutos. Cada necesidad se resuelve de una forma distinta en Peak.

## Dar nombre a los campos

Una tupla como `(2, 3)` funciona bien cuando se entiende qué representa cada posición al leer la llamada. Un `struct` anónimo permite nombrar los valores. Sus campos pueden aparecer en otro orden en la anotación de tipo.

```peak
let point = struct { y: 3, x: 2 };
let position: struct { x: int, y: int } = point;
let pair = (position.x, position.y);
let (column, row) = pair;
console.log("{column}, {row}");
```

Salida

```text
2, 3
```

Usa un tipo con nombre cuando varias funciones necesiten el mismo vocabulario o quieras añadir métodos con `impl`. Al construir el valor se indican los nombres de los campos. Si una variable se llama igual que el campo, puedes escribir `Meter { total }` en lugar de `Meter { total: total }`. Peak evalúa las expresiones de los campos en el orden en que las escribes, incluso si los declaraste en otro orden.

## Compartir un borrador entre dos paneles

Un `struct` permite cambiar campos individuales. Marcar `id` como `readonly` mantiene estable la identidad del borrador mientras cambian el título y las etiquetas. Antes de ejecutar el ejemplo, intenta predecir qué título y qué etiquetas aparecerán en el panel original.

```peak
struct Draft {
  readonly id: int,
  title: string,
  tags: string[]
}

let page = Draft { id: 7, title: "Map", tags: ["trail"] };
let alias = page;
alias.title = "New map";
let fork = Draft { ...page, title: "Night map" };
fork.tags.push("dark");
console.log(page.title);
console.log(page.tags.join(", "));
console.log(fork.title);
```

Salida

```text
New map
trail, dark
Night map
```

Aquí hay dos operaciones distintas.

1. `let alias = page;` apunta al mismo borrador. Cuando cambia el título, ambos paneles ven el cambio.
2. `Draft { ...page, title: "Night map" }` crea un segundo borrador. Copia los campos que omites. Ambos borradores siguen apuntando a la misma lista de etiquetas, por eso aparece "dark" en el original.

Para independizar la lista de cadenas, escribe `Draft { ...page, title: "Night map", tags: page.tags.clone() }`. Al añadir una etiqueta solo cambia el segundo borrador. Si guardas objetos mutables en la lista, decide también si cada elemento debe tener su propia copia.

El valor después de `...` debe pertenecer al mismo tipo con nombre. Peak lo evalúa una vez y después evalúa los campos de reemplazo. Colócalo al principio y úsalo una sola vez (C255). Un nombre de campo desconocido produce C251. Si omites un campo obligatorio sin indicar de dónde copiarlo, aparece C254.

## Limitar las escrituras a través de un nombre

Supón que una función solo debe mostrar la lectura de un medidor. El contador que posee el medidor aún necesita actualizarlo. Limita el acceso al campo en el tipo que recibe la función.

```peak
struct Meter { total: int }

fn show(m: Meter { readonly total }) -> string {
  return "{m.total} km";
}

let meter = Meter { total: 4 };
let view: Meter { readonly total } = meter;
meter.total += 3;
console.log(show(view));
```

Salida

```text
7 km
```

La anotación `Meter { readonly total }` hace que el compilador rechace `view.total = 0` (C271). El medidor original sigue admitiendo escrituras, así que la vista muestra el valor actualizado de 7. Esto sirve para una pantalla que debe permanecer al día. El historial para deshacer necesita una garantía adicional.

## Conservar versiones con un record

Un `record` garantiza que tanto sus campos como los datos accesibles desde ellos permanezcan inmutables. Para añadir una etiqueta, construye otra versión. Quien llama al método decide si conserva las dos.

```peak
record Revision {
  title: string,
  tags: readonly string[]
}

impl Revision {
  fn tag(this, name: string) -> Self {
    let updated = this.tags.to_mutable();
    updated.push(name);
    return Self {
      ...this,
      tags: updated.to_readonly()
    };
  }
}

let first = Revision { title: "Map", tags: ["trail"] };
let next = first.tag("dark");
console.log(first.tags.join(", "));
console.log(next.tags.join(", "));
console.log(first == Revision { title: "Map", tags: ["trail"] });
```

Salida

```text
trail
trail, dark
true
```

La llamada `first.tag("dark")` pasa la versión original como `this`. El método devuelve otro valor de su propio tipo, `Self`. Sus pasos muestran dónde se hacen las copias.

1. `to_mutable()` copia las etiquetas a una lista que admite escrituras.
2. `push` modifica esa lista de trabajo.
3. `to_readonly()` copia el resultado para que los cambios posteriores en la lista de trabajo dejen intactas las etiquetas guardadas.
4. `...this` conserva el título y el campo explícito `tags` proporciona la lista nueva.

Peak compara los registros del mismo tipo por sus datos. La última línea construye otra versión con los mismos datos y por eso imprime `true`. Esto también permite que dos registros iguales creados por separado sirvan para consultar la misma entrada de un `Map`.

## Usar un record sin declararlo

Cuando los campos solo viajan juntos una vez, escribe el registro donde lo necesitas. Cumple las mismas reglas que uno con nombre: nada cambia y puede pasar a otro hilo.

```peak
type Size = record { width: int, height: int };

fn area(size: Size) -> int { size.width * size.height }

let (width, height) = (3, 4);
let size = record { height, width };
console.log(area(size), size == record { width: 3, height: 4 });
```

Salida

```text
12 true
```

El orden de los campos no importa: dos registros sin nombre con los mismos campos son del mismo tipo. Uno con nombre es siempre otro tipo, aunque tenga los mismos campos.

## Detectar un campo mutable en un registro

Si cambias `tags: readonly string[]` por `tags: string[]`, C340 señala un posible cambio dentro del registro. El compilador también examina los tipos anidados. `Draft[]` da el mismo error, porque el título de cada borrador seguiría siendo editable. En `readonly Draft[]` nadie puede editar la lista ni sus borradores, así que un registro puede guardarla.

Un literal como `["trail"]` puede crearse directamente como campo de solo lectura. Cuando la lista ya existe en una variable mutable, Peak exige una copia explícita con `.to_readonly()` (C273). De otro modo, alguien con acceso a la variable anterior podría alterar la versión guardada. Si creas muchas versiones, ten en cuenta el coste de copiar dos veces la lista de etiquetas en cada edición. Si solo guardas a petición del usuario, acumula cambios en el borrador y haz una copia de solo lectura al guardar.
