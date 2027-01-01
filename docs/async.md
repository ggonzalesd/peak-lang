# Async

The design of tasks, agreed on 31-12-2026. Each part says its step; what is ready is in the
[README](../README.md).

1. `async`, `.await`, `sleep`, `detach`, waiting for several tasks, and tests with a false clock.
2. `cancel`, `using`, `Promise` and `std/task`.
3. `fs`, `process`, `time`, `net` and `http`.
4. `record` and `readonly` lists, then `parallel async`, and then `std/sync`.

The first two steps are ready.

## One thread

All the `async` functions of a program run in one thread, with an event loop. A task only
stops at `.await`, so nothing changes between two of them, and there is no need of a mutex.
After `.await`, read again what others could change. A long calculation without `.await`
stops the other tasks: that is for `parallel`.

```peak
async fn download(name: string, ms: int) -> string {
  sleep(ms).await;
  return "{name} ready";
}

let a = download("a", 1000);
let b = download("b", 1000);
console.log(a.await)!;
console.log(b.await)!;   // One second in total.
```

- A call starts the task, which runs until its first `.await`, as in JavaScript. The call
  gives a `Task<T>`, or a `Task<T ! E>` if it can fail.
- `.await` is valid in an `async` function and in the main code. It always lets the other
  tasks run, even if the task has already ended.
- Awaiting a task twice gives the same result.
- `(a, b).await` waits for tasks of different types. If some can fail, `?` gives the first
  error in the order of the tuple.
- If no task can go on, the program stops and says where the main code waits.

## Tasks that nobody awaits

- `save(user);` does not compile: nobody has the task. `save(user).detach();` says that it is
  on purpose, and only compiles if the task has no error of its own.
- Keeping it in a variable, a list or a map is valid. It goes on after its block ends.
- The program waits for every task before it ends, as Node. Ctrl+C stops them.
- If a task fails and nobody awaits it, the error goes to stderr and the exit code is 1.
- A stop inside a task, such as a division by zero, stops the whole program. The tasks share
  their memory, which could be half changed.

## Cancel

A task can be cancelled if its error can be `TaskCancelled`: it is that type, or it has
`From<TaskCancelled>`. The signature says it, so whoever awaits knows.

```peak
enum LoadError {
  Db(DbError),
  Cancelled
}

impl From<TaskCancelled> for LoadError {
  static fn from(reason: TaskCancelled) -> Self { return Self.Cancelled; }
}

async fn load(id: int) -> User ! LoadError { ... }

load(1).cancel().await;
```

- Cancelling asks the task to leave. It leaves at its `.await`, closes each `using`, and
  whoever awaits it gets the error. `catch` inside the task does not see it. If it ends before
  another `.await`, it keeps its result.
- What it awaits in that same line is cancelled too, because nobody else has it: it has to be a call
  to an `async fn`, alone or in a tuple. Tasks in a
  `let` go on, and those in a `using` are cancelled.
- `cancel().await` gives an Option: `None` if it was cancelled, or the result if the task had
  ended. A second `cancel` does nothing.
- To cancel a function of a library, write one around it whose error has `TaskCancelled`.
- A task in a variable is how to protect something: `let charging = charge(order);`.
- Ctrl+C cancels the main code. A second one ends the program at once.

A write to a file that has started cannot be cut, so it ends first.

## using

```peak
enum Exit { Done, Failed, Cancelled }

interface Close {
  fn close(this, exit: Exit) -> void;
}

interface AsyncClose<E> {
  async fn close(this, exit: Exit) -> void ! E;
}
```

`close` runs when the block ends, in reverse order. It knows how the block ended, so a
transaction makes the commit or the rollback. The end of the block, `return`, `break` and
`continue` are `Done`; `?` and `fail` are `Failed`. There is no `open`: the expression on the
right already opens.

```peak
using permit = slots.acquire().await;   // Close: it cannot fail or wait.

let data: Data = using tx = db.begin().await? {
  tx.insert(order).await?;
  tx.load(order.id).await?
}.await?;                               // AsyncClose: the commit is here.
```

- With `AsyncClose` the block needs its braces, and the `.await?` after it shows that closing
  waits and can fail. The value arrives only if closing went well. So `return`, `break` and
  `continue` cannot leave that block.
- If the block and `close` fail, the error is the one of the block. The other goes to stderr.
- A `let` with a value that has `close` has no warning yet: it would be false in a function that
  opens something and returns it.
- The `close` of a task and of a `TaskGroup` cancels them.

## std/task

| Function | Result |
| --- | --- |
| `all(tasks)` | All the values, or the first error |
| `settled(tasks)` | All the results, with their errors |
| `race(tasks)` | The first one that ends |
| `any(tasks)` | The first one that ends well |
| `timeout(task, ms)` | An error if it takes too long |
| `all_limit(items, 10, action)` | As `all`, with ten at a time |

None of them cancels the others: `using` or `cancel()` does it. `race([])` never ends, so the
program stops if nothing else runs.

`Promise<T, E>` is for a result that comes from somewhere else, such as an event.
`promise.resolve(value)` and `promise.reject(error)` end `promise.task`. Only the first one
counts, and the others give `false`.

## parallel

`parallel async fn` runs in other cores. Each of its tasks has its own memory and event loop,
so the runtime can move it between threads, as Tokio does, and pause a long calculation.

- Its error must accept `TaskError`, which is `Stopped(string)` or `Cancelled`. A bug inside
  does not stop the others, because its memory is dropped.
- What crosses follows one rule, for arguments, results and channels:

  | Value | When it crosses |
  | --- | --- |
  | Basic values | Copied |
  | Texts and `record` | Shared, because nobody can change them |
  | `Channel`, `Atomic`, `Mutex`, `SharedMap` | Shared, because they protect themselves |
  | `struct`, lists, `Map` | Copied |
  | `Task`, generators, open files | Do not compile: they belong to their event loop |

- Changing a copied parameter does not compile. A global `let` cannot be used, and a global
  `const` only if it is a basic value, a text, a `record` or a shared object.
- It can be cancelled without an `.await`: it leaves in the next turn of a loop, but never
  while it holds a lock.
- A generator does not cross, but its values do: its owner sends them through a `Channel`.

### std/sync

- `Channel.new(100)`: the limit is mandatory. `send(value).await?` waits if it is full and
  fails if it is closed. `for value.await in channel` ends when it is closed and empty. Each
  value goes to one receiver.
- `Atomic.new(0)`: `add`, `load`.
- `using state = bank.lock().await;` gives `state.value`. Without `using` it does not compile,
  and there is no `.await` while it is held. Closing always keeps what `state.value` has, also
  after an error: the language does not undo anything.
- `SharedMap<K, V>` copies only the entry that is used. `update(key, action)` reads and writes
  without letting anybody in.
- If nobody can go on, the program stops and says where each one waits.

`RwLock`, `move` and `parallel async gen fn` are for later: see the [backlog](backlog.md).

## record

```peak
record User { id: int, name: string, tags: readonly string[] }

let other = User { ...user, name: "Ana" };
```

- It never changes, at any depth. It only accepts what is proved not to change: basic values,
  texts, other records, enums and tuples of those, and `readonly` lists of those. A `struct`, a
  `Map`, a list `T[]`, a function or an `Atomic` does not compile.
- Two records with the same data are equal with `==`, and are keys of `Map` without more code.

## Inside

- A program without tasks must not become slower.
- The loop is a queue and a list of timers, without Tokio. Decide between Tokio and `mio` when
  `std/net` needs it, after measuring both.
- Files use a few threads that programs do not see. The network waits for the system.
