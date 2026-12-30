# Cauce

El compilador y la máquina virtual en C11 están en `src/`, las pruebas en
`tests/` y los programas de ejemplo en `examples/`. Usa `make` para compilar. Ejecuta `make test` con GCC y un shell POSIX.

```
./build/cauce examples/ejemplo.cau
./build/cauce examples/ejemplo.cau -o ejemplo.cb
./build/cauce ejemplo.cb
```

Ambas ejecuciones imprimen 42. Para llevar un .cb a otro equipo necesitas
la máquina virtual Cauce compilada para ese equipo.

## Experimento de sintaxis

La primera versión expresa el cálculo como `7 2 * 3 * !`.
Cada entero entra en una pila. Los operadores +, - y * toman los dos últimos
valores y dejan el resultado. Así, `9 4 - !` imprime 5 y consume el resultado.
Separa las palabras con espacios o saltos de línea.

La segunda versión permite nombrar pasos. En examples/lib/numeros.cau se define
`:doble 2 * ;` y luego `:sextuple doble 3 * ;`. El ejemplo usa ambos
pasos mediante una sola llamada.

```
@lib/numeros.cau
7 sextuple !
```

@ incluye el archivo en ese punto, relativo al archivo que lo importa.
Los nombres son globales, únicos y admiten letras a-z y guion bajo.
El compilador copia las instrucciones de cada palabra al usarla.
Esto permite distribuir el bytecode sin los módulos fuente y limita
las llamadas a palabras ya definidas. No admite recursión.

CAU1 usa enteros de 32 bits con signo, límite de 4096 bytes de instrucciones,
256 palabras y 16 niveles de inclusión. La VM detecta errores de pila
durante la ejecución. El prototipo admite fuentes de texto de confianza.

## Diseño del lenguaje de scripts

El [diseño propuesto](docs/lenguaje.md) y las [alternativas de entrada y salida](docs/stdio.md)
describen la próxima versión. Los ejemplos de esas páginas todavía no se ejecutan con el prototipo CAU1.

## Primer script con entrada y salida

Ejecuta `./build/cauce examples/saludo.cau` y escribe un nombre. Los archivos que empiezan
con `from` o `let` usan el compilador experimental. Admite variables de
solo lectura con inferencia de enteros de 32 bits y cadenas sin escapes,
paréntesis y los operadores +, - y *. El bytecode se guarda con
`./build/cauce examples/saludo.cau -o .tmp/saludo.cb` tras crear .tmp.

El compilador reconoce directamente las llamadas del ejemplo. En
`stdin.readLine().await!!` el primer ! exige éxito y el segundo exige una
línea. Una línea vacía es válida. El fin de entrada provoca un error.
Esta primera versión bloquea el hilo, admite hasta 4096 bytes acumulados
de entrada incluyendo terminadores internos y aún carece de tareas,
Option general y errores recuperables. console.log acepta un solo valor.
