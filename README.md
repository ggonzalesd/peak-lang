<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/svg/logo-dark.svg">
    <img src="design/svg/logo.svg" alt="Peak" height="140">
  </picture>

  <p><strong>A small typed scripting language, with errors you can see and tasks that run in parallel.</strong></p>

  <p>
    <a href="#a-quick-look">A quick look</a> ·
    <a href="#get-started">Get started</a> ·
    <a href="#examples">Examples</a> ·
    <a href="#editors">Editors</a>
  </p>
  <img src="design/onsen.webp" alt="A capybara with glasses and an orange on its head writes code on a laptop in a hot spring, next to three others with a towel, a rubber duck and two small oranges" width="840">
</div>

```rust
struct User { name: string, age: int }

let users = [User { name: "Ana", age: 31 }, User { name: "Leo", age: 12 }];

for user in users.filter((user) => user.age >= 18) {
  console.log("Hello, {user.name}!");
}
```

> [!NOTE]
> Peak is young and still changes. It is not ready for production.

- **Typed, without the noise.** Types are inferred inside functions and checked before the program runs.
- **Errors are values.** `int ! ParseError` says what can fail. `?` passes the error on and `catch` handles it.
- **Async and parallel.** An event loop in each thread, and `parallel async fn` to use more cores.
- **Ready to work.** Files, JSON, HTTP, channels, tests, a formatter and a language server.

## A quick look

### Errors and patterns

```rust
enum PayError {
  Missing(int),
  Invalid
}

fn pay(balance: int, price: int) -> int ! PayError {
  if price <= 0 {
    fail PayError.Invalid;
  }
  if price > balance {
    fail PayError.Missing(price - balance);
  }
  return balance - price;
}

let message = match pay(10, 25) {
  .Ok(left) => "You have {left} left",
  .Err(.Missing(amount)) => "You need {amount} more",
  .Err(.Invalid) => "That is not a price"
};
console.log(message);
```

### Tasks in several cores

```rust
from "std/task" import { all };

parallel async fn sum(from_number: int, to_number: int) -> int ! TaskError {
  let total = 0;
  for n in from_number..to_number {
    total += n;
  }
  return total;
}

let parts = all([sum(0, 500_000), sum(500_000, 1_000_000)]).await!;
console.log(parts.reduce(0, (total, part) => total + part));
```

### An HTTP server

```rust
from "std/data" import { Decode, Encode };
from "std/http" import { http, HttpError, Request, Response };
from "std/json" import { Json };
from "std/net" import { TcpListener };

@derive(Decode, Encode)
struct Note { text: string }

async fn handle(request: Request) -> Response ! HttpError {
  return match (request.method, request.path) {
    ("GET", "/") => Response.html("<h1>Hello</h1>"),
    ("POST", "/notes") => {
      let note = Json.decode<Note>(request.text().await?)?;
      Response.json(note, status: 201)
    },
    _ => Response.text("Not found", status: 404)
  };
}

using listener = TcpListener.bind("127.0.0.1", 8080).await!;
http.serve(listener, handle).await!;
```

### Tests

```rust
fn double(n: int) -> int {
  return n * 2;
}

describe "double" {
  test "multiplies by two" {
    assert(double(21) == 42);
  }
}
```

## Get started

You need [Rust](https://rustup.rs), Make and a POSIX shell.

```sh
git clone https://github.com/ggonzalesd/peak-lang.git
cd peak-lang
cargo fetch    # Only the first time: the build works offline.
make
./build/peak examples/basics/hello.peak
```

The program is `build/peak`. Put it in your `PATH` to use it as `peak`.

| Command | What it does |
| --- | --- |
| `peak app.peak` | Run a program |
| `peak check` | Look for errors in a folder or a file, without running it |
| `peak test` | Run the tests |
| `peak fmt app.peak` | Print the formatted source |
| `peak init` | Create a package |
| `peak add github:owner/name` | Add a dependency |
| `peak help` | Show everything else |

## Examples

Every example runs as part of the tests of the project.

| Folder | Contents |
| --- | --- |
| [basics](examples/basics) | Variables, loops, text, tasks and parallel tasks |
| [types](examples/types) | Structs, enums, generics, interfaces and errors |
| [modules](examples/modules) | The standard library: files, JSON, network, HTTP and more |
| [projects](examples/projects) | Small programs with several files and their own tests |

The [tests of the language](tests/language) show the details of each feature, and the
[standard library](libs/std) is written in Peak.

## Editors

`peak lsp` gives errors, completion, documentation, rename and format. Build the grammar and the
extensions with `make editors`, which needs `tree-sitter` and the Rust target `wasm32-wasip2`.

<details>
<summary><strong>Neovim 0.11 or later</strong></summary>

With `peak` in the `PATH`, add this to `init.lua`:

```lua
vim.opt.runtimepath:append("/path/to/peak-lang/editors/neovim")
vim.lsp.enable("peak")
```

</details>

<details>
<summary><strong>Zed</strong></summary>

Run `make editors INSTALL=--install`. If `peak` is not in the `PATH`, add this to the settings:

```json
"lsp": {
  "peak": { "binary": { "path": "/path/to/peak-lang/build/peak", "arguments": ["lsp"] } }
}
```

</details>

## Develop

`make test` runs every check of the project. What comes next is in the
[issues](https://github.com/ggonzalesd/peak-lang/issues), and the ideas that nobody decided yet in the
[backlog](docs/backlog.md).

## Contributing

Peak does not take contributions for now. Pull requests from other people are closed without a review.
