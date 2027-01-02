# Peak

A typed scripting language: a compiler to bytecode and a virtual machine, in Rust. Files are `.peak`.

## What is true

**The code and the tests are the truth. A text is not.** Peak is not in your training data, and it looks like
TypeScript, Rust and Swift without being any of them. Before you write Peak or say how it works:

- Look for a real use in `tests/language`, `examples` or `libs/std`.
- Not sure? Write a small program in `.tmp/` and run it: `./build/peak .tmp/try.peak`.
- `docs/backlog.md` has only ideas. Nothing in it exists.

| To know | Look at |
| --- | --- |
| Syntax and behavior | `tests/language/*.test.peak`, `examples` |
| What does not compile, and its error | `tests/errors` |
| The standard library | `libs/std/<name>`, from its `index.peak` |
| The official modules over it | `libs/peak/<name>`, from its `index.peak` |
| Commands | `./build/peak help [topic]` |

## Where things are

`crates/syntax` (lexer, parser, modules) → `check` (types) → `ir` → `codegen` → `bytecode` → `vm`. `host`, `net`,
`http` and `sys` talk to the system. `cli` has the commands, `runner` is the start of what `peak build`
makes, and `lsp` is for the editor. Each crate starts with a `//!` that says what it does.

## Check a change

```sh
make          # Builds build/peak.
make test     # Everything. Run it before you say that something is done.
```

While you work, run only one part: `make lint`, `make unit`, `make errors`, `make check`,
`./build/peak test tests/language/<name>.test.peak` or `sh tests/run.sh`.

- `make errors UPDATE=--update` writes the new messages in `tests/errors`. Review the diff.
- New syntax also needs `editors/tree-sitter-peak/grammar.js`, then `tree-sitter generate` there.
- Use `make` to replace `build/peak`, and not `cp`: an editor can have it open.
- The build works offline. A new dependency needs `cargo fetch`, and a good reason.

## Rules

- **Tests before texts.** New behavior has a test in `tests/language`, or a case in `tests/errors` if it is an
  error. To show how something is used, write a program in `examples` with its output in `tests/examples`.
  Do not write a `.md` for it.
- **Comments say why, never what.** Do not describe behavior that the code or a test already shows: it gets old
  and then it lies. Delete a false comment when you see one. The `/** */` of `libs/std` stay, because the
  editor shows them: keep them short and true.
- Everything in the repository is in simple English. Two spaces of indentation.
- Rust: no `unwrap`, `expect`, `panic!`, `todo!` or `unreachable!` outside tests, and `unsafe` only in
  `crates/sys`. Return an error for an impossible case, and do not hide it with a default value.
- Functions of 80 lines at most. Prefer several small files.
- The bytes of a file or of the network are not trusted: use `get` and checked arithmetic.
- An error keeps its code when its message changes. An error that is only a consequence of another one is not
  shown.
- Follow what TypeScript, Rust or Go already do before you invent a name or a format.
- A new feature of the language is designed with the owner first, with examples.

## Git

- One branch for each block of work, created from `origin/qa`.
- Each block goes to `qa` with a pull request on GitHub. Do not merge it with git, and nothing goes straight to
  `main`. The owner decides when a pull request is merged, and when `qa` goes to `main`.
- Never push without being asked.
- Work that is decided is an issue on GitHub, and `docs/backlog.md` has the ideas that are not. A pull request
  says `Closes #N` for each issue that it finishes: a workflow closes them when it enters `qa`.
