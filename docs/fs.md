# Files and paths in Peak

## Writing and creation

`fs.writeText(path, text)` creates a new file exclusively. If the destination exists, it returns IoError and preserves the contents. Checking existence separately would introduce a race between concurrent creators.

```ts
from "std/fs" import { fs };

fs.writeText("notes.txt", "First entry").await?;
fs.appendText("notes.txt", "\nSecond entry").await?;
fs.writeText("notes.txt", "Restart", overwrite: true).await?;
```

overwrite allows replacement. Partial write guarantees and appendText behavior for missing files remain open.

## Reading and traversal

```ts
from "std/fs" import { fs };
from "std/console" import { console };

let text = fs.readText("settings.json").await catch err {
    match err {
        IoError.NotFound => "{}",
        _ => fail err,
    }
};

for await? line in fs.lines("server.log") {
    if line.contains("ERROR") {
        console.log(line)?;
    }
}
```

lines opens the file when iteration begins and closes it on exhaustion, break, return or propagated failure. It uses the same AsyncIterator<string, IoError> protocol as stdin.lines().

| std/fs operation | Result after .await? |
| --- | --- |
| readText(path) | string |
| readBytes(path) | u8[] |
| writeText(path, text, overwrite: false) | void |
| appendText(path, text) | void |
| copy(from, to) | void |
| move(from, to) | void |
| remove(path) | void |
| createDir(path, parents: true, existOk: true) | void |
| metadata(path) | Metadata |

All operations can fail with IoError. Named arguments show call options. Replacement policy for copy and move remains open.

## Paths

Path is an immutable struct. Path.new joins segments using platform conventions. dir.join(name) creates a new path with the additional segment. File operations accept string and Path. Inspecting path components requires no filesystem access.

```ts
from "std/path" import { Path };
from "std/fs" import { fs };
from "std/console" import { console };

let file = Path.new("src", "users", "profile.peak");
console.log(file.name, file.stem)?;  // profile.peak profile
console.log(file.extension)?;        // Some("peak")
console.log(file.parent)?;           // Some containing the parent directory path

for await? entry in fs.walk("src", recursive: true) {
    if entry.isFile() && entry.path.extension == Some("peak") {
        console.log(entry.path)?;
    }
}
```

## Proposed synchronous variant

Try a separate module for thread-blocking calls. Import alias syntax remains under review.

```ts
from "std/fs" import { fs };
from "std/fs/sync" import { fs as blocking };

let a = fs.readText("a.txt").await?;
let b = blocking.readText("b.txt")?;
```
