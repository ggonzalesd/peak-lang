---
title: Names, types and scope
description: Decide when to assign a new value, declare a new name or write a type.
order: 21
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/variables.peak
  - examples/basics/numbers.peak
  - tests/language/values.test.peak
  - tests/language/lists.test.peak
  - tests/errors/variables.peak
  - crates/check/src/statements/bindings.rs
  - crates/check/src/statements/assign.rs
---

Suppose a theater has 12 seats. As tickets sell, the number of free seats changes. The capacity stays the same. The box office also needs a label such as `"7/12"`. Should all three use the same variable?

## Follow a name through a block

Run each complete block on this page as its own file, as in [First program](../first-program/). Before running this one, predict which value of `free` the last line reads.


```peak
from "std/console" import { console };

const capacity = 12;
let free = capacity;
free -= 5;
let label = "{free} seats left";
{
  let free = "{free}/{capacity}";
  console.log(free)!;
}
console.log("{label}, {free + 1} after a cancellation")!;
```

```text
7/12
7 seats left, 8 after a cancellation
```

`const` fixes the binding: `capacity = 15;` would fail. `let` permits reassignment, so `free -= 5;` changes the integer in the existing binding. An assignment has to respect the type Peak inferred when it checked the declaration. `free = "7/12";` would fail with C288.

The second `let free` creates a new binding. Peak checks the right side before introducing the new name, so the braces in `"{free}/{capacity}"` read the outer integers. The result is a `string`. Inside the block, `free` now refers to that string. After the closing brace the outer integer is visible again, so `free + 1` adds two numbers.

The label is a snapshot. Computing a different count later does not reformat the string. When a display should track a changing value, build the text at the point where you display it.

## When to supply a type

A literal like `12` can stand on its own as an `int`. A list with no elements has no sample from which to infer its element type. Likewise, `None` says nothing about the type of the missing value. A type after the colon supplies this context.


```peak
from "std/console" import { console };

let readings: int[] = [];
let last: Option<int> = None;
for sample in [12, 16, 15] {
  readings.push(sample);
  last = Some(sample);
}
let (sum, count) = (readings.reduce(0, (a, b) => a + b), readings.length);
console.log("{sum / count} average, {last.or_else(0)} latest")!;
```

```text
14 average, 15 latest
```

The two empty states answer different questions. `readings` can hold many measurements. `last` can hold one measurement or none. On each iteration, `push` appends to the list and `Some(sample)` replaces the previous option. With these three samples, the sum is 43 and integer division gives 14. If the input can be empty, check `count` before dividing. The fallback on `last` only protects the lookup.

A type annotation can also guide a literal: `let channel: u8 = 7;` is valid. If you write `let n = 7;` first, `n` already has type `int`. Writing `let channel: u8 = n;` then gives C241. Check how you want to handle values outside the range before converting.

## Unpack before reusing a name

A tuple keeps its positions in order. Use `.0` or `.1` to read an individual position, or bind the parts at once.


```peak
from "std/console" import { console };

let a = 3;
let b = "seats";
let (b, a) = (a, b);
let (_, more) = (b, b + 1);
console.log("{b} {a}; next: {more}")!;
```

```text
3 seats; next: 4
```

The right side reads the old pair `(3, "seats")` in full. Only then does the declaration create a new integer `b` and a new string `a`. The next declaration skips its first position with `_`. You still need one position per tuple member, or Peak reports C297.

## Read a binding diagnostic

| Code | What to inspect | Typical change |
| --- | --- | --- |
| C299 | Is the list empty with no context? | Give it an element type, e.g. `let ids: int[] = [];`. |
| C241 | Does the initializer match the declared type? | Compare the expression's actual type with the annotation. |
| C288 | Are you assigning a different type to an existing name? | Keep the value and its display text in separate bindings. |
| C289 | Is the target a constant, parameter or loop variable? | Introduce a local `let` for the changing value. |

A fixed name can still refer to a struct with writable fields. See [Sharing and moving structs](../ownership/) for the difference between replacing a value and changing one of its fields.
