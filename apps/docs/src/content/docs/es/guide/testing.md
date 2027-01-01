---
title: "Cómo escribir pruebas"
description: "Convierte una regla de precios en casos límite, comprueba ambos resultados y aísla una prueba que falla."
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

Un estacionamiento ofrece gratis los primeros quince minutos. Después cobra dos unidades por minuto. Si solo pruebas una hora, puedes pasar por alto un error habitual: cobrar el minuto quince.

## Prueba el límite de la regla

Guarda el archivo como `parking.test.peak`. Puedes reunir el código y las pruebas. Si la regla ya existe en otro módulo, importa esa función para evitar duplicarla.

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

Ejecuta `peak test parking.test.peak`. Verás **3 passed**. Cada aserción comprueba el resultado completo. Con `charge(-1) catch 0` perderías la diferencia entre una entrada rechazada y una estancia gratuita. Comparar con `Err` también fija el mensaje. Usa `is_err()` si solo te importa que falle.

## Provoca un fallo a propósito

Cambia `minutes <= 15` por `minutes < 15`. **Las tres pruebas siguen pasando.** Para 15, la segunda fórmula también da cero. La prueba observa el resultado público, así que ambas implementaciones son equivalentes para esa entrada.

Ahora cambia la fórmula por `minutes * 2`. Para 16 da 32 en vez de 2. Ejecuta `peak test --filter "first paid" parking.test.peak` para aislar el caso que falla. Recupera la resta y ejecuta el archivo completo.

## Decide qué compartir

Un `describe` agrupa pruebas y puede incluir preparación. En las pruebas del lenguaje, un caso ordena una lista compartida y el siguiente empieza con el orden original. Pon los valores iniciales comunes dentro del grupo. Cada prueba debería poder ejecutarse sin depender de la anterior.

`assert` exige un booleano. En una aserción compuesta, la evaluación se detiene en el primer operando falso de `&&`. Si otras comprobaciones necesitan los efectos de una operación, ejecútala antes de la aserción.

## Ejecuta un conjunto de pruebas

- `peak test` busca en el directorio actual. Pasa archivos o directorios para limitar la búsqueda.
- `peak test --ci` falla si queda una marca `.only`. Una ejecución sin pruebas también falla.
- `peak test --timeout 1000` limita cada prueba a un segundo. El límite predeterminado es de 5000 milisegundos. Cero lo desactiva.
