# Checks the executables of peak build.
set -eu
export NO_COLOR=1
cli=$(realpath "${PEAK:-./build/peak}")
mkdir -p .tmp
work=$(mktemp -d .tmp/executables.XXXXXX)
trap 'rm -rf "$work"' EXIT
cd "$work"

# Compares the status and the whole output of a command.
check_case() {
    name=$1 expected_status=$2 expected=$3
    shift 3
    status=0
    "$@" > out 2>&1 < /dev/null || status=$?
    # The size changes with each version.
    sed -i 's/ ([0-9.]* MB)$//' out
    if [ "$status" != "$expected_status" ] || [ "$(cat out)" != "$expected" ]; then
        echo "FAILED: $name — expected status $expected_status, got $status" >&2
        echo "  expected: $expected" >&2
        cat out >&2
        exit 1
    fi
    echo "OK: $name"
}

cat > hello.peak <<'E'
from "std/process" import { process };
console.log("hello {process.args.join(" ")}");
E
check_case "build a file" 0 "Built hello" "$cli" build hello.peak
check_case "its arguments" 0 "hello a --help" ./hello a --help
check_case "without the environment" 0 "hello " env -i ./hello
mkdir -p away && mv hello away/renamed
check_case "another name and folder" 0 "hello x" away/renamed x

cat > status.peak <<'E'
from "std/process" import { process };
fn take(list: int[]) -> int { return list[5]!; }
if process.args.length == 0 { return 7; }
console.log("before");
take([1]);
E
check_case "choose the output" 0 "Built bin/status" "$cli" build status.peak -o bin/status
check_case "the status of the program" 7 "" bin/status
check_case "an error has its place" 1 "before
status.peak:2:45: runtime error: Expected a value but found None
  called from status.peak:5:5" bin/status x

cat > threads.peak <<'E'
from "std/task" import { all };
parallel async fn twice(n: int) -> int ! TaskError { return n * 2; }
console.log(all([twice(1), twice(2)]).await!);
E
"$cli" build threads.peak > out
check_case "uses threads" 0 "[2, 4]" ./threads

# Only a program that can encrypt has TLS.
echo 'from "std/net" import { TcpStream }; console.log(TcpStream.connect("127.0.0.1", 1).await.is_err());' > plain.peak
echo 'from "std/tls" import { Certificate }; console.log(Certificate.from_pem("x").err());' > secure.peak
echo 'from "std/http" import { http }; console.log(http.get("https://127.0.0.1:1").await.is_err());' > client.peak
for name in plain secure client; do "$cli" build $name.peak > out; done
check_case "without TLS" 0 "true" ./plain
check_case "with a certificate" 0 "Some(certificate: there is no certificate in PEM)" ./secure
check_case "with HTTPS" 0 "true" ./client
if [ $(($(stat -c %s plain) + 1000000)) -gt "$(stat -c %s client)" ] || [ $(($(stat -c %s plain) + 1000000)) -gt "$(stat -c %s secure)" ]; then
    echo "FAILED: a program that encrypts nothing has TLS" >&2
    exit 1
fi

echo 'let a: int = "x";' > wrong.peak
check_case "an error of the source" 1 'wrong.peak:1:14: error[C241]: Expected int, found string
1 | let a: int = "x";
  |              ^~~' "$cli" build wrong.peak
[ ! -e wrong ] || { echo "FAILED: a wrong program has an executable" >&2; exit 1; }
check_case "an output that is a folder" 1 "bin: build: Cannot write it: Is a directory (os error 21)" "$cli" build hello.peak -o bin
[ ! -e bin.new ] || { echo "FAILED: a file is left after an error" >&2; exit 1; }
check_case "an output that is a source" 2 "peak: That is the name of a file of Peak. For bytecode, write 'peak main.peak -o main.peakc'. See 'peak help build'" "$cli" build hello.peak -o hello.peak
check_case "the runner alone" 1 "peak-runner: It has no program. 'peak build' makes an executable with one" "$(dirname "$cli")/peak-runner"
cp away/renamed damaged && printf 'PEAKEXE1' >> damaged
check_case "a damaged executable" 1 "peak: The program in this executable is damaged" ./damaged

mkdir shop && printf '[workspace]\nmembers = ["apps/*", "libs/*"]\n' > shop/peak.toml
for app in web job; do
    "$cli" init shop/apps/$app > out
    printf '\n[dependencies]\nmoney = "workspace:"\n' >> shop/apps/$app/peak.toml
    printf 'from "money" import { greet };\nconsole.log(greet("%s"));\n' $app > shop/apps/$app/src/main.peak
done
"$cli" init --lib shop/libs/money > out
cd shop
check_case "every program of a workspace" 0 "Built build/job
Built build/web" "$cli" build
check_case "has its packages inside" 0 "Hello, web" env -i build/web
check_case "one output for two programs" 2 "peak: The workspace has several programs. Write the name of one with '-o'. See 'peak help build'" "$cli" build -o all
printf '\n[build]\noutput = "dist/server"\n' >> apps/web/peak.toml
check_case "the output of peak.toml" 0 "Built apps/web/dist/server" "$cli" build web
cd apps/job/src
check_case "the package of this folder" 0 "Built ../../../build/job" "$cli" build
cd ../../..
check_case "a library" 1 "libs/money/peak.toml: error[C333]: The package 'money' has no src/main.peak" "$cli" build money
sed -i 's/^output = .*/output = "..\/web"/' apps/web/peak.toml
check_case "an output outside the package" 1 'apps/web/peak.toml:9:10: error[C335]: Expected a file of this package, as in "build/app"
9 | output = "../web"
  |          ^~~~~~~~' "$cli" build web
