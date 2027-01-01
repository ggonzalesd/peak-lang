---
title: "Writing tests"
description: "Turn a pricing rule into boundary cases, check both sides of a Result and isolate a failing test."
order: 45
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - tests/language/lists.test.peak
  - tests/language/asserts.test.peak
  - tests/language/option_result.test.peak
  - tests/errors/control_flow.peak
  - crates/cli/src/testing/discovery.rs
  - crates/cli/src/testing/mod.rs
  - crates/cli/src/help.rs
---

A garage gives drivers the first fifteen minutes free. After that each minute costs two units. A test for an hour would miss a common mistake: charging for minute fifteen.

## Build a test around a boundary

Save this as `parking.test.peak`. You can put the code and its tests together. If the pricing rule already lives in another module, import that function instead of duplicating it.

```peak
fn charge(minutes: int) -> int ! string {
  if minutes < 0 {
    fail "Negative time";
  }
  if minutes <= 15 {
    return 0;
  }
  return (minutes - 15) * 2;
}

describe "Parking" {
  test "last free minute" {
    assert(charge(15) == Ok(0));
  }
  test "first paid minute" {
    assert(charge(16) == Ok(2));
  }
  test "invalid time" {
    assert(charge(-1) == Err("Negative time"));
  }
}
```

Run `peak test parking.test.peak`. Expect **3 passed**. Each assertion checks the whole result. A fallback such as `charge(-1) catch 0` would hide the difference between a rejected input and a free stay. Comparing `Err` pins the message too. Use `is_err()` if only failure matters.

## Make a test fail on purpose

Change `minutes <= 15` to `minutes < 15`. **All three tests still pass.** At 15 the second formula also produces zero. The test observes the public result, so both implementations are equivalent for this input.

Now change the formula to `minutes * 2`. At 16 it produces 32 instead of 2. Run `peak test --filter "first paid" parking.test.peak` to isolate the failing case. Restore the subtraction and run the entire file.

## Decide what to share

A `describe` groups tests and can contain setup. In the language suite, one test sorts a shared list while the next starts with the original order. Put shared initial values in the group. Keep each test independent of which test ran before it.

`assert` needs a boolean. In a compound assertion, evaluation stops at the first false operand of `&&`. Keep setup outside the assertion if later checks need its effects.

## Run a suite

- `peak test` searches the current directory. Pass specific files or directories to narrow discovery.
- `peak test --ci` fails if a focused `.only` remains. A run with no tests also fails.
- `peak test --timeout 1000` limits each test to one second. The default is 5000 milliseconds. Zero disables the limit.
