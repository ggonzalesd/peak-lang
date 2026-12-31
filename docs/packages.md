# Packages, workspaces and dynamic imports

Design proposal. A package declares dependencies in cauce.toml. Workspace members share cauce.lock. The global cache stores content. Each import resolves relative to its declaring package.

The local part is implemented: `cauce.toml`, workspaces, catalogs, `path:`,
aliases, `cauce init` and `cauce run`. The README describes [it](../README.md#packages),
with one text for each source instead of the tables of the examples below.
GitHub, `cauce.lock`, the cache, `add`, `install`, `update` and `vendor` are implemented too.
Pending: `publish`, registries, other Git servers and the configuration of the user.

## Decisions

These points are settled and take priority over the examples below.

- `export` marks public names. `src/lib.cau` is the entry of a package, and other packages see only what it exports. Imports between files work today, as the [README](../README.md) describes.
- File paths include `.cau`. A path without it names a folder with an `index.cau`.
- The global configuration of the user holds the defaults and the `cauce.toml` of a project can change them, including where dependencies are stored or linked.
- One `cauce.lock` and one optional `vendor/` in the workspace root. Dependencies live in the global cache.
- GitHub releases distribute packages at first. `cauce.toml` is also the published manifest.

- Versions are exact. `cauce update` changes them.
- Standard modules live in `libs/std/<name>`, with the API in Cauce and the low level in C.

## Example repository

```text
shop/
  cauce.toml
  cauce.lock
  apps/api/cauce.toml
  apps/api/src/main.cau
  shared/cauce.toml
  packages/users/cauce.toml
  packages/users/src/lib.cau
```

The root discovers members and defines a named registry.

```toml
[workspace]
members = ["apps/*", "packages/*"]

[registries.company]
url = "https://packages.example.com"
```

apps/api/cauce.toml chooses the names visible to the script.

```toml
[package]
name = "api"
version = "0.1.0"

[aliases]
"@" = "./src"

[dependencies]
users = { workspace = "users", version = "1.0.0" }
log = { package = "structured-log", version = "2.0.3" }
router = { github = "some/router", tag = "v3.4.0" }
reports = { git = "https://git.example.com/team/reports.git", branch = "release" }
auth = { registry = "company", package = "auth-client", version = "3.0.0" }
shared = { path = "../../shared" }
```

A workspace reference requires a compatible local member. Installation reports missing members and version conflicts. Reject duplicate member names. When preparing a published package, replace local references with the corresponding published member versions.

packages/users/cauce.toml declares another version of the same library. Import names are local to each package.

```toml
[package]
name = "users"
version = "1.0.0"

[exports]
"." = "./src/lib.cau"

[dependencies]
log = { package = "structured-log", version = "2.0.0" }
```

```ts
from "users" import { User };
from "log" import { log };
from "@/config.cau" import { Config as AppConfig };
```

api gets log 2.0.3 and users gets 2.0.0. Reserve std/. Resolve ./ and ../ relative to the importing file and aliases relative to their declaring manifest. Try explicit export and public subpaths in exports. Private external package paths lie outside the public API.

## Workspace catalogs

The root manifest centralizes preferred sources and versions in a catalog. Named catalogs support multiple release lines.

```toml
[catalog]
log = { package = "structured-log", version = "2.0.3" }
router = { github = "some/router", tag = "v3.4.0" }

[catalogs.legacy]
log = { package = "structured-log", version = "2.0.0" }
```

In api, replace the previous log and router entries.

```toml
[dependencies]
log = "catalog:"
router = "catalog:"
```

In users, declare `log = "catalog:legacy"` under dependencies. Try `audit = { catalog = "default", key = "log" }` for a different local alias. Reserve default for the primary catalog. Each reference must exist and resolve to a concrete source. Avoid recursive catalogs. Replace references with portable specifications at publication. The lock records the resolved source and revision.

A catalog entry makes a dependency available to members. Only members listing it in dependencies can import it.

## Import syntax under review

```ts
from "users" import { User, findUser as find };
import "reports" as reports;
```

Use from first for selected symbols and import with as for a namespace. Both consult public exports. Local dependency names can select two versions in one file. Keep historical examples until syntax stabilizes. Pick a single word order for symbol imports.

## Resolution, caching and distribution

Start with exact versions. A version like "2.0.3" selects the official registry. Choose exactly one Git reference from tag, branch and rev. Explore remote archives via url with HTTPS or FTPS and a pinned digest.

| Location | Contents |
| --- | --- |
| cauce.toml | Requested sources, names and versions |
| cauce.lock | Importing package decisions, source, exact version or commit, digest and transitive dependencies |
| .cauce/modules/ | Regenerable local index of resolved modules |
| Global cache | Source index and immutable objects by digest |
| vendor/ | Optional portable copy of pinned dependencies |

Illustrative global index. Each entry points to an object.

```text
registry/official/structured-log/2.0.0
registry/official/structured-log/2.0.3
registry/company/structured-log/2.0.3
git/<repository-id>/<commit>/<subdirectory>
objects/<digest>
```

For Git, retain the canonical URL and requested reference in the lock. A branch can advance while the declared version stays constant. Resolution identity includes source and dependency graph. Sharing identical bytes saves space across resolutions. Path and workspace dependencies use editable local trees.

Try cauce install to resolve and prepare modules, cauce update to refresh pins and cauce vendor to gather external sources. Offline mode checks vendor or cache against the lock and fails on missing content. Portable projects must include local dependencies. Avoid absolute machine paths in locks.

## User configuration

Example global configuration with an illustrative path. Use os.configDir("cauce") for configuration and os.cacheDir("cauce") for downloads.

```toml
[registries.company]
url = "https://packages.example.com"

[tools]
formatter = { package = "cauce-format", version = "1.0.0" }
```

The tools section registers user executables with independent locked graphs. Explore explicitly enabled global dependency profiles for standalone scripts. Projects resolve declared dependencies only. Require an explicit update if global registry configuration conflicts with a locked origin. Credential storage and platform configuration remain open.

## Dynamic imports

```ts
let reports = import("reports").await?;
let report = reports.build(data)?;
```

The example assumes reports exports build. A literal lets the compiler check module exports while deferring loading until the branch executes. Use the static import lock. Install dependencies before execution.

### Module selection from scripts

```ts
async fn loadReporter(compact: bool) -> Reporter ! ModuleError {
    if compact {
        return import("report-mini").await?;
    }
    return import("report-full").await?;
}
```

Both literals allow checking Reporter before execution. Only the selected alternative loads. Portable builds include both. Explore load-time interface checks for arbitrary names. Defer module union inference from variable flow.

### Loading boundaries

Resolve import() from the package containing the call. Dynamic package names must match declared and resolved direct dependencies with the same exports restrictions as static imports. Global cache entries, another member's dependencies and catalog names alone grant no access.

Installation fetches declared dependencies from Git or remote registries. At runtime report missing files with restoration instructions using cauce install. Reject arbitrary URLs in import() and avoid implicit downloads. Inline declarations for standalone scripts remain open.

## Review cases

- Install two log versions in one workspace and verify resolution from each package.
- Remove users and check that the diagnostic identifies its manifest.
- Advance the upstream release branch and check the locked commit.
- Copy the workspace with vendor to a machine without cache or network access.
- Load a plugin with an incompatible signature and check the typed error.


## Running scripts and optional builds

The primary command is `cauce app.cau`. The runtime resolves the graph, checks types and runs the script directly. Explore per-module bytecode caching keyed by content, imported interfaces, comptime inputs, configuration and compiler version. Entry scripts support .await and return under the [script rules](scripts.md).

| Proposed command | Result |
| --- | --- |
| cauce app.cau | Run the file directly |
| cauce check app.cau | Check the program without executing script instructions |
| cauce build app.cau -o app.cb | Package bytecode and modules for a compatible runtime |
| cauce app.cb | Run the package with Cauce installed |
| cauce build app.cau --compile -o app | Future option bundling a platform-specific runtime |

Multimodule .cb bundles require changes to [CAU1](../README.md). Define version compatibility, assets and native dependencies before promising portability. Preserve import, type, error and cleanup rules across execution modes.

## Native modules and C libraries

Two integration paths. Scripts import the usual package name. Authors choose how to connect it to C.

- `native fn` uses the versioned Cauce C API. Public signatures describe types, errors and resources managed by using.
- `extern fn` declares an existing library symbol using the platform C ABI. Adapter authors declare exact signatures, manage memory and translate error codes into Cauce errors.

```cau
pub enum ImageError {
    InvalidSize,
    InvalidData,
    OutOfMemory,
}

pub native fn resize(data: Bytes, width: u32, height: u32)
    -> Bytes ! ImageError;
```

Generate pixels.h and the adapter from this interface. GCC checks implementation signatures against the generated header.

```c
#include "pixels.h"

CauStatus pixels_resize(CauCall *call, CauBytesView data,
                        uint32_t width, uint32_t height) {
    if (width == 0 || height == 0) {
        return pixels_fail(call, IMAGE_ERROR_INVALID_SIZE);
    }
    return resize_image(call, data, width, height);
}
```

The package owns resize_image. The view lasts until the call ends. The adapter delivers results or errors via CauCall. Initial scope covers synchronous functions, fixed-width integers, bool, string, Bytes, typed errors and resources closed by using. Async tasks and cross-thread calls remain pending.

cauce check reads signatures without executing modules. The manager selects binaries by OS, architecture and platform ABI. For native fn the loader checks API version and interface agreement before calls. New runtimes may load older modules while supporting their API version. For extern fn the author verifies the symbol signature.

Scripts and .cb packages share a loader. The initial build proposal copies libraries beside the target artifact. Binary manifests and extern linking syntax remain open.

### Native types and the Cauce SDK

The proposed SDK entry point is `#include <cau/cau.h>`. At load time the runtime supplies a versioned function table. Authors can register functions manually or use generated adapters.

```cau
pub extern type Image {
    static native fn open(path: string) -> Image ! ImageError;
    native fn width() -> u32 ! ImageError;
    native fn close() -> void ! ResourceError;
}

pub extern struct Pixel {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

using async image = Image.open("photo.png")?;
let readWidth = image.width;
let width = readWidth()?;
```

Image is opaque. Class method rules apply. Call open without an instance. image.width retains the receiver and Image.width(image) takes it explicitly. The adapter extracts the receiver's resource.

Assignment shares closure state. Idempotent close releases resources once even when using closes them again. A stale reference or bound method calling width should receive ImageError.Closed.

With active operations, manual close returns ResourceError.Busy and leaves the resource open for retries. Closing an already closed resource succeeds. Usage checks and closure must be atomic with respect to starting new operations.

For concurrent resources, using async reserves closure at block exit, prevents new operations and waits for active ones before release. Waiting suspends the task so the thread can run other tasks. Cleanup also completes during cooperative cancellation.

Pixel exposes fields according to the platform C ABI. When binding an existing struct, check size, alignment and offsets against its C header.
