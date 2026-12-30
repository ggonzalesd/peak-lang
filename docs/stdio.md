# Cauce input and output

Open proposal. Short scripts should be easy to write and programs feeding other processes should control their exact output.

## Alternatives

| Interface | Example | Tradeoff |
| --- | --- | --- |
| Global functions | `print(value);` | Short, but consumes global names and leaves the destination implicit. |
| Streams only | `stdout.write_line(text)?;` | Explicit formatting and error handling even for debugging. |
| Console and streams | `console.log(value)?;` or `stdout.write_line(text)?;` | Choose between inspecting values and writing exact data. |

The preferred option is the third. Import both modules explicitly.

## std/console

```ts
from "std/console" import { console };

let user = json { "name": "Ana", "active": true };
console.log("User", user)?;
console.error("Missing avatar")?;
```

log writes to stdout and error to stderr. Both separate values with a space and end the line. Strings appear without quotes. Structures use human-readable formatting that may change between releases. Both return `void ! IoError`. The compiler requires error handling. Use `console.log(value)?;` to propagate, `console.log(value)!;` to panic on failure or catch to recover.

## std/io

```ts
from "std/io" import { stdin, stdout, stderr };
from "std/json" import { parse, encode };

let count = 0;
for await? line in stdin.lines() {
    let value = parse(line)?;
    stdout.write_line(encode(value)?)?;
    count += 1;
}
stdout.flush()?;
stderr.write_line("Processed {count} records")?;
```

The filter takes one JSON document per line. Earlier lines may already have been written when a line fails. Send the summary to stderr so another process can read stdout as JSON. An empty line counts as input and causes a parse error here.

| Operation | Proposed contract |
| --- | --- |
| `async read_line() -> Option<string> ! IoError` | Read UTF-8 and strip a trailing LF or CRLF. Some("") means an empty line and None means EOF. |
| `async gen lines() -> string ! IoError` | Repeat read_line until None, including a final unterminated line. |
| `write(text: string) -> void ! IoError` | Write UTF-8 without separators. |
| `write_line(text: string) -> void ! IoError` | Append LF. |
| `flush() -> void ! IoError` | Send buffered data to the destination. |
| `isTerminal() -> bool` | Detect redirection before prompting. |

Console and explicit writers share destination buffers to preserve order. Synchronous writes may block other tasks when consumers are slow. Async bulk output and binary I/O remain open.

## Interaction

```ts
from "std/io" import { stdin, stderr };

if stdin.isTerminal() && stderr.isTerminal() {
    stderr.write("Name: ")?;
    stderr.flush()?;
}

if let Some(name) = stdin.read_line().await? {
    stderr.write_line("Hello, {name}")?;
}
```

A future `console.prompt("Name: ").await?` could combine writing, flushing and reading while preserving Option<string> and I/O errors. Decide how redirected input works first.
