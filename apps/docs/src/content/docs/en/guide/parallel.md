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
from "std/console" import { console };

parallel async fn normalize(samples: int[]) -> int[] ! TaskError {
  let own = samples;
  own.sort();
  return own;
}

let input = [8, 2, 4];
let job = normalize(input);
input.push(1);
let sorted = job.await!;
console.log(input.map(n => "{n}").join(","))!;
console.log(sorted.map(n => "{n}").join(","))!;
```

```text
8,2,4,1
2,4,8
```

The worker receives a snapshot **at the call**. Waiting later does not refresh the input. Sorting changes only the worker's list, so the result has three elements and the caller still has its original order followed by `1`.

Try replacing `own.sort();` with `samples.sort();`. Peak reports **C347** because a change to the parameter would disappear from the caller's point of view. The local binding `let own = samples;` makes the intention explicit. It names the worker's copy. The call already isolated the list.

This distinction matters for performance. Passing an entire recording to every worker and letting each one inspect a small range can move the same data many times. Pass just the block each worker needs. Immutable data such as a record containing only text and integers can be shared internally. Code should rely on its value and immutability, since the VM may also copy small values.

## Bound the amount of work in flight

For a block with samples `3` and `4`, the sum of squares is `3 * 3 + 4 * 4 = 25`. Each block can be scored independently. Combining the three partial sums gives the same answer as processing the recording in one loop.

```peak
from "std/console" import { console };
from "std/task" import { all_limit };

parallel async fn energy(samples: int[]) -> int ! TaskError {
  let total = 0;
  for sample in samples {
    total += sample * sample;
  }
  return total;
}

let blocks = [[3, 4], [2, 2], [0, 1, 2]];
let values = all_limit(blocks, 2, block => energy(block)).await!;
for (index, value) in values.enumerate() {
  console.log("{index}: {value}")!;
}
console.log("total: {values.reduce(0, (a, b) => a + b)}")!;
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
| **C345** | A value belongs to one event loop, such as a `Task`, a function, or a file reader | Pass the resolved data, an enum describing the operation, or a file path |
| **C346** | The worker uses a global `let` or a mutable global object, even through a helper | Pass an argument or use an immutable global constant |
| **C347** | A method or assignment changes the worker's copy through a parameter | Bind the local copy explicitly and return the new value |

For example, `const samples = [3, 4];` still permits changes to the list's contents. Changing the global binding from `let` to `const` alone cannot fix **C346**. Pass the list as an argument instead. Open and close a file in the same worker if it owns the file. This keeps the lifetime of the handle on the event loop that uses it.

## Inspect a failure before unwrapping

Even a function with a single arithmetic operation needs an error type. Here one computation divides by zero. The other can still return its value.

```peak
from "std/console" import { console };

parallel async fn ratio(sum: int, count: int) -> int ! TaskError {
  return sum / count;
}

let missing = ratio(1, 0);
let other = ratio(18, 3);
console.log(missing.await.is_err())!;
console.log(other.await!)!;
```

```text
true
6
```

The worker reports a stop as `TaskError.Stopped(message)`. The message includes the location of the failure. Writing `missing.await!` would stop the caller before it could print the second answer. Inspect the result when you need other jobs to remain useful.

For a domain error such as an empty block, include a variant carrying `TaskError` and implement `From<TaskError>`. That lets callers distinguish invalid data from a worker failure or cancellation.

A parallel worker can receive a cancellation request even inside a loop with no `.await`. The runtime checks the loop and can run cleanup for `using` resources. Wait for `job.cancel().await` before reusing those resources. A completed job keeps its original result. Cancelling unfinished work cannot undo a file write that already reached the operating system.
