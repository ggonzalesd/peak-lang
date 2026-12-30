set -eu
mkdir -p .tmp
test "$(./cauce examples/ejemplo.cau)" = 42
./cauce examples/ejemplo.cau -o .tmp/test.cb
test "$(./cauce .tmp/test.cb)" = 42
for bad in '+' '2147483647 1 +' 'desconocido'; do
    echo "$bad" > .tmp/error.cau
    if ./cauce .tmp/error.cau; then exit 1; fi
done
echo ':doble 2 * ; 4 doble doble ! -5 doble !' > .tmp/uso.cau
test "$(./cauce .tmp/uso.cau)" = "16
-10"
./cauce examples/saludo.cau -o .tmp/saludo.cb
for script in examples/saludo.cau .tmp/saludo.cb; do
    printf 'Ana\r\n' | ./cauce "$script" > .tmp/out 2> .tmp/err
    test "$(cat .tmp/out)" = "¿Cómo te llamas?
Ana
14"
    test "$(cat .tmp/err)" = Listo
    if ./cauce "$script" < /dev/null > /dev/null; then exit 1; fi
done
for bad in 'let x = "a" + 2;' 'let x = y;' 'let x = 1 + ;' 'let x = 1; let x = 2;'; do
    echo "$bad" > .tmp/error.cau
    if ./cauce .tmp/error.cau; then exit 1; fi
done
for bad in 'import { stdout } from "std/io";' 'from "std/io" import { console };'; do
    echo "$bad" > .tmp/error.cau
    if ./cauce .tmp/error.cau; then exit 1; fi
done
