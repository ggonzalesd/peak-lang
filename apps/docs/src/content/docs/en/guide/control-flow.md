---
title: "Conditions and loops"
description: "Choose a stopping rule, trace skipped work and avoid off-by-one errors in a range."
order: 23
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/loops.peak
  - examples/basics/branches.peak
  - tests/language/control_flow.test.peak
  - tests/language/asserts.test.peak
  - tests/errors/control_flow.peak
  - crates/check/src/statements/loops.rs
  - crates/check/src/statements/conditional.rs
---

A sensor sends negative numbers while it warms up. A reading above ten ends the sample. What should happen to the remaining readings?

## Skip one value or end the sample

```peak
from "std/console" import { console };

let readings = [-1, 3, 0, 8, 21, 4];
let total = 0;
for n in readings {
  if n < 0 {
    continue;
  }
  if n > 10 {
    break;
  }
  total += n;
}
console.log(total)!;
```

| Reading | Action | Total after the step |
| --- | --- | --- |
| -1 | `continue` skips the addition | 0 |
| 3, 0, 8 | Add each reading | 11 |
| 21 | `break` exits the loop | 11 |
| 4 | Never visited | 11 |

The console prints **11**. Replace `break` with `continue` to reject only the high reading. Now the last 4 counts too and the sum is 15. That single keyword encodes whether the sensor has stopped working or sent one bad reading.

## Select a loop

| Form | When to use it |
| --- | --- |
| `for value in values` | Process elements without tracking a position |
| `for i in 0..count` | Visit exactly count indices when count is positive |
| `for n in 1..=limit` | Include the last number, for example a page number |
| `for remaining > 0` | Check a condition before every iteration, including the first |
| `loop` | Decide when to leave inside the body with `break` or `return` |

`3..3` is empty. `3..=3` visits 3 once. Starting above the end gives zero iterations even for an inclusive range. For a list of length three the valid indices are 0, 1 and 2. Using `0..=3` would also request index 3.

## Test a condition safely

An `if` or conditional `for` needs a boolean. With an integer counter, write `if count > 0`. A bare `if count` gives C216. Peak evaluates `&&` from left to right and stops at a false operand. In `divisor != 0 && total / divisor > 2`, zero prevents the division from running.

## Leave the right loop

```peak
from "std/console" import { console };

let rows = [[2, 4], [0, 8], [6, 7]];
let sum = 0;
'row: for row in rows {
  for value in row {
    if value == 0 {
      continue 'row;
    }
    sum += value;
  }
}
console.log(sum)!;
```

This prints **19**. The label on the outer loop tells `continue` to skip the rest of the row, including 8. Without the label it would skip just the zero and print 27. A plain `break` inside the inner loop would also skip 8 here. Use `break 'row;` to stop processing **all** rows at the first zero.

Try changing the second row to `[5, 0, 8]`. The five has already been added when the loop reaches zero. If a zero should invalidate the entire row, accumulate a local subtotal and add it to the grand total only after the inner loop finishes.
