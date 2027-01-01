---
title: "std/json"
description: "Elige entre analizar y decodificar, localiza datos inválidos y asocia claves externas con campos."
order: 41
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/modules/json.peak
  - tests/examples/modules/json.out
  - tests/language/json.test.peak
  - tests/errors/derive.peak
  - libs/std/json/index.peak
  - libs/std/data/index.peak
  - crates/syntax/src/derive.rs
---

Un almacén recibe paquetes de otro servicio. Puede faltar una nota. Un identificador enviado como texto rompería una búsqueda numérica. Comprueba la estructura de los datos al entrar en el programa.

## Elige una operación

| Operación | Cuándo usarla |
| --- | --- |
| `Json.decode<T>(text)` | Conoces el tipo de destino y quieres detectar datos obligatorios incorrectos |
| `Json.parse(text)` | Necesitas examinar un valor antes de decidir qué representa |
| `Json.encode(value)` | Tienes un valor codificable y necesitas texto JSON |

## Decodifica un lote y conserva los elementos válidos

```peak
from "std/console" import { console };
from "std/data" import { Decode };
from "std/json" import { Json };

@derive(Decode)
struct Parcel {
  @name("box_id") id: int,
  note: Option<string>
}

for raw in ["\{\"box_id\":7}", "\{\"box_id\":\"7\"}", "\{"] {
  let box = Json.decode<Parcel>(raw) catch error {
    console.log(error)!;
    continue;
  };
  let memo = box.note catch "unmarked";
  console.log("{box.id}: {memo}")!;
}
```

```text
7: unmarked
box_id: expected int, found string
line 1, column 2: expected a name in quotes, found the end
```

`@derive(Decode)` pide al compilador que genere la conversión para la estructura. `@name("box_id")` asocia la clave externa con `id`. En una cadena de Peak, la barra invertida antes de la llave de apertura evita la interpolación. El analizador JSON recibe la propia llave.

El primer paquete carece de nota, así que la decodificación tiene éxito con `None`. El segundo contiene un identificador entre comillas. Peak indica el tipo recibido y la clave que falló. La tercera entrada termina dentro de un objeto antes de que el analizador pueda leer una clave.

## Localiza un fallo

La línea y la columna indican un problema de sintaxis en la entrada. Una ruta de campos indica un problema de conversión. Lee `items[0].y` de izquierda a derecha: el campo items, el primer elemento y su campo y. Al convertir un arreglo completo con `Json.decode<Parcel[]>` obtienes un solo resultado para el lote. Procesar mensajes separados en un bucle permite conservar los válidos.

## Elige qué descartar

Para explorar datos, `Json.parse` seguido de `data["city"]["name"].as_string().or_else("?")` permite mostrar una interrogación ante datos ausentes o incompatibles. Conserva el error tipado para campos que afecten a la facturación o al destino del envío.

Para devolver el paquete, usa `@derive(Encode, Decode)` y llama a `Json.encode(box, indent: 2)` mientras el paquete siga en alcance. Comprueba las claves externas y los valores opcionales al decodificar de nuevo. Los espacios pueden cambiar durante la codificación.
