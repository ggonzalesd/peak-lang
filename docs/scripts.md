# Scripts and system access

The arguments, the environment, other programs and the exit status are in the
[README](../README.md#stdprocess). This is what is left.

## std/os

```ts
from "std/os" import { os, Platform, Arch };
from "std/fs" import { fs, WriteMode };
from "std/console" import { console };

if os.platform == Platform.Linux {
    console.log("Linux")?;
}

if os.arch == Arch.Arm64 {
    console.log("64-bit ARM")?;
}

let dir = os.configDir("peak")?;
let file = dir.join("settings.json");
fs.create_dir(dir).await?;
fs.write_text(file, "{}", mode: WriteMode.New).await?;
```

| Operation | Type | Meaning |
| --- | --- | --- |
| os.platform | Platform | Host operating system |
| os.arch | Arch | Peak executable architecture |
| os.tempDir() | Path | Default temporary directory |
| os.homeDir() | Path ! OsError | User home directory |
| os.configDir(app) | Path ! OsError | Application configuration |
| os.dataDir(app) | Path ! OsError | Persistent application data |
| os.cacheDir(app) | Path ! OsError | Regenerable application data |
| os.availableCpuCount() | int ! OsError | Estimated logical processors available to the process |

Platform and Arch are enums. Directory queries return platform-specific paths. [std/fs](fs.md) creates directories.

## std/assert

```ts
from "std/assert" import { assert };

let a = [10, 20, 30];
let b = a.clone();
assert(a == b);
assert(!(a is b));
```

assert evaluates the condition once and panics at the assertion site on failure. Possible ways to show values and the first difference include compiler capture of operands or assert.equal(a, b).
