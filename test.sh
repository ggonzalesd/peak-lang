set -eu
mkdir -p .tmp
test "$(./cauce ejemplo.cau)" = 42
./cauce ejemplo.cau -o .tmp/test.cb
test "$(./cauce .tmp/test.cb)" = 42
for bad in '+' '2147483647 1 +' 'desconocido'; do
    echo "$bad" > .tmp/error.cau
    if ./cauce .tmp/error.cau; then exit 1; fi
done
echo ':doble 2 * ; 4 doble doble ! -5 doble !' > .tmp/uso.cau
test "$(./cauce .tmp/uso.cau)" = "16
-10"
