---
title: Funciones y cierres
description: Pasa una regla de precios a una función, conserva estado entre llamadas y anticipa qué leerá una función diferida.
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

Un servicio de reparto cobra dos unidades por el envío. Cada tienda puede decidir cuánto cuesta cada artículo. ¿Cómo mantienes el coste del envío en un solo lugar y permites que cada tienda calcule su subtotal?

## ¿Pasar la regla o pasar el resultado?

Lee `fn(int) -> int` como «dame un entero y te devolveré un entero». Ese es el contrato del segundo argumento de `estimate`.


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

Elegir la regla y ejecutarla son dos pasos distintos. `regular` es una función que puedes pasar como valor. `regular(3)` calcularía 15 en ese instante y Peak recibiría un entero donde esperaba una función. Dentro de `estimate`, la llamada `price(units)` ejecuta la regla elegida una vez. Los tres subtotales son 15, 12 y 9. A cada uno se le suma el mismo envío.

Cada forma de escribir la regla tiene un uso:

- Una declaración como `fn regular(n: int) -> int` da nombre a la operación y establece su contrato. Usa `return` para devolver el resultado, o deja el último valor sin punto y coma. Si alguna ruta puede alcanzar el final sin devolver el valor requerido, aparece C222.
- Una expresión independiente como `(n: int) => n * 4` requiere información para deducir el tipo del parámetro. `let offer = n => n * 4;` produce C329. También puedes escribir `let offer: fn(int) -> int = n => n * 4;`.
- En `estimate(3, n => n * 3)`, la firma de `estimate` ya indica el tipo de entrada. La expresión que sigue a `=>` aporta el resultado. Usa `void` cuando la función solo realiza una acción.

## Devolver una función con estado propio

Una tienda quiere descontar gastos de un presupuesto a lo largo de varias llamadas. Un cierre es una función que conserva acceso a variables de su entorno. Las dos flechas de `fn budget(start: int) -> fn(int) -> int` describen dos llamadas. La primera recibe el saldo inicial y devuelve una función. La segunda recibe el coste y devuelve el saldo actualizado.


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

Sigue los saldos para ver qué variables comparte cada llamada:

| Llamada | Saldo de comida | Saldo de transporte |
| --- | ---: | ---: |
| Al empezar | 20 | 20 |
| `food(4)` | 16 | 20 |
| `charge(3)` | 13 | 20 |
| `travel(3)` | 13 | 17 |

Cada llamada a `budget` crea su propia variable `left`. Asignar `food` a `charge` ofrece una segunda forma de llamar al mismo cierre. La variable capturada sigue disponible después de que termine `budget`. El parámetro `start` es fijo, así que el código usa una variable local `let left` para el saldo que cambia.

## Por qué varias funciones pueden leer el mismo valor

Imagina que guardas funciones durante un bucle y las ejecutas al acabar. Si declaras una variable fuera del bucle, todas las vueltas comparten esa variable. Si la declaras dentro, cada vuelta crea una distinta.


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

El rango `1..4` recorre 1, 2 y 3. Cada cierre tiene su propio `local`, mientras que los tres leen el mismo `latest`, que vale 3 al ejecutar las funciones. Por eso el primer resultado es `1 * 10 + 3`. Si esperabas 11, 22 y 33, usa `local` en las dos posiciones.

Prueba ahora lo contrario. Pon `let local = 0;` antes del bucle y cambia la declaración interior por `local = id;`. Las tres llamadas devolverán 33. Cuando una función diferida lea siempre el último valor, busca dónde declaraste la variable que utiliza.

## Envolver una función con cualquier parámetro

A veces quieres añadir algo alrededor de una función sin saber qué recibe. `...A` es una lista de tipos: ninguno, uno o varios. `(...values)` recibe todos los valores juntos y `f(...values)` los pasa otra vez en el mismo orden.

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

`sum` es una `fn(int, int) -> int`, así que `sum(1, "a")` no compila. Dentro de `logged` nadie sabe qué tipos hay: puedes guardar `values` o pasarlo, pero no leer sus partes. Con `<readonly ...A>` solo acepta funciones cuyos parámetros nunca cambian.
