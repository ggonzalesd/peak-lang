---
title: "Cadenas, caracteres y bytes"
description: "Elige la unidad para limitar una cadena, extrae un fragmento e interpreta posiciones Unicode."
order: 24
reviewedAt: '55bfe4c015290c37dd0fc479d9062109fb55c37fc2c9382a0862ce2430921e19'
sources:
  - examples/basics/text.peak
  - tests/examples/basics/text.out
  - tests/language/strings.test.peak
  - tests/errors/text.peak
  - crates/vm/src/exec/text.rs
---

Un dispositivo reserva cinco bytes para una etiqueta. Alguien escribe tres caracteres. ¿Caben? Depende de qué caracteres haya elegido.

## Mide la misma cadena dos veces

```peak
from "std/console" import { console };

let tag = "Añ😀";
console.log("{tag.length} / {tag.byte_length}")!;
console.log(tag.slice(1, 3) catch "?")!;
for c in tag.chars() {
  console.log("{c}: {int(c)}")!;
}
```

```text
3 / 7
ñ😀
A: 65
ñ: 241
😀: 128512
```

`length` cuenta valores escalares Unicode. `byte_length` cuenta bytes en UTF-8. La A ocupa un byte, la ñ ocupa dos y el emoji ocupa cuatro. La etiqueta supera el límite por dos bytes. Para aplicar ese límite comprueba `tag.byte_length <= 5`.

## Extrae un intervalo

Los dos argumentos de `slice` son posiciones de caracteres. Empieza en cero y excluye el extremo final. El intervalo de 1 a 3 incluye la ñ y el emoji. Si usas 7 como extremo final porque la cadena tiene siete bytes, obtienes `None`. El ejemplo elige un reemplazo con `catch`.

Un corte en el extremo final, `tag.slice(3, 3)`, da `Some("")`. Un intervalo vacío en una posición válida se distingue de uno inválido. Conserva el [Option](../options/) si quien llama necesita saber cuál de los dos casos ocurrió.

## Inspecciona un carácter

Un literal con comillas simples como `'ñ'` tiene tipo `char`. Las comillas dobles producen una cadena. En el bucle, `int(c)` da el punto de código del carácter. Para un protocolo que trabaja con bytes recorre `tag.bytes()`. La misma entrada produce siete iteraciones.

## Cuenta lo que ve la persona

Compara `"ñ"` con `"n\u{303}"`. La segunda forma usa una virgulilla combinante separada. Pueden verse iguales en pantalla aunque sus longitudes sean uno y dos. Si extraes el primer escalar de la segunda cadena queda solo la n. Tenlo presente al recortar nombres para mostrarlos.
