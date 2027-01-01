---
title: "Option and missing values"
description: "Distinguish an empty value from a missing one, chain lookups and decide when absence becomes an error."
order: 29
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/results.peak
  - tests/language/options.test.peak
  - tests/language/option_result.test.peak
  - tests/errors/results.peak
  - crates/check/src/errors.rs
  - crates/check/src/expressions/failures.rs
---

A booking board has two seats. The second guest left the name blank. A lookup for the third seat asks for a seat that does not exist. Returning an empty string in both cases would lose that distinction.

## Follow the two paths

```peak
from "std/console" import { console };

fn label(names: string[], index: int) -> Option<string> {
  let name = names[index]?;
  return Some("Guest: {name}");
}

let names = ["Eva", ""];
console.log(label(names, 0) catch "Vacant")!;
console.log(label(names, 1) catch "Vacant")!;
console.log(label(names, 2) catch "Vacant")!;
```

The lines are `Guest: Eva`, `Guest: ` and `Vacant`. Indexing a list produces an `Option<string>`. The second seat holds `Some("")`. Only the third lookup produces `None`.

Inside `label`, the question mark extracts the name from `Some`. On `None` it returns immediately from **that function**. The interpolation never runs for a missing seat. The caller chooses the word to display. A different caller can keep the option and count empty seats.

## Choose the operation by its return type

| You have | Use | What happens on absence |
| --- | --- | --- |
| A function from T to U | `map` | Skip the function and keep `None` |
| A function from T to Option of U | `and_then` | Skip the lookup and keep `None` |
| A condition on T | `filter` | Skip the predicate. A rejected value also becomes `None` |
| A replacement T | `catch value` or `or_else(value)` | Evaluate the replacement only now |
| A reason E | `ok_or(reason)` | Build `Err(reason)` only now |

Suppose a seat points to an optional booking. Using `map` preserves two questions: did we find the seat, and did it have a booking? The type is `Option<Option<Booking>>`. Use `and_then` when both missing cases should have the same meaning. For a nested option you already have, `flatten()` removes exactly one layer.

## Decide when to lose information

```peak
from "std/console" import { console };

let slots = [0, 4, 9];
let pick = (index: int) => slots[index]
  .filter(n => n > 0)
  .map(n => n * 2)
  .ok_or("No seats");

console.log(pick(1)!)!;
console.log(pick(0) catch -1)!;
console.log(pick(7) catch -1)!;
```

This prints `8`, `-1`, `-1`. The filter deliberately makes zero capacity and an invalid index indistinguishable. To tell them apart, apply `ok_or("Unknown seat")` **before** checking capacity and use a separate error for zero. Changing the message at the end cannot recover the original cause.

## Diagnose a type error

`Some(1) catch "missing"` triggers C209. The success value is an integer, so the fallback must produce an integer too. Convert the success to text with `Some(1).map(n => "{n}")` first. If a bare `None` lacks context, write `let seat: Option<int> = None;` so the compiler knows what a present value would contain.
