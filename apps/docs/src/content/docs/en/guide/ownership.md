---
title: Sharing and moving structs
description: Predict which edits another name can see and decide when you need a separate struct or an exclusive owner.
order: 26
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/move.peak
  - examples/types/shared.peak
  - examples/types/records.peak
  - tests/language/ownership.test.peak
  - tests/language/views.test.peak
  - tests/language/records.test.peak
  - tests/errors/ownership.peak
  - tests/errors/closures.peak
  - tests/errors/variables.peak
  - crates/check/src/statements/bindings.rs
  - crates/check/src/statements/assign.rs
  - crates/check/src/ownership.rs
  - crates/check/src/effects.rs
---

Two desks are looking at the same seat in a theater. When one sells the seat, the other should see the sale. When a desk switches to a different seat, the original reservation should stay where it was. These two changes require different operations.

## Update a field or replace a binding?

Draw a line from each variable to the struct it refers to. `let desk = seat;` gives you two lines ending at one struct. The second name is an *alias*.


```peak
from "std/console" import { console };

struct Seat {
  row: int,
  taken: bool
}

const seat = Seat { row: 2, taken: false };
let desk = seat;
desk.taken = true;
console.log(seat.taken)!;
desk = Seat { row: 3, taken: false };
console.log("{seat.row} {desk.row}")!;
```

```text
true
2 3
```

The first assignment follows the line from `desk` and writes a field. Both names can read the new value. The next assignment redirects the line from `desk` to a new struct. Only `desk` changes its target.

`const seat` prevents replacing the value bound to `seat`. You can still write `seat.taken = true;` when the field is writable. The same distinction matters in a function: a parameter can refer to a struct that the function updates even though the parameter itself cannot be reassigned.

## Limit what one caller can change

Suppose a display can mark seats as taken but must leave the seating layout to the box office. Name the protected field in the type of the view.


```peak
from "std/console" import { console };

struct Seat {
  row: int,
  taken: bool
}

let seat = Seat { row: 2, taken: false };
let display: Seat { readonly row } = seat;
display.taken = true;
seat.row = 4;
console.log("{display.row} {seat.taken}")!;
```

```text
4 true
```

Try replacing `display.taken = true;` with `display.row = 5;`. Peak reports C271. The original `seat` still has write access, so changing its row immediately changes what the display reads. A method requiring write access to the protected field would also be rejected through the view (C272).

## Keep two versions

To compare two plans with different prices, create a second struct with `...` and override the field that changes.


```peak
from "std/console" import { console };

struct Plan {
  price: int,
  guests: string[]
}

let morning = Plan { price: 8, guests: ["Ada"] };
let evening = Plan { ...morning, price: 10 };
evening.guests.push("Ray");
console.log("{morning.price} {evening.price} {morning.guests.length}")!;
```

```text
8 10 2
```

The original price stays 8. Why does its guest count reach 2? Copying fields also copies the reference to the list. If the guest lists must change independently, construct a fresh list for the second plan, for example `guests: morning.guests.map(name => name)`. For data that must stay immutable, consider a `record` with readonly fields and collections of immutable values.

## Transfer exclusive access

When the desk finishes a proposal and a ticket takes over, you can ask Peak to check that the old names stop accessing the struct. Write `move` before the variable you are handing over.


```peak
from "std/console" import { console };

struct Seat {
  row: int,
  taken: bool
}

let proposed = Seat { row: 4, taken: false };
let preview = proposed;
let row = preview.row;
let ticket = move proposed;
ticket.taken = true;
proposed = Seat { row: 9, taken: false };
console.log("{row} {ticket.taken} {proposed.row}")!;
```

```text
4 true 9
```

`preview` is used for the last time before the transfer. `row` holds an integer, so printing it later requires no access to the seat. `ticket` now controls the original struct. Assigning a fresh seat to `proposed` makes that name usable again for a different seat.

The checker tracks which names can reach the same struct. A transfer invalidates the old name and its aliases. It can allow an earlier function call if it can prove the function did not retain the struct. Saving the struct in a list can prevent that proof.

## Diagnose a rejected transfer

Try these changes separately in the last example.

| Change | Reason | Repair |
| --- | --- | --- |
| Read `proposed.row` immediately after the transfer. | C275. That binding has moved. | Read `ticket.row` or assign a new struct first. |
| Read `preview.row` after the transfer. | C276. The old alias is still in use. | Save the number you need before the transfer. |
| Write `let n = move row;`. | C277. The source must be a struct variable. | Use `let n = row;` for an integer. |
| Insert `let saved = Some(proposed);` before the transfer. | C278. The option can hold another reference. | Store `Some(proposed.row)` if only the row is needed. |
| Move an outer struct from inside a loop. | C279. Another iteration could need it. | Create the struct inside the loop or move it after the loop. |

A transfer in one branch can make the old name unavailable where the branches meet. Either return from the branch that transfers the value or give the variable a fresh value on every path that needs it. If both desks should keep editing the same seat, ordinary sharing already expresses that decision.
