---
title: "Modules and public names"
description: "Create a module directory, expose a small API and diagnose import paths, private names and cycles."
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

You want callers to ask for an invoice without knowing which file contains the pricing rule. Put the calculation in a file, then decide which names the folder should expose.

## Build a public entry point

Create three files. Start with **store/billing.peak**. The helper stays private to this file.

```peak
fn subtotal(items: int, price: int) -> int {
  return items * price;
}

export fn invoice(items: int) -> int {
  return subtotal(items, 12);
}
```

In **store/index.peak**, choose the names that the folder exports.

```peak
export { invoice } from "./billing.peak";
```

In **main.peak**, give a name to the operation that makes sense at the call site.

```peak
from "std/console" import { console };
from "./store" import { invoice as total };

console.log(total(3))!;
```

Run `peak main.peak` from the folder containing main.peak and the store directory. It prints **36**. The lookup goes from `total` to `invoice` in the index, then to its declaration in billing. The alias changes only the name used by this importer.

## Resolve a path by hand

| Import | Where Peak looks |
| --- | --- |
| `"./store"` | The directory entry point `./store/index.peak` |
| `"./store/billing.peak"` | A file relative to the importing file |
| `"../billing.peak"` | A file one directory above the importing file |
| `"std/console"` | A standard module |

The first two routes expose different APIs. If billing exports a second function, a direct import can see it. The folder exposes it only if the index also exports it. A plain import into the index lets the index use a name internally.

## Reason about initialization

Imported modules run before the importing module's statements. Two import paths reaching the same module run its initialization once. An imported variable can reflect later changes in its defining module. Avoid reading an imported counter as if it were a snapshot.

A cycle can appear when billing imports a helper from its own directory index, which already depends on billing. Move the helper into a third file and import that file directly from both.

## Repair a broken import

Run `peak check main.peak` after each experiment.

- **C307** — Replace `"./store"` with `"./store/billing"`. Add the file extension or point to a directory with an index.
- **C308** — Import `subtotal` from billing. It exists but is private. Decide whether the public invoice operation already covers the use case.
- **C309** — Follow the cycle in the diagnostic. Renaming an import leaves the dependency in place.
- **C310** — A bare `"billing.peak"` is read as a module name. Use a relative path to identify a local file.
