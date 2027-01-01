---
title: "First program"
description: "Write a script, follow a value through the compiler and learn why logging ends in an exclamation mark."
order: 20
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/hello.peak
  - tests/examples/basics/hello.out
  - tests/language/values.test.peak
  - tests/errors/results.peak
  - crates/check/src/expressions/names.rs
  - crates/cli/src/help.rs
---

How many pieces are in three boxes of eight? Save this as `stock.peak`. The file itself is the entry point. Peak runs its top-level statements in order.

```peak
from "std/console" import { console };

let boxes = 3;
let per_box = 8;
let pieces = boxes * per_box;
console.log("{boxes} x {per_box} = {pieces}")!;
```

## Check, then run

```sh
peak check stock.peak
peak stock.peak
```

The check reads imports and verifies types without printing the inventory. Running the program prints **3 x 8 = 24**. If you built from source and did not add Peak to your PATH, use `./build/peak` from the repository root.

## Read the program in three steps

1. `from` selects the standard console module and `import` brings the name `console` into this file. Braces here select names.
2. The compiler infers two integers. The product is computed before the call. Inside a quoted string, braces insert the values into text.
3. `console.log` writes a line and returns a result. The final `!` stops the program if writing fails. The semicolon ends the statement.

## Learn from a diagnostic

Remove the final `!` and run `peak check stock.peak`. C285 asks you to handle the result. Put the mark back, change `boxes` to 5 and predict the output before running again.

## Choose a reading path

- **Learn the language** — Start with [variables](../bindings/), then [functions](../functions/) and [control flow](../control-flow/).
- **Read unfamiliar code** — Compare [missing values](../options/) with [errors](../errors/) to understand `?`, `!` and `catch`.
- **Organize a project** — Split files with [modules](../modules/) and check behavior with [tests](../testing/).
- **Coordinate work** — Start with [tasks](../tasks/) and then [parallel computation](../parallel/).
