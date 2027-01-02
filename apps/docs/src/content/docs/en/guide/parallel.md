---
title: Parallel work and data ownership
description: Split a calculation into batches, understand which values cross threads and handle a worker that stops.
order: 110
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/parallel.peak
  - tests/language/parallel.test.peak
  - tests/language/task_library.test.peak
  - tests/errors/parallel.peak
  - libs/std/task/index.peak
  - libs/std/prelude/index.peak
  - crates/check/src/parallel.rs
  - crates/vm/src/parallel/launch.rs
  - crates/vm/src/parallel/runtime.rs
  - crates/vm/src/parallel/parcel.rs
---

Suppose you want to process a recording while the editor keeps responding. Reading the recording and calculating with its samples have different costs. A read spends time waiting for data. Squaring a million samples keeps a processor busy.

| Work | Choose | Why |
| --- | --- | --- |
| Two independent reads | Start both [tasks](../tasks/) before awaiting them | Each wait lets the event loop do other work |
| Calculate a score for each block of samples | `parallel async fn` | Workers can compute on different cores |
| Update the visible project state | Combine the returned scores in the caller | One place decides which changes to keep |

A parallel call returns a task immediately after dispatching its inputs. The worker has its own event loop and can call async functions. The runtime schedules ready work on a pool of threads. Ten calls make ten tasks, and several can take turns on the same thread.

## See when a list is copied

Save this example as `samples.peak` and run `peak samples.peak`. The editor receives an extra sample while a worker sorts the existing ones. Predict whether `1` will appear in the sorted output.

```peak
parallel async fn normalize(samples: readonly int[]) -> int[] ! TaskError {
  let own = samples.to_mutable();
  own.sort();
  return own;
}

let input = [8, 2, 4];
let job = normalize(input.to_readonly());
input.push(1);
let sorted = job.await!;
console.log(input.map(n => "{n}").join(","));
console.log(sorted.map(n => "{n}").join(","));
```

```text
8,2,4,1
2,4,8
```

`to_readonly()` makes a snapshot **at the call**, because two threads can never have a list that changes. Waiting later does not refresh the input. Sorting changes only the list that `to_mutable()` makes, so the result has three elements and the caller still has its original order followed by `1`.

Try removing `readonly` from the parameter. Peak reports **C345** because both threads would have a list that can change. Both copies are visible in the code, and the result needs none: the worker is over, so only the caller has it.

This distinction matters for performance. Passing an entire recording to every worker and letting each one inspect a small range can move the same data many times. Pass just the block each worker needs. Immutable data such as a record containing only text and integers can be shared internally. Code should rely on its value and immutability, since the VM may also copy small values.

## Bound the amount of work in flight

For a block with samples `3` and `4`, the sum of squares is `3 * 3 + 4 * 4 = 25`. Each block can be scored independently. Combining the three partial sums gives the same answer as processing the recording in one loop.

```peak
from "std/task" import { all_limit };

parallel async fn energy(samples: readonly int[]) -> int ! TaskError {
  let total = 0;
  for sample in samples {
    total += sample * sample;
  }
  return total;
}

let blocks: (readonly int[])[] = [[3, 4], [2, 2], [0, 1, 2]];
let values = all_limit(blocks, 2, block => energy(block)).await!;
for (index, value) in values.enumerate() {
  console.log("{index}: {value}");
}
console.log("total: {values.reduce(0, (a, b) => a + b)}");
```

```text
0: 25
1: 8
2: 5
total: 38
```

The limit of two applies to **calls in progress**. On a successful run the third block starts when a slot frees up. Results stay in input order, so line 0 always describes the first block even if another worker finishes earlier.

Three details change how you design a batch:

1. `all_limit` takes **items and an action**. If you first call `blocks.map(block => energy(block))`, the jobs are already running before a limiter can help.
2. When the action fails, the queue stops starting new items. Work already started may finish. If you need a report for every block, use `settled` on a list of tasks, keeping in mind that creating the whole list launches them all.
3. A limit below one runs like one. It does not pause the queue. Choose a block size large enough to pay for the call, data transfer and result collection. Measure against a single loop with the same input before assuming a speedup.

For a full calculation divided by numeric ranges, see [counting primes in parallel](../../examples/parallel/). A range can be described by two integers, so a worker can generate its input locally.

## What can cross a thread boundary?

Peak checks parameters and return values, including nested fields. A useful way to debug a rejected signature is to ask what the worker needs to **know** and which resources it must **open** itself.

| Diagnostic | Cause | Repair |
| --- | --- | --- |
| **C344** | A parallel function has no way to report a worker failure | Declare `! TaskError` or implement `From<TaskError>` for your error |
| **C345** | A parameter can change, such as `int[]` | Write `readonly int[]`, and call it with `to_readonly()` |
| **C345** | A value belongs to one event loop, such as a `Task`, a function, or a file reader | Pass the resolved data, an enum describing the operation, or a file path |
| **C346** | The worker uses a global `let` or a mutable global object, even through a helper | Pass an argument or use an immutable global constant |
| **C370** | A field of a `parallel struct` can change without order | Write `readonly` before its type, or use a `Mutex` or a `SharedMap`, a `SharedList` |

