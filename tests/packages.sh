# Checks peak.toml, workspaces, init and run.
set -eu
export NO_COLOR=1
cli=${PEAK:-./build/peak}
mkdir -p .tmp
work=$(mktemp -d .tmp/packages.XXXXXX)
trap 'rm -rf "$work"' EXIT
cli=$(realpath "$cli")
cd "$work"

# Compares the status and the first line of both outputs.
check_case() {
    name=$1 expected_status=$2 expected=$3
    shift 3
    status=0
    "$cli" "$@" > out 2>&1 || status=$?
    if [ "$status" != "$expected_status" ] || [ "$(head -1 out)" != "$expected" ]; then
        echo "FAILED: $name — expected status $expected_status, got $status" >&2
        echo "  expected: $expected" >&2
        cat out >&2
        exit 1
    fi
    echo "OK: $name"
}

# Writes a peak.toml and checks its error.
manifest() {
    printf '%b' "$1" > bad/peak.toml
    check_case "manifest: $2" 1 "bad/peak.toml:$2" check bad/main.peak
}

# Checks the error of a file of the member api.
import() {
    echo "from \"$1\" import { greet };" > shop/apps/api/src/try.peak
    check_case "import $1" 1 "$2" check shop/apps/api/src/try.peak
}

check_case "run without a package" 1 "peak: error[C333]: There is no peak.toml here. Create one with 'peak init'" run
check_case "create a program" 0 "Created shop/apps/api/peak.toml" init shop/apps/api
check_case "create a library" 0 "Created shop/packages/users/peak.toml" init --lib shop/packages/users
check_case "create outside the members" 0 "Created shop/libs/money/peak.toml" init shop/libs/money --lib
check_case "keep an old peak.toml" 1 "shop/apps/api: init: There is already a peak.toml" init shop/apps/api
check_case "several folders" 2 "peak: Expected one folder. See 'peak help init'" init a b
check_case "name of a folder" 0 "Created 2 My_App!/peak.toml" init "2 My_App!"
grep -q '^name = "my_app"$' "2 My_App!/peak.toml"
check_case "run a file" 2 "peak: Expected the name of a package. Run a file without 'run'. See 'peak help run'" run main.peak

cat > shop/peak.toml <<'E'
[workspace]
members = [
  "apps/*", # programs
  'packages/*',
]

[catalog]
money = "path:libs/money"
router = "github:ana/router@3.4.0"

[catalogs.old]
money = "path:libs/none"
E
cat >> shop/apps/api/peak.toml <<'E'

[dependencies]
people = "workspace:users"
money = "catalog:"
router = "catalog:"
nobody = "workspace:"
other = "catalog:"
direct = "path:../../libs/money"

[aliases]
"@" = "./src"
"@config" = "./src/config.peak"
E
echo 'export const greet = "Eva";' > shop/apps/api/src/config.peak
cat > shop/apps/api/src/main.peak <<'E'
from "people" import { greet };
from "money" import { greet as pay };
from "direct" import { greet as same };
from "@/config.peak" import { greet as name };
from "@config" import { greet as again };
console.log("{greet(name)} {pay(again)} {same(name)}");
E
text="Hello, Eva Hello, Eva Hello, Eva"
check_case "run a file of a package" 0 "$text" shop/apps/api/src/main.peak
check_case "compile a package" 0 "" shop/apps/api/src/main.peak -o app.peakc
check_case "run the bytecode of a package" 0 "$text" app.peakc
cd shop
check_case "run the only program" 0 "$text" run
check_case "run a member" 0 "$text" run api
check_case "run a library" 1 "packages/users/peak.toml: error[C333]: The package 'users' has no src/main.peak" run users
check_case "run an unknown member" 1 "peak.toml: error[C333]: The workspace has no member 'nope'" run nope
cd packages/users/src
check_case "run from another folder" 0 "$text" run api
cd ../../../apps/api/src
check_case "run from src" 0 "$text" run
cd ../../../..
"$cli" init shop/apps/web > out
cd shop
check_case "several programs" 1 "peak.toml: error[C333]: Choose what to run: api, web" run
cd ..

