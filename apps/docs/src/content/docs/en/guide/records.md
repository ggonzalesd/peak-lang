---
title: Structs and records
description: Decide who can edit a value, which fields a copy shares and how to preserve earlier versions.
order: 27
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/anonymous.peak
  - examples/types/structs.peak
  - examples/types/records.peak
  - tests/language/structs.test.peak
  - tests/language/records.test.peak
  - tests/language/ownership.test.peak
  - tests/errors/records.peak
  - tests/errors/structs.peak
  - crates/check/src/records.rs
  - crates/check/src/statements/assign.rs
---

Imagine a map editor. Two panels can edit the same draft. The undo history must still show what the user saw five minutes ago. These requirements lead to different choices in Peak.

## Name fields when they explain the data

A tuple such as `(2, 3)` works well when the meaning of each position is clear at the call site. An anonymous `struct` gives the values names. Its fields may appear in a different order in the type annotation.

```peak
let point = struct { y: 3, x: 2 };
let position: struct { x: int, y: int } = point;
let pair = (position.x, position.y);
let (column, row) = pair;
console.log("{column}, {row}");
```

Output

```text
2, 3
```

Use a named type once several functions need the same vocabulary or you want to attach methods with `impl`. Constructors name their fields. If a variable has the same name as a field, you can write `Meter { total }` instead of `Meter { total: total }`. Peak evaluates field expressions in the order you write them, even when the declaration uses another order.

## Give two panels the same draft

A `struct` lets you change individual fields. Marking `id` as `readonly` keeps the identity of the draft stable while the title and tags change. Before running this, predict which title and tags the original panel will display.

```peak
struct Draft {
  readonly id: int,
  title: string,
  tags: string[]
}

let page = Draft { id: 7, title: "Map", tags: ["trail"] };
let alias = page;
alias.title = "New map";
let fork = Draft { ...page, title: "Night map" };
fork.tags.push("dark");
console.log(page.title);
console.log(page.tags.join(", "));
console.log(fork.title);
```

Output

```text
New map
trail, dark
Night map
```

There are two different operations here.

1. `let alias = page;` refers to the same draft. Changing its title updates the draft seen from both panels.
2. `Draft { ...page, title: "Night map" }` creates a second draft. It copies the fields you omit. Both drafts still refer to the same list of tags, which explains why "dark" appears on the original.

For an independent list of strings, write `Draft { ...page, title: "Night map", tags: page.tags.clone() }`. Now adding a tag affects only the fork. For a list of mutable objects, also decide whether you need independent elements.

The source after `...` must have the same named type. Peak evaluates it once, before the replacement fields. Put it first and use it once (C255). A misspelled field gives C251. Omitting a required field without a source gives C254.

## Limit writes through one name

Suppose a display function should only read a meter. You still want the counter that owns the meter to update it. Use a type with a field restriction to give the display code a narrower view.

```peak
struct Meter { total: int }

fn show(m: Meter { readonly total }) -> string {
  return "{m.total} km";
}

let meter = Meter { total: 4 };
let view: Meter { readonly total } = meter;
meter.total += 3;
console.log(show(view));
```

Output

```text
7 km
```

The annotation `Meter { readonly total }` stops `view.total = 0` at compile time (C271). It leaves the original meter writable, so the view sees the update to 7. Use this when a live display should stay current. An undo history needs a different guarantee.

## Store snapshots with a record

A `record` guarantees that the fields and the data reachable through them cannot change. To add a tag, construct a new revision. The caller decides whether to keep both versions.

```peak
record Revision {
  title: string,
  tags: readonly string[]
}

impl Revision {
  fn tag(this, name: string) -> Self {
    let updated = this.tags.to_mutable();
    updated.push(name);
    return Self {
      ...this,
      tags: updated.to_readonly()
    };
  }
}

let first = Revision { title: "Map", tags: ["trail"] };
let next = first.tag("dark");
console.log(first.tags.join(", "));
console.log(next.tags.join(", "));
console.log(first == Revision { title: "Map", tags: ["trail"] });
```

Output

```text
trail
trail, dark
true
```

The call `first.tag("dark")` passes the original revision as `this`. The method returns another value of its own type, `Self`. Its steps tell you where the copies happen.

1. `to_mutable()` copies the tags into a list that accepts writes.
2. `push` edits that working list.
3. `to_readonly()` copies the result so later writes through the working list cannot change the saved tags.
4. `...this` keeps the title and the explicit `tags` field supplies the new list.

Peak compares records of the same type by their data. The last line builds a fresh revision and still prints `true`. This also allows two independently constructed, equal records to refer to the same entry in a `Map`.

## Use a record without declaring it

When the fields travel together only once, write the record where you need it. It follows the same rules as one with a name: nothing changes, and it can go to another thread.

```peak
type Size = record { width: int, height: int };

fn area(size: Size) -> int { size.width * size.height }

let (width, height) = (3, 4);
let size = record { height, width };
console.log(area(size), size == record { width: 3, height: 4 });
```

Output

```text
12 true
```

The order of the fields does not matter: two records without a name and with the same fields have the same type. One with a name is always another type, even with the same fields.

## Diagnose a mutable field in a record

If you change `tags: readonly string[]` to `tags: string[]`, C340 identifies a possible change inside the record. The compiler follows nested types too. `Draft[]` gives the same error, because every draft title would still be editable. In `readonly Draft[]` nobody can edit the list or its drafts, so a record can store it.

A list literal like `["trail"]` can be built directly as a readonly field. When the list already exists as a mutable variable, Peak requires an explicit `.to_readonly()` (C273). Otherwise someone with the old variable could edit the saved revision. When constructing many revisions, account for the cost of copying the tag list twice per edit. If you only save on demand, accumulate edits in a draft and make one readonly copy at save time.
