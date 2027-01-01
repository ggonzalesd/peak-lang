---
title: "Strings, characters and bytes"
description: "Choose the right unit for a length limit, extract a substring and interpret Unicode positions."
order: 24
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/text.peak
  - tests/examples/basics/text.out
  - tests/language/strings.test.peak
  - tests/errors/text.peak
  - crates/vm/src/exec/text.rs
---

A label must fit in five bytes on a device. The user enters three characters. Will the label fit? That depends on which characters they used.

## Measure the same string twice

```peak
from "std/console" import { console };

let tag = "Añ😀";
console.log("{tag.length} / {tag.byte_length}")!;
console.log(tag.slice(1, 3) catch "?")!;
for c in tag.chars() {
  console.log("{c}: {int(c)}")!;
}
```

```text
3 / 7
ñ😀
A: 65
ñ: 241
😀: 128512
```

`length` counts Unicode scalar values. `byte_length` counts bytes in UTF-8. The A takes one byte, the ñ takes two and the emoji takes four. The label exceeds the device limit by two bytes. To enforce this particular limit, compare `tag.byte_length <= 5`.

## Extract a range

The two arguments of `slice` are character positions. Start at zero and leave out the end position. The interval from 1 to 3 includes ñ and the emoji. Passing 7 as the end because the string has seven bytes gives `None`. The example uses `catch` to choose a replacement.

A slice at the end, `tag.slice(3, 3)`, gives `Some("")`. An empty slice at a valid position differs from an invalid interval. Preserve the [Option](../options/) if the caller needs to distinguish those cases.

## Inspect a character

A single-quoted literal like `'ñ'` has type `char`. Double quotes produce a string. In the loop, `int(c)` gives the character's code point. For a byte-oriented protocol, iterate over `tag.bytes()` instead. The same input gives seven iterations.

## Count what the user sees

Compare `"ñ"` with `"n\u{303}"`. The latter uses a separate combining tilde. They can look alike on screen while their lengths are one and two. A slice of the first scalar in the second string leaves just the n. Take that distinction into account before truncating a display name.
