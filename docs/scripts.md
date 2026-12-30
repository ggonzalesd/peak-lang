# Scripts and system access

The entry file provides an implicit main with top-level .await and return. Falling through or using `return;` exits with 0. `return 2;` exits with 2. Within a function, return sends the result to its caller. Imported modules reject top-level return at compile time.

## std/process and std/env

```ts
from "std/process" import { process };
from "std/env" import { env };
from "std/console" import { console };

if process.args.length == 0 {
    console.error("Usage: cauce build.cau <mode>")?;
    return 2;
}

let mode = process.args[0]!;
let output = env.get("BUILD_DIR") catch "dist";
console.log("Building in {mode} mode into {output}")?;
```

With `cauce build.cau release`, process.args holds ["release"]. process.script identifies the entry script path. env.get returns Option<string>, including Some("") for an empty variable. Plans include working directory and child process management in process and environment enumeration and mutation in env.

## std/os

```ts
from "std/os" import { os, Platform, Arch };
from "std/fs" import { fs };
from "std/console" import { console };

if os.platform == Platform.Linux {
    console.log("Linux")?;
}

if os.arch == Arch.Arm64 {
    console.log("64-bit ARM")?;
}

let dir = os.configDir("cauce")?;
let file = dir.join("settings.json");
fs.createDir(dir, parents: true, existOk: true).await?;
fs.writeText(file, "{}", overwrite: false).await?;
```

| Operation | Type | Meaning |
| --- | --- | --- |
| os.platform | Platform | Host operating system |
| os.arch | Arch | Cauce executable architecture |
| os.tempDir() | Path | Default temporary directory |
| os.homeDir() | Path ! OsError | User home directory |
| os.configDir(app) | Path ! OsError | Application configuration |
| os.dataDir(app) | Path ! OsError | Persistent application data |
| os.cacheDir(app) | Path ! OsError | Regenerable application data |
| os.availableCpuCount() | int ! OsError | Estimated logical processors available to the process |

Platform and Arch are enums. Directory queries return platform-specific paths. [std/fs](fs.md) creates directories. Here existOk allows reuse of an existing directory. If the file exists, writeText fails and preserves its contents.

## std/assert

```ts
from "std/assert" import { assert };

let a = [10, 20, 30];
let b = a.clone();
assert(a == b);
assert(!(a is b));
```

assert evaluates the condition once and panics at the assertion site on failure. Possible ways to show values and the first difference include compiler capture of operands or assert.equal(a, b).