file=shop/apps/api/src/try.peak:1:6: api=shop/apps/api/peak.toml
import users "$file error[C333]: 'users' is not in [dependencies] of $api"
import people/src "$file error[C333]: A package only shows what its src/lib.peak exports. Import \"people\""
import @x/a.peak "$file error[C333]: '@x' is not in [aliases] of $api"
import @/none.peak "$file error[C307]: Cannot open '@/none.peak'"
import @ "$file error[C333]: Cannot open 'shop/apps/api/src/index.peak', which is '@'"
import @/config "$file error[C307]: Write the extension of the file: \"@/config.peak\""
import ../../../packages/users/src/lib.peak "$file error[C333]: This file is in another package. Import the package by its name"
import @/../../../libs/money/src/lib.peak "$file error[C333]: This file is in another package. Import the package by its name"
import ../../../../bad/main.peak "$file error[C307]: Cannot open '../../../../bad/main.peak'"
import router "shop/peak.toml:9:10: error[C334]: 'github:ana/router@3.4.0' is not in shop/peak.lock. Run 'peak install'"
import nobody "$api:9:10: error[C334]: The workspace has no member 'nobody'"
import other "$api:10:9: error[C334]: 'other' is not in [catalog] of shop/peak.toml"
sed -i 's/^money = .*/money = "catalog:old"/' shop/apps/api/peak.toml
import money "shop/peak.toml:12:9: error[C334]: The folder 'libs/none' has no peak.toml"

# Only the program can replace a default impl of a package.
"$cli" init --lib coins > out
"$cli" init --lib prices > out
"$cli" init till > out
cat > coins/src/lib.peak <<'E'
export struct Coin { name: string }
default impl Display for Coin { fn to_string(this) -> string { return "coin {this.name}"; } }
E
cat > prices/src/lib.peak <<'E'
from "coins" import { Coin };
impl Display for Coin { fn to_string(this) -> string { return "price {this.name}"; } }
E
cat > till/src/main.peak <<'E'
from "coins" import { Coin };
console.log(Coin { name: "sol" });
E
printf '\n[dependencies]\ncoins = "path:../coins"\n' >> prices/peak.toml
printf '\n[dependencies]\ncoins = "path:../coins"\nprices = "path:../prices"\n' >> till/peak.toml
check_case "a default impl of a package" 0 "coin sol" till/src/main.peak
check_case "a package alone is the program" 0 "" check prices/src/lib.peak
cp till/src/main.peak main.old
echo 'import "prices";' >> till/src/main.peak
only="Only the program that runs can replace a 'default impl', and this is a package that it uses"
check_case "replace it from a package" 1 "prices/src/lib.peak:2:18: error[C326]: $only" check till/src/main.peak
{ cat main.old; sed 1d prices/src/lib.peak; } > till/src/main.peak
check_case "replace it from the program" 0 "price sol" till/src/main.peak
rm -r coins prices till main.old

# A package outside the members, and a repeated name.
printf '\n[dependencies]\nusers = "workspace:"\n' >> shop/libs/money/peak.toml
echo 'from "users" import { greet };' > shop/libs/money/src/try.peak
check_case "outside the members" 1 "shop/libs/money/peak.toml:6:9: error[C334]: This package is not a member of a workspace" check shop/libs/money/src/try.peak
sed -i 's/^name = .*/name = "api"/' shop/apps/web/peak.toml
import people "shop/apps/web/peak.toml:2:8: error[C334]: shop/apps/api/peak.toml has the same name"

# Two packages that import each other.
for name in a b; do "$cli" init --lib "$name" > out; done
printf '[dependencies]\nb = "path:../b"\n' >> a/peak.toml
printf '[dependencies]\na = "path:../a"\n' >> b/peak.toml
echo 'from "b" import { greet };' > a/src/lib.peak
echo 'from "a" import { greet };' > b/src/lib.peak
check_case "packages that import each other" 1 "b/src/lib.peak:1:6: error[C309]: Import cycle: 'a' already imports this file" check a/src/lib.peak

# An exported impl is for who imports it, and the others are for their file.
for name in texts reader; do "$cli" init --lib "$name" > out; done
printf '[dependencies]\ntexts = "path:../texts"\n' >> reader/peak.toml
cat > texts/src/lib.peak <<'E'
export import "./more.peak";
export struct Title { text: string }
impl string { fn mark(this) -> string { return "texts " + this; } }
impl Title { fn show(this) -> string { return this.text.mark(); } }
E
echo 'export impl string { fn quote(this) -> string { return "<" + this + ">"; } }' > texts/src/more.peak
cat > reader/src/lib.peak <<'E'
import "texts";
import "texts" as texts;
impl string { fn mark(this) -> string { return "reader " + this; } }
let title = texts.Title { text: "b" };
console.log("{"a".mark()}, {title.show()}, {"c".quote()}");
E
check_case "methods of each package" 0 "reader a, texts b, <c>" reader/src/lib.peak
printf 'import "texts" as texts;\nlet a = "a".quote();\n' > reader/src/other.peak
check_case "methods that are not imported" 1 "reader/src/other.peak:2:13: error[C256]: Unknown method 'quote' of string" check reader/src/other.peak
printf 'import "texts";\nlet a = "a".mark();\n' > reader/src/other.peak
check_case "methods that are not exported" 1 "reader/src/other.peak:2:13: error[C256]: Unknown method 'mark' of string" check reader/src/other.peak
printf 'from "texts" import { Title };\nimpl Title { fn show(this) -> int { return 1; } }\n' > reader/src/other.peak
check_case "a method that the type already has" 1 "reader/src/other.peak:2:17: error[C324]: 'Title' already has a method 'show'" check reader/src/other.peak

