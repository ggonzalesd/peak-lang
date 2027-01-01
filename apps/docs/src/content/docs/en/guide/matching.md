---
title: Enums and pattern matching
description: Represent alternatives with their data, combine conditions and let the compiler find missing cases.
order: 28
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/enums.peak
  - examples/basics/match.peak
  - tests/language/match.test.peak
  - tests/language/match_nested.test.peak
  - tests/language/match_values.test.peak
  - tests/errors/match_values.peak
  - crates/check/src/matching/deep.rs
  - crates/check/src/matching/variants.rs
  - crates/check/src/matching/useful.rs
---

An event can be free, have seats for sale or be closed for a reason. A pair of flags like `free` and `closed` can both be true. A separate `reason` field can survive long after reopening. Give each possible state its own variant so that selecting a state also selects which data is available.

## Build a value and unpack it

Use `Entry.Free` for a case with no extra data. `Entry.Closed("snow")` carries a string. The constructor `Entry.Seats` expects one integer. Decide what that number represents before you write the patterns. Here it counts seats remaining.

```peak
from "std/console" import { console };

enum Entry {
  Free,
  Seats(int),
  Closed(string)
}

fn label(entry: Entry) -> string {
  return match entry {
    .Free => "walk in",
    .Seats(0) => "sold out",
    .Seats(n) => {
      let price = n * 5;
      "{n} seats, {price} credits"
    },
    .Closed(reason) => "closed: {reason}"
  };
}

for entry in [Entry.Free, Entry.Seats(0), Entry.Seats(3), Entry.Closed("snow")] {
  console.log(label(entry))!;
  if let Entry.Closed(reason) = entry {
    console.log("alert: {reason}")!;
  }
}
```

Output

```text
walk in
sold out
3 seats, 15 credits
closed: snow
alert: snow
```

The function uses `match` as an expression. Peak evaluates the subject once and runs the first matching arm. Within the pattern, the leading dot takes the enum type from the subject. Outside the match the example uses the full name `Entry.Closed`.

Look at the difference between two patterns.

- `.Seats(0)` tests a literal. It catches a sold-out event.
- `.Seats(n)` introduces a name for the number inside that variant. It would also accept zero, so it belongs after the specific case. The name only exists inside that arm.

The block computes a price and ends with a string expression **without a semicolon**. That string supplies the value of the arm. A `return` inside the block leaves the entire function.

Think about what happens with `Entry.Seats(-1)`. The type permits it. A variant relates a state to the type of its data. To guarantee nonnegative counts, validate the count when accepting input, before passing it to `label`.

## Choose how much to cover

The label must have a value for each event. The alert is only useful for a closure. The example therefore uses `match` for the label and `if let Entry.Closed(reason) = entry` for the alert. If the condition fails, execution carries on after the block.

What if a new `Postponed(string)` variant arrives next month? The compiler will ask for its label (C249). The alert remains specific to closures. A catch-all `_` in the label would silently assign the new state an existing policy. Spell out each variant when new states deserve an explicit decision.

## Test boundaries before adding a default

A range `start..end` excludes the upper endpoint. Adding `=` includes it. When the subject is an integer, try the values on both sides of a boundary.

```peak
from "std/console" import { console };

fn band(minutes: int) -> string {
  return match minutes {
    0 => "now",
    1..5 => "soon",
    5..=15 => "later",
    _ => "check the time"
  };
}

for value in [0, 4, 5, 15, 16] {
  console.log(band(value))!;
}
```

Output

```text
now
soon
later
later
check the time
```

At 5, the first range has already ended. The second includes 15. The final `_` handles every remaining integer, including negative minutes. If negative values indicate a bug, handle them before relying on a default.

## Combine conditions with a tuple

Consider a booking service that sometimes has no seat count. A known zero and a missing count both put the user on a waiting list. Members get priority when one to three seats remain.

```peak
from "std/console" import { console };

fn offer(seats: Option<int>, member: bool) -> string {
  return match (seats, member) {
    (.None, _) | (.Some(0), _) => "wait",
    (.Some(1..=3), true) => "priority",
    (.Some(n), _) => "available: {n}"
  };
}

console.log(offer(None, true))!;
console.log(offer(Some(3), true))!;
console.log(offer(Some(4), true))!;
console.log(offer(Some(2), false))!;
```

Output

```text
wait
priority
available: 4
available: 2
```

Read the patterns as a small decision table.

| Seat count | Member | Outcome |
| --- | --- | --- |
| Unknown or zero | Either | Wait |
| 1 through 3 | Yes | Priority |
| 1 through 3 | No | Show the count |
| 4 or more | Either | Show the count |

The tuple requires both parts to match. The `|` operator accepts either pattern. Inside `.Some(1..=3)`, the range tests the number held by the option. Each `_` ignores one part. The final `.Some(n)` picks up every remaining count, including a small count for a nonmember.

Try changing the final pattern to `(.Some(n), false)`. Now a member requesting four seats has no answer. Peak can detect missing combinations even when every variant name appears somewhere in the match.

## Read a diagnostic as a test case

- **C249** means some input has no arm. Look for a missing tuple or nested variant and try that input.
- **C247** means an earlier arm already covers a case. Move the narrower case first or remove a redundant one. For instance, placing `.Seats(n)` above `.Seats(0)` makes the latter unreachable.
- **C248** means the results disagree. If one arm gives a number and the others give strings, choose one return type or wrap the different outcomes in another enum.
- **C246** can indicate a pattern with the wrong type or syntax. Inside an option pattern, write `.Some(.None)` for an outer value containing an empty option. The dot identifies the nested variant.
