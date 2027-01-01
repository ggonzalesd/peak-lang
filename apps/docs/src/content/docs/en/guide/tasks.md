---
title: Tasks, waiting and cancellation
description: Start independent work together, collect partial results and decide who cancels a task.
order: 100
reviewedAt: '733a58e1086f4d1465ec4844dfe57a0ca8bd32a881f652bed0f70a7182cadd2b'
sources:
  - examples/basics/tasks.peak
  - tests/language/tasks.test.peak
  - tests/language/task_library.test.peak
  - tests/language/task_methods.test.peak
  - tests/language/cancel.test.peak
  - tests/errors/tasks.peak
  - libs/std/task/index.peak
  - libs/std/prelude/index.peak
  - crates/check/src/tasks.rs
  - crates/vm/src/exec/tasks.rs
  - crates/vm/src/exec/cancel.rs
---

A release tool needs to stamp two builds with the same version. The version arrives later. Should the second build wait for the first to finish? Only if it needs the first build's output. In Peak you choose when to **start** a task by calling a function and when to **use its result** with `.await`.

## Start first, wait later

Save this program as `release.peak` and run `peak release.peak`. The promise stands in for a release event. It lets you see the order of operations without guessing how long a timer takes.

```peak
from "std/console" import { console };
from "std/task" import { Promise };

let gate: Promise<int, string> = Promise.forever();
let label = async (name: string) => {
  console.log("start {name}")!;
  let version = gate.task.await!;
  "{name}-{version}"
};

let a = label("api");
let b = label("web");
console.log("publish")!;
gate.resolve(7);
let (first, second) = (a, b).await;
console.log("{first}, {second}")!;
console.log(a.await)!;
```

```text
start api
start web
publish
api-7, web-7
api-7
```

1. Calling `label("api")` runs the body up to `gate.task.await!`. The promise has no result yet, so control returns to the caller. The same happens with `web`.
2. `gate.resolve(7)` supplies the value to both waiters. Only the first resolution or rejection counts. A later attempt returns `false`.
3. The tuple collects the two strings in argument order. The last line reads the saved result of `a`. There is only one `start api` because awaiting a task twice does not repeat its work.

Try replacing `let a = label("api");` with `let a = label("api").await;`. The caller now waits before reaching `gate.resolve(7)` and cannot publish the version. Use `Promise.forever()` only when you can identify who will settle it. For an external event with a deadline, use `Promise<int, string>.new(timeout: 5000, late: "missing version")`.

An ordinary `async` call runs work on the caller's event loop. A long calculation before the first wait delays the caller and other tasks on that loop. Use [parallel workers](../parallel/) for independent CPU work.

## Read the return type in two steps

| Declaration | At the call | After `.await` |
| --- | --- | --- |
| `async fn size() -> int` | `Task<int>` | `int` |
| `async fn size() -> int ! string` | `Task<int ! string>` | `Result<int, string>` |

The body returns an integer or uses `fail` to report its error. The caller gets the task. In `gate.task.await!`, the final `!` unwraps the result and stops on error. Use `.await catch 0` if zero is an acceptable fallback, or `.await?` to pass an error up from a compatible function.

You can wait at the top level or inside an async function. If a regular `fn` needs the value, make it async or pass it the resolved value. Appending `.await` to an integer or using it in a synchronous function gives **C337**.

## Keep the successful rows

A stock report should show which items are missing while still displaying valid totals. Here each item is worth four credits. The outer `.map` creates one task per code. Inside, `.map_ok` calculates a price only when the lookup succeeds and `.map_err` adds the code to a failure.

```peak
from "std/console" import { console };
from "std/task" import { settled };

async fn stock(code: int) -> int ! string {
  if code == 0 {
    fail "unknown item";
  }
  return code * 5;
}

let prices = [2, 0, 3].map(code => stock(code)
  .map_ok(units => units * 4)
  .map_err(reason => "{code}: {reason}"));
for result in settled(prices).await {
  match result {
    .Ok(total) => console.log("total {total}")!,
    .Err(message) => console.log(message)!
  }
}
```

```text
total 40
0: unknown item
total 60
```

`settled(prices).await` gives a list of individual results. That is why item 3 still has a line after item 0 fails. Choose the task method according to what the callback needs:

- **`map`** receives everything that `.await` would give, including the whole `Result` on a fallible task. For example, `stock(0).map(result => result.is_ok()).await` gives `false`.
- **`map_ok`** and **`map_err`** change one side and pass the other through unchanged.
- **`and_then`** starts a second fallible task only on success. Its error type must match. Use `map_err` to align different errors first.

Each method returns a new task. The callback runs at most once even if several callers await the derived task. Cancelling a derived task leaves the original task available to other callers.

## Choose how to collect results

For a fixed number of tasks with different value types, use a tuple. For a variable number of tasks of the same type, import a function from `std/task`.

| Expression | When it finishes | If a task fails |
| --- | --- | --- |
| `(a, b).await` | After both finish | First error from left to right |
| `all(tasks).await` | After all succeed or an error arrives | First observed error |
| `settled(tasks).await` | After every task finishes | Each failure keeps its place |
| `race(tasks).await` | First completion | The winner can be an error |
| `any(tasks).await` | First success or last failure | If all fail, errors follow input order |

A tuple and `all` both preserve the order of successful values. If the second task fails first and the first task fails later, a tuple reports the first **position**, while `all` can report the second. A tuple requires the same error type across fallible tasks. It can group all `void` tasks, but cannot mix them with tasks that produce values.

For an empty list, `all` succeeds with an empty list, `any` fails with an empty list, and `race` has no winner. Guard the empty case before racing. None of these helpers cancels the remaining work automatically.

## A deadline and a cancellation answer different questions

`timeout(task, ms).await` tells you whether a result arrived in time. The source task can keep running and still write to a file. If the task has type `Task<int ! string>`, the outer result holds a `TimeoutError` on expiry and the inner result holds the integer or the operation's own error. Handle the two separately when deciding whether a retry is safe.

If you own the work and want it to stop, request cancellation and wait for the acknowledgement:

```peak
from "std/console" import { console };
from "std/time" import { sleep };

async fn refresh() -> int ! TaskCancelled {
  sleep(60_000).await;
  return 42;
}

let pending = refresh();
console.log(pending.cancel().await.is_none())!;
console.log(pending.await.is_err())!;
```

```text
true
true
```

- `pending.cancel().await` gives `None` when cancellation wins. If the operation had already finished, it would give `Some` with its original result, even an error.
- `pending.await` observes the task itself. It receives the cancellation error, as do other waiters on the same task.

Cancellation needs a compatible error type such as `TaskCancelled` (**C339**). A task awaited directly as `child().await` can be cancelled with its parent. A task stored in a variable before the wait may have other users, so cancelling the waiter leaves that task alone.

Use `using group = TaskGroup.new();` from `std/task` and `group.add(task);` to cancel unfinished tasks when a block closes. The error type must accept `TaskCancelled`. For work whose result you do not need, `.detach()` is allowed only on a task that cannot fail (**C338**). The program still waits for it at exit. An unobserved failure can surface at the end of the program.