mkdir bad
echo 'from "users" import { greet };' > bad/main.peak
manifest 'name = "a"\n' '1:1: error[C335]: Write this below a table such as [package]'
manifest '[packages]\n' '1:1: error[C335]: The tables are package, build, native, native.<name>, workspace, catalog, catalogs.<name>, dependencies and aliases'
manifest '[package]\nversion = "1.0.0"\n' '1:1: error[C335]: [package] needs a name'
manifest '[package]\nname = "Ana"\n' '2:8: error[C335]: The name of a package has lowercase letters, digits, - and _'
manifest '[package]\nname = "std"\n' '2:8: error[C335]: The name of a package has lowercase letters, digits, - and _'
manifest '[package]\nname = "a"\nversion = "1.0"\n' '3:11: error[C335]: Expected three numbers, as in "1.0.0"'
manifest '[package]\nauthor = "a"\n' '2:1: error[C335]: [package] has name, version, description, license and repository'
manifest '[package]\nname = "a"\nname = "b"\n' '3:1: error[C335]: This name is repeated'
manifest '[package]\nname = "a"\n[package]\n' '3:1: error[C335]: This table is repeated'
manifest '[package]\nname = a\n' '2:8: error[C335]: Expected a text between quotes'
manifest '[package]\nname = "a\n' '2:8: error[C335]: This text has no closing quote'
manifest '[package]\nname = "a" b\n' '2:12: error[C335]: Expected the end of the line'
manifest '[package]\nname = ["a"]\n' '2:1: error[C335]: Expected one text and not a list'
manifest '[build]\ntarget = "a"\n' '2:1: error[C335]: [build] only has output'
manifest '[build]\noutput = "/a"\n' '2:10: error[C335]: Expected a file of this package, as in "build/app"'
manifest '[package\n' "1:9: error[C335]: Expected ']'"
manifest '[workspace]\n' '1:1: error[C335]: [workspace] needs members, as in members = ["packages/*"]'
manifest '[workspace]\nmembers = "a"\n' '2:11: error[C335]: Expected a list, as in ["packages/*"]'
manifest '[workspace]\nmembers = ["../a"]\n' '2:12: error[C335]: A member is a folder inside the workspace'
manifest '[workspace]\nmembers = ["a*"]\n' '2:12: error[C335]: The * takes the place of the whole last folder, as in "packages/*"'
manifest '[dependencies]\na = "^1.0.0"\n' '2:5: error[C335]: Expected "workspace:", "catalog:", "github:user/name@version" or "path:folder"'
manifest '[dependencies]\na = "github:ana/a"\n' '2:5: error[C335]: Expected a version, as in "github:ana/router@3.4.0"'
manifest '[catalog]\na = "workspace:"\n' '2:5: error[C335]: Expected "github:user/name@version" or "path:folder"'
manifest '[aliases]\nx = "./src"\n' '2:1: error[C335]: An alias starts with @ and has no /'
manifest '[aliases]\n"@" = "../src"\n' '2:7: error[C335]: Expected a path of this package, as in "./src"'
manifest '[dependencies]\nusers = "workspace:"\n' '2:9: error[C334]: This package is not a member of a workspace'
printf '[package]\r\nname = "a" # Windows\r\n\r\n[dependencies]\r\nusers = "path:../shop/packages/users"\r\n' > bad/peak.toml
check_case "lines that end with CRLF" 0 "" check bad/main.peak
manifest '[native]\nallow = "a"\n' '2:9: error[C335]: Expected a list, as in ["sqlite"]'
manifest '[native]\nlib = ["a"]\n' '2:1: error[C335]: [native] only has allow'
manifest '[native.Maths]\n' '1:9: error[C335]: The name of a library has lowercase letters, digits, - and _'
manifest '[native.maths]\nsystem = "../libm.so"\n' '2:10: error[C335]: Expected the file of a library of the system, as in "libsqlite3.so.0"'

