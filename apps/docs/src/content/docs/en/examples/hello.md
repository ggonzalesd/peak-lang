---
title: hello.peak
description: Follow a calculation and print its result.
order: 60
---

Run this file from the root of the repository.

```text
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
