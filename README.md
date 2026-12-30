# Cauce

Cauce compiles scripts to CAU1 bytecode and runs them on a virtual machine.
Build the prototype with GCC (C11), Make and a POSIX shell.

| Command | Action |
| --- | --- |
| `make` | Build the CLI at `build/cauce`. |
| `make check` | Verify both examples without running them. |
| `make test` | Check the examples and run the suite in `tests/`. |
| `./build/cauce check file.cau` | Compile in memory and verify the bytecode without running the script. |
| `./build/cauce check file.cb` | Load and verify a CAU1 file. |

Diagnostics go to stderr. Exit codes are 0 for success, 1 for program or
I/O errors and 2 for invalid arguments. See [architecture](docs/architecture.md).

## Run a script

Run `./build/cauce examples/greeting.cau` and enter a name. Files starting
with `from` or `let` use the experimental script compiler. It supports
read-only bindings, inferred signed 32-bit integers and strings without
escapes, parentheses, addition, subtraction and multiplication.

The compiler recognizes the example's library calls directly. In
`stdin.readLine().await!!`, the first ! requires success and the second
requires a line. An empty line is valid. End of input raises an error.
Reading blocks the thread. The input buffer holds 4096 bytes across all
reads including internal terminators. Tasks, general Option values and
recoverable errors are pending. console.log accepts one value.

## Compile and run bytecode

```sh
./build/cauce examples/example.cau
./build/cauce examples/example.cau -o build/example.cb
./build/cauce build/example.cb
```

Both runs print 42. To run a .cb file on another machine, build the
Cauce VM for that machine.

## Original stack syntax

The first prototype computes `7 2 * 3 * !`. Each integer goes on the stack.
The operators +, - and * replace the top two values with the result.
For example, `9 4 - !` prints 5 and pops it. Whitespace separates words.

The second iteration added named operations. The file
[examples/lib/numbers.cau](examples/lib/numbers.cau) defines
`:double 2 * ;` and `:sextuple double 3 * ;`. The example calls both in one step.

```
@lib/numbers.cau
7 sextuple !
```

@ includes a file relative to the importing file. Names are global and unique
and allow lowercase ASCII letters and underscores. The compiler copies the
instructions of each word at the call site. Bytecode runs independently of
source modules. Calls require a previous definition, which rules out recursion.

The prototype accepts trusted text files and supports 4096 bytes of code,
256 words and 16 levels of includes. The VM checks stack bounds at runtime.

## Language design

The [language proposal](docs/language.md) and [I/O design](docs/stdio.md)
describe features beyond the current prototype.

## Compiler diagnostics

Run `./build/cauce check file.cau` to locate the first compile error.
For example, an undeclared variable produces this diagnostic on stderr.

```text
file.cau:2:13: error[C001]: Unknown variable 'price'
2 | let total = price * 3;
  |             ^~~~~
```

The CLI highlights the source line on compatible terminals. Set
`NO_COLOR=1` for plain text or `CLICOLOR_FORCE=1` to force ANSI color
when redirecting stderr. NO_COLOR takes precedence.

## Formatting scripts

```sh
./build/cauce fmt examples/greeting.cau
./build/cauce fmt --check examples/greeting.cau
```

The first command writes formatted source to stdout. The second exits with
status 1 when formatting would change the file and 0 when it already matches.
Both commands leave the input file untouched. Redirect output to a different
file to save the result.

The formatter currently requires a script that passes compilation. It keeps
literal spelling, normalizes spaces around operators and inside imports,
puts each statement on its own line, preserves one blank line between groups
and ends the file with LF. Stack programs and compiled .cb files are excluded.
