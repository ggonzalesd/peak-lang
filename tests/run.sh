set -eu
mkdir -p .tmp
work=$(mktemp -d .tmp/tests.XXXXXX)
trap 'rm -rf "$work"' EXIT
cli=./build/cauce

check_case() {
    name=$1
    expected_status=$2
    expected_out=$3
    expected_err=$4
    shift 4
    status=0
    "$cli" "$@" > "$work/out" 2> "$work/err" || status=$?
    printf '%s' "$expected_out" > "$work/expected_out"
    printf '%s' "$expected_err" > "$work/expected_err"
    if [ "$status" != "$expected_status" ] ||
       ! cmp -s "$work/expected_out" "$work/out" ||
       ! cmp -s "$work/expected_err" "$work/err"; then
        echo "FALLÓ: $name ($*) — estado esperado $expected_status, obtenido $status" >&2
        diff -u "$work/expected_out" "$work/out" >&2 || :
        diff -u "$work/expected_err" "$work/err" >&2 || :
        exit 1
    fi
    echo "OK: $name"
}

invalid() {
    printf '%s\n' "$1" > "$work/error.cau"
    check_case "$1" 1 '' "$work/error.cau$2
" check "$work/error.cau"
}

check_case "ejemplo" 0 '42
' '' examples/ejemplo.cau
check_case "compilar pila" 0 '' '' examples/ejemplo.cau -o "$work/test.cb"
check_case "ejecutar pila" 0 '42
' '' "$work/test.cb"
echo ':doble 2 * ; 4 doble doble ! -5 doble !' > "$work/uso.cau"
check_case "definiciones" 0 '16
-10
' '' "$work/uso.cau"

check_case "compilar saludo" 0 '' '' examples/saludo.cau -o "$work/saludo.cb"
for script in examples/saludo.cau "$work/saludo.cb"; do
    check_case "verificar sin leer ni escribir $script" 0 '' '' check "$script" < /dev/null
    printf 'Ana\r\n' | check_case "saludo $script" 0 '¿Cómo te llamas?
Ana
14
' 'Listo
' "$script"
    check_case "fin de entrada $script" 1 '¿Cómo te llamas?
' "$script: ejecución (byte 21): Fin de entrada al exigir Some
" "$script" < /dev/null
done

invalid '+' ': verificación (byte 0): Faltan valores'
invalid 'desconocido' ': compilación: Entrada inválida'
invalid 'let x = "a" + 2;' ':1: compilación: Se requieren enteros'
invalid 'let x = y;' ':1: compilación: Variable desconocida'
invalid 'let x = 1 + ;' ':1: compilación: Se esperaba un nombre'
invalid 'let x = 1;
let x = 2;' ':2: compilación: Variable repetida'
invalid 'import { stdout } from "std/io";' ': compilación: Entrada inválida'
invalid 'from "std/io" import { console };' ':1: compilación: Módulos distintos'

echo '2147483647 1 +' > "$work/overflow.cau"
check_case "desbordamiento dinámico" 1 '' "$work/overflow.cau: ejecución (byte 10): Desbordamiento
" "$work/overflow.cau"
printf 'CAU1N' > "$work/bad.cb"
check_case "operando truncado" 1 '' "$work/bad.cb: verificación (byte 0): Número incompleto
" check "$work/bad.cb"
printf 'CAU1Stexto\000WL\001' > "$work/bad.cb"
check_case "verificar antes de imprimir" 1 '' "$work/bad.cb: verificación (byte 8): Variable sin inicializar
" "$work/bad.cb"
check_case "uso incorrecto" 2 '' 'Uso: cauce [check] archivo | cauce fuente -o salida
' check
