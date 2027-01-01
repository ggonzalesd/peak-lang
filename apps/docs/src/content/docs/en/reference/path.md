---
title: "std/path"
description: "Predict how Peak combines path segments, handles parent directories and splits a file name."
order: 40
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/modules/files.peak
  - tests/language/path.test.peak
  - libs/std/path/index.peak
---

The `path` object operates on strings. It uses `/` and never queries the file system. A path can normalize successfully even if nothing exists at that location.

## Join and normalize

```peak
from "std/console" import { console };
from "std/path" import { path };

let file = path.join("reports/daily", "../sales.test.csv");
console.log(file)!;
console.log(path.stem(file))!;
console.log(path.extension(file) catch "unknown")!;
```

Output, one line per call: `reports/sales.test.csv`, `sales.test`, `csv`.

`join(first, second)` inserts a slash between nonempty parts and calls `normalize`. If one side is empty, it normalizes the other side. A leading slash in the second part does **not** replace a nonempty first part.

| Expression | Result | Reason |
| --- | --- | --- |
| `path.join("out", "/a")` | `"out/a"` | Repeated separators collapse |
| `path.normalize("a/../../b")` | `"../b"` | One parent remains unresolved |
| `path.normalize("/../b")` | `"/b"` | An absolute path stays under its root |
| `path.normalize("a/..")` | `"."` | The relative path becomes empty |

## Extract a component

- `name("logs/api/")` returns `"api"`. The root has an empty name.
- `stem("a.test.peak")` returns `"a.test"`. Only the final extension is removed.
- `extension(".gitignore")` and `extension("v1.2/Makefile")` both return `None`. Only the last component matters.
- `parent("/etc")` returns `Some("/")`. Both `parent("/")` and `parent("main.peak")` return `None`.
- `is_absolute("/etc")` returns `true`. The same call on `"etc"` returns `false`.

## When a path leaves a folder

`path.join("uploads", "../draft")` produces `"draft"`. If you need the file to stay inside uploads, joining alone does not establish that property. A text operation also cannot tell you where a symbolic link points.
