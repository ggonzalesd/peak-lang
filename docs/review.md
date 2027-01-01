# Peak consistency review

Discussion points drawn from the [draft](language.md), [I/O](stdio.md) and examples [lib](demo/lib.peak) and [main](demo/main.peak). These recommendations await approval.

## 1. One representation per result

The draft defines T ! E as shorthand for Result<T, E>. Should the long spelling affect function bodies? Allow either spelling everywhere. Use T ! E in typical public signatures and Result<T, E> in generic code and variant discussions.

```ts
fn validate(n: int) -> int ! InputError {
    if n < 0 {
        fail InputError.Negative;
    }
    return n;
}

fn checked(n: int) -> int ! InputError {
    return validate(n);
}
```

Allow return to forward a complete result matching the signature. Wrap a success value once at the outer Result layer. Require explicit Ok or Err when ambiguous. Direct delegation preserves the diagnostic and adds the propagation site. Use ? before transforming a success.

```ts
let result = validate(n);
let value = result catch 0;
```

Storing a result retains the failure until handled. Consider reporting unused local results even after assignment.

## 2. Absence, failure and end of iteration

After .await, stdin.read_line produces Option<string> ! IoError. The first ? handles the outer layer. An empty line yields Some(""), EOF yields None and a read failure yields Err.

```ts
let line = stdin.read_line().await?;
if let Some(text) = line {
    console.log(text)?;
}
```

A second ? is ambiguous inside a function returning Option<string> ! IoError. Allow None to exit as Ok(None) only for an Option success type. Otherwise require if let or match. Generators use return to finish and fail to report errors.

## 3. Error operations that can wait

| Need | Initial syntax |
| --- | --- |
| Recover a value | catch with a value or block |
| Propagate | ? or fail err inside catch |
| Change the error and preserve its origin | fail NewError cause err |
| Handle several families | Signature union and match on err |
| Distinguish stages sharing an error type | Enum variants per stage |

Keep try and mapErr as proposals until an example needs a transformed Result for later use. Immediate propagation can use catch and fail. Preserve traces across storage, .await and forwarding. Decide what happens when match Err(err) extracts a value and code outside the branch raises it again.

## 4. One call, one return type

The [file proposal](fs.md) uses fs.readText(path).await? and reserves blocking.readText(path)? for synchronous calls. stdout and stderr writes are synchronous.

| Declaration | Call type |
| --- | --- |
| fn f() -> T ! E | Result<T, E> |
| async fn f() -> T ! E | Task<Result<T, E>> |
| gen fn f() yield T | Generator<T> |
| gen fn f() yield T -> O | Generator<T, O> |
| async gen fn f() yield T -> O ! E | AsyncGenerator<T ! E, O> |

For gen, T describes each element and O the value of `return`. Both are done. The [README](../README.md#generators) describes them, with `for item? in` and `for item.await? in`.

## 5. Tasks, permissions and cancellation

- main.peak awaits local before worker. If local becomes fallible, local.await? could leave worker unattended. Join both started tasks when both must finish. Check outstanding tasks at every exit.
- The draft drops Completed(value) while lookup in lib.peak returns it. Allow both policies via match and require explicit discard if cancellation results require handling.
- Test whether a read parameter returned into a let binding preserves permissions across signatures. An identity function on List<int> should prevent accidental write access. Check bound methods too.
- Views and shallow clones may share references. Check elements when transferring collections to parallel async. Transfer mechanics remain open.

## 6. Collections, indexing and inference

- Infer int[] for let xs = [1, 2] by default and use fixed size for an int[2] target. In reversed([1, 2]), T[N] supplies context to infer N. Require annotations for [] without context.
- When resizing a list with active views, consider retaining old storage for views and detaching the list. Document when writes stop being shared. Compare with rejecting the resize before approval.

## 7. Syntax and libraries

- Keep T[] and List<T> as aliases with one API. Accept Slice<T> for regions requiring no growth.
- Examples declare constructors with new and call Class.new. Decide how to handle a parameter hiding a field without this. Try rejecting collisions with a suggested local rename.
- Structural checks for Handler and Comparable must include method errors. An additional failure would break the caller's contract.
- Start with AsyncIterator for generators and stdin.lines(). Revisit Stream for producers with specific buffering and backpressure policies.
- Scripts assume default exports and implicitly available types. Define the prelude and module visibility before turning the demo into a compiler test.
