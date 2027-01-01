---
title: "Módulos y nombres públicos"
description: "Organiza un directorio, define una API pequeña y diagnostica rutas incorrectas, nombres privados y ciclos."
order: 40
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/modules/main.peak
  - examples/modules/shapes/index.peak
  - examples/modules/shapes/area.peak
  - tests/language/modules.test.peak
  - tests/errors/modules.peak
  - crates/syntax/src/modules.rs
---

Queremos pedir una factura sin saber en qué archivo vive la regla de precios. Pon el cálculo en un archivo y decide qué nombres debe exponer la carpeta.

## Construye un punto de entrada público

Crea tres archivos. Empieza por **store/billing.peak**. La función auxiliar queda privada dentro de ese archivo.

```peak
fn subtotal(items: int, price: int) -> int {
  return items * price;
}

export fn invoice(items: int) -> int {
  return subtotal(items, 12);
}
```

En **store/index.peak**, elige qué nombres exporta la carpeta.

```peak
export { invoice } from "./billing.peak";
```

En **main.peak**, usa un nombre que tenga sentido en el lugar donde haces la llamada.

```peak
from "std/console" import { console };
from "./store" import { invoice as total };

console.log(total(3))!;
```

Ejecuta `peak main.peak` desde el directorio que contiene `main.peak` y la carpeta `store`. Imprime **36**. Peak sigue el nombre `total` hasta `invoice` en el índice y luego hasta su declaración en billing. El alias solo cambia el nombre que usa este consumidor.

## Resuelve una ruta a mano

| Importación | Dónde busca Peak |
| --- | --- |
| `"./store"` | El punto de entrada `./store/index.peak` |
| `"./store/billing.peak"` | Un archivo relativo al archivo que importa |
| `"../billing.peak"` | Un archivo un directorio por encima del que importa |
| `"std/console"` | Un módulo estándar |

Las dos primeras rutas exponen API distintas. Si billing exporta una segunda función, una importación directa puede verla. La carpeta solo la ofrece si el índice también la exporta. Una importación simple dentro del índice permite usar un nombre internamente.

## Entiende la inicialización

Los módulos importados se ejecutan antes de las sentencias del módulo que importa. Si dos rutas llegan al mismo módulo, su inicialización se ejecuta una vez. Una variable importada puede reflejar cambios posteriores en su módulo de origen. Tenlo en cuenta si consultas un contador que esperabas que conservara su valor inicial.

Hay un ciclo si billing importa una función auxiliar desde el índice de su carpeta y ese índice ya depende de billing. Extrae la función a un tercer archivo e impórtalo directamente desde ambos.

## Corrige una importación

Ejecuta `peak check main.peak` después de cada cambio.

- **C307** — Cambia `"./store"` por `"./store/billing"`. Añade la extensión o apunta a un directorio que contenga un índice.
- **C308** — Importa `subtotal` desde billing. Existe, pero es privada. Evalúa si la operación pública de facturación ya cubre el caso.
- **C309** — Sigue el ciclo indicado en el diagnóstico. Cambiar el alias conserva la dependencia.
- **C310** — Peak interpreta `"billing.peak"` como nombre de módulo. Usa una ruta relativa para identificar un archivo local.
