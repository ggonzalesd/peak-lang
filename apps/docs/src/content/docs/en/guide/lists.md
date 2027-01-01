---
title: Lists, arrays and loops
description: Choose a collection by its size, handle a missing position and decide when a loop should finish.
order: 25
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/lists.peak
  - tests/language/lists.test.peak
  - tests/language/list_functions.test.peak
  - tests/errors/lists.peak
  - libs/std/prelude/index.peak
  - crates/check/src/expressions/member.rs
  - crates/check/src/lists.rs
  - crates/vm/src/exec/list.rs
---

A game gives each player three equipment slots and a bag that can grow. Both hold strings. Only the slot count is part of the rules.

## Choose by size

Use `string[3]` for exactly three strings. A `string[]` list can grow and shrink. The literal `["coin"]` makes a list when Peak has no reason to expect a fixed size. Give an empty list an element type, as in `let bag: string[] = [];`.

```peak
from "std/console" import { console };

let slots: string[3] = ["map", "lamp", "key"];
let first: string = slots[0];
let i = 3;
let picked: Option<string> = slots[i];
let bag = ["coin"];
bag.push("gem");
console.log("{first} / {picked catch "empty"} / {bag.length}")!;
```

Output

```text
map / empty / 2
```

The slot numbers start at zero. What you get back depends on what the compiler knows **at the indexing expression**.

| Read | Type | Reason |
| --- | --- | --- |
| `slots[0]` | `string` | The literal fits the fixed length. |
| `slots[i]` | `Option<string>` | The position comes from a variable. |
| `bag[0]` | `Option<string>` | The bag could be empty. |

Change `slots[0]` to `slots[3]` and the compiler rejects the program (C304). With a variable holding 3, the read returns `None`. Here `catch "empty"` supplies a label for that case. If an empty slot and an item named "empty" need different behavior, keep the `Option` and match it.

A fixed length still allows you to replace an element. Calling `slots.push("hat")` would change the length, so it gives C301. Use `readonly string[3]` when you also want to forbid replacement through that array.

## Replace, append or copy

An assignment such as `shared = row` gives you another way to reach the same list. A write through either name affects what the other name reads. Call `clone()` before you change the order or replace an element if you need the original positions later.

```peak
from "std/console" import { console };

let row = [3, 6];
let shared = row;
let copy = row.clone();
shared[0] = 8;
if let .Err(_) = row.set(2, 9) {
  console.log("no slot")!;
}
console.log("{row[0]!} / {copy[0]!} / {row.length}")!;
```

Output

```text
no slot
8 / 3 / 2
```

The write through `shared` reached `row`. The copy kept the old number. A clone copies the container, so a struct stored in two lists can still be shared.

- `row[i] = value` requires an existing position. If it is missing, execution stops.
- `row.set(i, value)` returns a result. The example handles its error and continues with the original length.
- `row.push(value)` adds a new position at the end.

Be careful with repetition. Peak rejects `[[0; 3]; 2]` with C306 because both positions would share one mutable row. Build a fresh row on each pass.

```peak
from "std/console" import { console };

let grid: int[][] = [];
for _ in 0..2 {
  grid.push([0; 3]);
}
grid[0]![1] = 7;
console.log("{grid[0]![1]!} / {grid[1]![1]!}")!;
```

Output

```text
7 / 0
```

The first `!` in `grid[0]![1]` takes the row out of the optional read. We know that row exists because we just inserted two. A column chosen by a user is a good reason to prefer `set`.

## Traverse once with a loop

In a loop over pairs, `(name, weight)` unpacks each tuple. This makes the decision to skip a heavy item live next to the code that records an accepted one.

```peak
from "std/console" import { console };

let weights: int[] = [];
for (name, weight) in [("map", 1), ("stone", 9), ("lamp", 3)] {
  if weight > 5 {
    continue;
  }
  weights.push(weight);
  console.log(name)!;
}
let load = weights.reduce(0, (total, kg) => total + kg);
console.log("{load} kg")!;
```

Output

```text
map
lamp
4 kg
```

A loop over a list takes its length when the loop starts. Appending work during that loop leaves it for a later pass.

```peak
from "std/console" import { console };

let jobs = [2, 4];
for job in jobs {
  jobs.push(job + 1);
}
console.log(jobs.map(n => "{n}").join(", "))!;
```

Output

```text
2, 4, 3, 5
```

Only 2 and 4 generated new jobs. For a queue where new jobs must also run, keep a position and test `position < jobs.length` on every pass. Decide what eventually stops adding jobs. In this example every job creates another one, so that approach would never finish.

## Choose a method by the answer you need

Use `filter` to keep elements and `map` to produce one new value per element. Both build a new list. Sorting changes the receiver, so sorting the filtered list leaves the original order available for a second report.

```peak
from "std/console" import { console };

let times = [8, 2, 6, 5];
let fast = times.filter(t => t < 7);
fast.sort();
let labels = fast.map(t => "{t} ms");
console.log(labels.join(" | "))!;
console.log(times[0] catch 0)!;
```

Output

```text
2 ms | 5 ms | 6 ms
8
```

To find the first qualifying time, `times.find(t => t < 7)` would give `Some(2)`. It can stop as soon as a time qualifies. To get a total, `reduce` passes the running value and the next element to your function, starting with the seed you supply.

An empty input is a good test of a requirement like “all readings must be positive”. What should happen if the sensor sent nothing?

```peak
from "std/console" import { console };

let data: int[] = [];
console.log(data.any(n => n > 0))!;
console.log(data.all(n => n > 0))!;
console.log(data.reduce(10, (acc, n) => acc + n))!;
console.log(data.find(n => n > 0) catch -1)!;
```

Output

```text
false
true
10
-1
```

`all` finds no counterexample, so it returns `true`. To require at least one measurement too, write `!data.is_empty() && data.all(n => n > 0)`. The seed of `reduce` survives unchanged, and `find` returns `None`. The last line chooses -1 for display only.