For example, `const samples = [3, 4];` still permits changes to the list's contents. Changing the global binding from `let` to `const` alone cannot fix **C346**. Pass the list as an argument instead. Open and close a file in the same worker if it owns the file. This keeps the lifetime of the handle on the event loop that uses it.

## Share something that changes

A `parallel struct` can be in several threads at once, and all of them see the same one. Peak checks each field: either it never changes, or it puts order in its own changes, such as an `Atomic`, a `Mutex`, a `Channel`, a `SharedMap`, a `SharedList` or another `parallel struct`.

```peak
from "std/sync" import { Atomic, SharedMap };

parallel struct Progress {
  name: string,
  blocks: Atomic<int>,
  scores: SharedMap<string, int>
}

parallel async fn score(progress: Progress, key: string, value: int) -> void ! TaskError {
  progress.scores.set(key, value * value);
  progress.blocks.add(1);
}

let progress = Progress {
  name: "recording",
  blocks: Atomic.new(0),
  scores: SharedMap.new()
};
(score(progress, "a", 3), score(progress, "b", 4)).await!;
console.log("{progress.name}: {progress.blocks.load()} blocks");
console.log(progress.scores.get("b").or_else(0));
```

```text
recording: 2 blocks
16
```

A field such as `string[]` gives **C370**. The check protects the memory and not the logic: `blocks.store(blocks.load() + 1)` can lose a change of another thread, while `blocks.add(1)` cannot.

## Call functions of another thread

Some things belong to one thread: an open file, a database, a normal list. A `Bridge` lets the other threads use them without moving them. The function stays in the thread that exposes it, and the others send their arguments and wait for the result.

```peak
from "std/sync" import { Bridge };

record Scores {
  add: readonly fn(string, int) -> Task<int>,
  names: readonly fn() -> AsyncGenerator<string>
}

async gen fn all_names(names: string[]) yield string {
  yield* names;
}

parallel async fn play(scores: Scores, name: string) -> void ! TaskError {
  for points in 1..=3 {
    scores.add(name, points).await;
  }
}

let (total, names): (int, string[]) = (0, []);
{
  using bridge = Bridge.new();
  let scores = Scores {
    add: bridge.expose(async (name: string, points: int) => {
      total += points;
      names.push(name);
      total
    }),
    names: bridge.stream(() => all_names(names))
  };
  (play(scores, "Ana"), play(scores, "Luis")).await!;
}
console.log(total, names.length);
```

```text
12 6
```

- **What goes in and out** never changes, or puts order in its own changes, such as an `Atomic`. A `User` that can change gives **C340**: send `user.to_readonly()`.
- **An error** of the function goes to who calls. If the function itself breaks, its own thread stops.
- **After closing**, the calls that started get their answer. A `parallel` that calls later stops, and who awaits it gets a `TaskError`.
- **`limit: 1`** runs one call at a time. Without it, another call can run while one waits in an `.await`.
- **`stream`** gives a generator. It waits for a slow reader, and closes when the reader leaves its `for`.

## Tell every thread

A message of a `Channel` goes to only one receiver. A message of a `Topic` goes to everyone who is subscribed.

```peak
from "std/sync" import { Channel, Topic };

parallel async fn listen(chat: Topic<string>, ready: Channel<bool>, name: string) -> string ! TaskError {
  using messages = chat.subscribe();
  ready.send(true).await!;
  let text = name;
  for message.await in messages {
    text += " " + message;
  }
  text
}

let chat = Topic<string>.new();
let ready: Channel<bool> = Channel.new(2);
let (ana, luis) = (listen(chat, ready, "Ana:"), listen(chat, ready, "Luis:"));
for _ in 0..2 {
  const _ = ready.receive().await;
}
chat.send("hello").await!;
chat.send("bye").await!;
chat.close();
console.log(ana.await!);
console.log(luis.await!);
```

```text
Ana: hello bye
Luis: hello bye
```

- **Only from now on.** A message goes to who is already subscribed, so this program waits for both before sending.
- **A slow subscriber** makes `send` wait, so nobody loses messages. With `subscribe(keep: 10, drop_old: true)` it only keeps the last ones, and `missed()` says how many went away.
- **Closing the topic** ends each `for` after the messages that are left. Closing a subscription leaves the topic.
- **The messages** never change, and a subscription belongs to the thread that made it.

## Inspect a failure before unwrapping

Even a function with a single arithmetic operation needs an error type. Here one computation divides by zero. The other can still return its value.

```peak
parallel async fn ratio(sum: int, count: int) -> int ! TaskError {
  return sum / count;
}

let missing = ratio(1, 0);
let other = ratio(18, 3);
console.log(missing.await.is_err());
console.log(other.await!);
```

```text
true
6
```

The worker reports a stop as `TaskError.Stopped(message)`. The message includes the location of the failure. Writing `missing.await!` would stop the caller before it could print the second answer. Inspect the result when you need other jobs to remain useful.

For a domain error such as an empty block, include a variant carrying `TaskError` and implement `From<TaskError>`. That lets callers distinguish invalid data from a worker failure or cancellation.

A parallel worker can receive a cancellation request even inside a loop with no `.await`. The runtime checks the loop and can run cleanup for `using` resources. Wait for `job.cancel().await` before reusing those resources. A completed job keeps its original result. Cancelling unfinished work cannot undo a file write that already reached the operating system.
