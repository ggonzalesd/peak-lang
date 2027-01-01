---
title: hello.peak
description: Follow a calculation and print its result.
order: 60
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/hello.peak
  - tests/examples/basics/hello.out
  - tests/language/values.test.peak
  - tests/language/asserts.test.peak
  - crates/check/src/statements/bindings.rs
  - crates/check/src/expressions/names.rs
---

Run this file from the root of the repository.

```peak
from "std/console" import { console };

let value = 7;
let twice = value * 2;
let result = twice * 3;
console.log(result)!;
```

```sh
./build/peak examples/basics/hello.peak
```

Output → `42`.

## Trace the data and predict a change

| Name | Expression | Value |
| --- | --- | --- |
| `value` | Initial literal | 7 |
| `twice` | `value * 2` | 14 |
| `result` | `twice * 3` | 42 |

Change the initial 7 to 8. Will the other two names update? Editing the first line of the calculation and running it again gives 48. Adding `value = 8;` just before printing still gives 42. The multiplication has already run and the integer in `result` keeps its computed value.

## Check the prediction

Insert `assert(result == value * 6);` after the reassignment and before printing. The assertion fails in the second version because it compares 42 with 48. Move the reassignment before the calculation of `twice` to make the assertion pass.

Read [variables and scope](../../guide/bindings/) to understand when a name changes, then [ownership](../../guide/ownership/) to compare two names pointing to the same struct.
