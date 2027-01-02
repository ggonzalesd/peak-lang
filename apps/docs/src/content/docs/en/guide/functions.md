---
title: Functions and closures
description: Pass a pricing rule to a function, keep state between calls and predict what a callback will read.
order: 22
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/types/functions.peak
  - tests/language/functions.test.peak
  - tests/language/closures.test.peak
  - tests/errors/closures.peak
  - crates/check/src/lambdas.rs
  - crates/check/src/functions/bodies.rs
---

A delivery service charges two units for shipping. Shops can change the price of each item. Keep the shipping fee in one place and give each shop a way to calculate its own subtotal.

## Pass a rule or pass a result?

Read `fn(int) -> int` as “give me an integer and I will give you an integer.” That is the contract for the second argument to `estimate`.


```peak
fn estimate(units: int, price: fn(int) -> int) -> int {
  return price(units) + 2;
}

fn regular(n: int) -> int {
  return n * 5;
}

let offer = (n: int) => n * 4;
console.log(estimate(3, regular));
console.log(estimate(3, offer));
console.log(estimate(3, n => n * 3));
```

```text
17
14
11
```

The choice of rule and the decision to run it happen at different points. `regular` is a function value. `regular(3)` would calculate 15 immediately, so Peak would receive an integer where it expects a function. Inside `estimate`, the call `price(units)` runs the selected rule exactly once. The three subtotals are 15, 12 and 9. Each gets the same shipping fee.

The three spellings serve different purposes:

- A declaration such as `fn regular(n: int) -> int` gives the operation a name and a checked contract. Use `return` to send a value back, or leave the last value without a semicolon. A path that can reach the end without returning the required value gives C222.
- A standalone expression such as `(n: int) => n * 4` needs enough information to type its parameter. `let offer = n => n * 4;` gives C329. You can also write `let offer: fn(int) -> int = n => n * 4;`.
- In `estimate(3, n => n * 3)` the parameter of `estimate` already specifies the input type. The expression after `=>` supplies the result. Use `void` for a function called only for its effects.

## Return a function with its own state

A shop now wants to deduct charges from a budget over many calls. A closure is a function that keeps access to variables from the surrounding scope. The two arrows in `fn budget(start: int) -> fn(int) -> int` describe two calls. The first takes the starting balance and returns a function. The second takes the cost and returns the new balance.


```peak
fn budget(start: int) -> fn(int) -> int {
  let left = start;
  return (cost: int) => {
    left -= cost;
    return left;
  };
}

let food = budget(20);
let travel = budget(20);
let charge = food;
console.log(food(4));
console.log(charge(3));
console.log(travel(3));
```

```text
16
13
17
```

Trace the variables rather than the names of the functions:

| Call | Food balance | Travel balance |
| --- | ---: | ---: |
| After setup | 20 | 20 |
| `food(4)` | 16 | 20 |
| `charge(3)` | 13 | 20 |
| `travel(3)` | 13 | 17 |

Each call to `budget` creates its own `left`. Assigning `food` to `charge` gives you a second way to call the same closure. The captured variable survives the return from `budget`. The parameter `start` is fixed, so the code uses a local `let left` for the changing amount.

## Why delayed callbacks can read the same value

Suppose you save callbacks during a loop and run them once the loop has finished. A name declared outside the loop refers to one variable across iterations. A declaration inside the loop creates a separate binding each time.


```peak
fn alerts() -> (fn() -> int)[] {
  let callbacks: (fn() -> int)[] = [];
  let latest = 0;
  for id in 1..4 {
    latest = id;
    let local = id;
    callbacks.push(() => local * 10 + latest);
  }
  return callbacks;
}

for read in alerts() {
  console.log(read());
}
```

```text
13
23
33
```

The range `1..4` visits 1, 2 and 3. Each callback has its own `local`, and all three read the same `latest`, which is 3 when called. Thus the first result is `1 * 10 + 3`. If you expect 11, 22 and 33, use `local` in both positions.

To see the opposite behavior, move `let local = 0;` before the loop and change the inner declaration to `local = id;`. All three callbacks will return 33. When a callback unexpectedly reads the last value, locate the declaration of the variable it uses.

## Wrap a function with any parameters

Sometimes you want to add something around a function without knowing what it takes. `...A` is a list of types: none, one or several. `(...values)` takes all the values together, and `f(...values)` passes them again in the same order.

```peak
fn logged<...A, R>(name: string, f: fn(...A) -> R) -> fn(...A) -> R {
  (...values) => {
    console.log("call {name}");
    f(...values)
  }
}

fn add(a: int, b: int) -> int { a + b }

let sum = logged("add", add);
console.log(sum(1, 2));
```

```text
call add
3
```

`sum` is a `fn(int, int) -> int`, so `sum(1, "a")` does not compile. Inside `logged` nobody knows the types: you can keep `values` or pass it on, but not read its parts. With `<readonly ...A>` it only takes functions whose parameters never change.
