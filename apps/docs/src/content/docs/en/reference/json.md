---
title: "std/json"
description: "Choose between parsing and typed decoding, preserve the location of bad input and map external keys to fields."
order: 41
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/modules/json.peak
  - tests/examples/modules/json.out
  - tests/language/json.test.peak
  - tests/errors/derive.peak
  - libs/std/json/index.peak
  - libs/std/data/index.peak
  - crates/syntax/src/derive.rs
---

A warehouse receives parcels from another service. A missing note is fine. An identifier sent as text would break a numeric lookup. Check the shape of the incoming data where it enters the program.

## Choose an operation

| Operation | When to use it |
| --- | --- |
| `Json.decode<T>(text)` | You know the target type and want a failure if required data is wrong |
| `Json.parse(text)` | You need to inspect a value before deciding what it represents |
| `Json.encode(value)` | You have an encodable value and want JSON text |

## Decode a batch and keep the good items

```peak
from "std/console" import { console };
from "std/data" import { Decode };
from "std/json" import { Json };

@derive(Decode)
struct Parcel {
  @name("box_id") id: int,
  note: Option<string>
}

for raw in ["\{\"box_id\":7}", "\{\"box_id\":\"7\"}", "\{"] {
  let box = Json.decode<Parcel>(raw) catch error {
    console.log(error)!;
    continue;
  };
  let memo = box.note catch "unmarked";
  console.log("{box.id}: {memo}")!;
}
```

```text
7: unmarked
box_id: expected int, found string
line 1, column 2: expected a name in quotes, found the end
```

`@derive(Decode)` asks the compiler to generate the conversion for the struct. `@name("box_id")` associates the external spelling with `id`. In a Peak string, the backslash before the opening brace prevents interpolation. The JSON parser receives the brace itself.

The first parcel lacks a note, so decoding succeeds with `None`. The second contains a quoted identifier. Peak reports the actual type and the key that failed. The third input ends inside an object before the parser can read a key.

## Locate a failure

A line and column identify a syntax problem in the input. A field path identifies a conversion problem. Read `items[0].y` from left to right: the items field, the first element, then its y field. Converting a whole array with `Json.decode<Parcel[]>` gives one result for the batch. Parsing separate messages in a loop lets you keep the successful ones.

## Choose what to discard

For exploratory data, `Json.parse` followed by `data["city"]["name"].as_string().or_else("?")` lets missing or incompatible data display as a question mark. Keep the typed error for fields that affect billing or routing.

To send the parcel back, derive `@derive(Encode, Decode)` and call `Json.encode(box, indent: 2)` while the parcel is in scope. Test the external field names and optional values after a round trip. Whitespace can change when encoding.