manifest '[native.maths]\nlinux-x64 = "../libm.so"\n' '2:13: error[C335]: Expected a file of this package, as in "native/libtax.so"'
manifest '[native.maths]\nwindows = "a.dll"\n' '2:1: error[C335]: [native.<name>] has system, or linux-x64 and linux-arm64'
manifest '[native.maths]\n' '1:1: error[C335]: Write where the library is, as in system = "libsqlite3.so.0"'
manifest '[native.maths]\nsystem = "libm.so.6"\nlinux-x64 = "a.so"\n' "1:1: error[C335]: A library is of the system or of this package, so 'system' goes alone"

case $(uname -m) in aarch64) target=linux-arm64 other=linux-x64 ;; *) target=linux-x64 other=linux-arm64 ;; esac

# The package maths uses C, and the program has to allow it.
mkdir -p maths/src uses/src
printf '[package]\nname = "maths"\n' > maths/peak.toml
printf 'extern "maths" {\n  fn sqrt(x: f64) -> f64;\n}\nexport fn root(x: f64) -> f64 {\n  return sqrt(x);\n}\n' > maths/src/lib.peak
printf '[package]\nname = "uses"\n[dependencies]\nmaths = "path:../maths"\n' > uses/peak.toml
printf 'from "maths" import { root };\nconsole.log(root(9.0));\n' > uses/src/main.peak
check_case "a library without its file" 1 "maths/src/lib.peak:1:8: error[C352]: 'maths' is not in maths/peak.toml. Write [native.maths] with system = \"libmaths.so.0\", or with $target = \"native/libmaths.so\"" check maths/src/lib.peak
printf '[native.maths]\nsystem = "libm.so.6"\n' >> maths/peak.toml
check_case "a library of its own package" 0 "" check maths/src/lib.peak
check_case "a package that is not allowed" 1 "maths/src/lib.peak:1:8: error[C352]: The package 'maths' uses a library of C. Add it to 'allow' in [native] of uses/peak.toml" uses/src/main.peak
printf '[native]\nallow = ["maths"]\n' >> uses/peak.toml
check_case "a package that is allowed" 0 "3.0" uses/src/main.peak
sed -i 's/libm.so.6/libnone.so.9/' maths/peak.toml
printf 'console.log("started");\n' >> uses/src/main.peak
check_case "a library that is not in the system" 1 "maths/src/lib.peak:2:6: runtime error: Cannot use 'sqrt' of 'libnone.so.9': libnone.so.9: cannot open shared object file: No such file or directory" uses/src/main.peak

# A library of the package itself, which the executable carries.
mkdir -p maths/native
echo 'double sqrt(double x) { return x * 100; }' > maths/native/maths.c
cc -shared -fPIC -fno-builtin -o maths/native/libmaths.so maths/native/maths.c
own() {
    printf '[package]\nname = "maths"\n[native.maths]\n%s\n' "$1" > maths/peak.toml
}
own "$other = \"native/libmaths.so\""
check_case "a library for another system" 1 "maths/src/lib.peak:1:8: error[C352]: [native.maths] of maths/peak.toml has no library for $target" check uses/src/main.peak
own "$target = \"native/libnone.so\""
check_case "a library that is not in its package" 1 "maths/src/lib.peak:1:8: error[C352]: Cannot open 'native/libnone.so', which [native.maths] of maths/peak.toml names" check uses/src/main.peak
own "$target = \"native/libmaths.so\""
check_case "a library of the package" 0 "900.0" uses/src/main.peak
(cd maths/native && printf '[package]\nname = "near"\n[native.maths]\n%s\n' "$target = \"libmaths.so\"" > peak.toml
    printf 'extern "maths" { fn sqrt(x: f64) -> f64; }\nconsole.log(sqrt(2.0));\n' > near.peak
    [ "$("$cli" near.peak)" = 200.0 ]) || { echo "FAILED: a library in this folder" >&2; exit 1; }
"$cli" build uses/src/main.peak -o carried > out
rm maths/native/libmaths.so && mkdir -p elsewhere && mv carried elsewhere/
[ "$(elsewhere/carried | head -1)" = 900.0 ] || { echo "FAILED: the executable has no library" >&2; exit 1; }
echo "OK: the executable has the library"
