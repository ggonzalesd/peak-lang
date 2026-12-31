# Checks the packages from GitHub with repositories of this computer. It never
# uses the network or the git settings of the user.
set -eu
export NO_COLOR=1
cli=${PEAK:-./build/peak}
mkdir -p .tmp
work=$(mktemp -d .tmp/github.XXXXXX)
trap 'rm -rf "$work"' EXIT
cli=$(realpath "$cli")
work=$(realpath "$work")
cd "$work"
export HOME="$work/home" XDG_CACHE_HOME="$work/cache"
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$work/gitconfig" GIT_ALLOW_PROTOCOL=file
export GIT_AUTHOR_DATE='2026-01-01T00:00:00Z' GIT_COMMITTER_DATE='2026-01-01T00:00:00Z'
cat > gitconfig <<E
[user]
  name = Test
  email = test@example.com
[init]
  defaultBranch = main
[core]
  autocrlf = true
[url "file://$work/remote/"]
  insteadOf = https://github.com/
E

ok() { echo "OK: $1"; }
bad() {
    echo "FAILED: $1" >&2
    cat out >&2
    exit 1
}

# Compares the status and the last lines of both outputs.
check_case() {
    name=$1 expected_status=$2 expected=$3
    shift 3
    status=0
    "$cli" "$@" > out 2>&1 || status=$?
    lines=$(printf '%s\n' "$expected" | wc -l)
    if [ "$status" != "$expected_status" ] || [ "$(grep -v '^[0-9]* | \|^  *| \|^fatal: \|^$' out | tail -n "$lines")" != "$expected" ]; then
        echo "  expected status $expected_status and got $status. Expected:" >&2
        echo "$expected" >&2
        bad "$name"
    fi
    ok "$name"
}

# Publishes a version of a package: user/name, version, text and dependencies.
publish() {
    repository=remote/$1.git
    mkdir -p "$repository/src"
    [ -d "$repository/.git" ] || git init -q "$repository"
    printf '[package]\nname = "%s"\nversion = "%s"\n%b' "${1#*/}" "$2" "${4-}" > "$repository/peak.toml"
    printf '%b' "$3" > "$repository/src/lib.peak"
    git -C "$repository" -c core.autocrlf=false add -A 2> /dev/null
    git -C "$repository" commit -qm "$2"
    git -C "$repository" tag "v$2"
}

publish ana/text 1.0.0 'export fn up(text: string) -> string { return "1:" + text; }\r\n'
printf '* text eol=crlf\n*.peak filter=lost ident\n' > remote/ana/text.git/.gitattributes
publish ana/text 1.2.0 'export fn up(text: string) -> string { return "1.2:" + text; }\n// $Id$\n'
publish ana/text 1.10.0 'export fn up(text: string) -> string { return "1.10:" + text; }\n'
publish ana/text 2.0.0-beta 'export fn up(text: string) -> string { return "beta:" + text; }\n'
git -C remote/ana/text.git tag vnext
publish ana/router 3.4.0 'from "text" import { up };\nexport fn route(path: string) -> string { return "route " + up(path); }\n' \
    '\n[dependencies]\ntext = "github:ana/text@1.0.0"\n'

mkdir app && cd app
"$cli" init . > out
printf '# My app\n[package]\nname = "app" # yes' > peak.toml
check_case "nothing to install" 0 "0 packages ready" install
[ ! -e peak.lock ] || bad "peak.lock without packages"
check_case "add the latest version" 0 'Downloaded github:ana/text@1.10.0
Added text = "github:ana/text@1.10.0"' add github:ana/text
check_case "add a version with its packages" 0 'Downloaded github:ana/router@3.4.0
Downloaded github:ana/text@1.0.0
Added router = "github:ana/router@3.4.0"' add github:ana/router@3.4.0
check_case "add with another name" 0 'Added beta = "github:ana/text@2.0.0-beta"' add github:ana/text@2.0.0-beta --as beta
check_case "add again" 0 'Already there: text = "github:ana/text@1.10.0"' add github:ana/text
cat > expected <<'E'
# My app
[package]
name = "app" # yes

[dependencies]
text = "github:ana/text@1.10.0"
router = "github:ana/router@3.4.0"
beta = "github:ana/text@2.0.0-beta"
E
cmp peak.toml expected || bad "peak.toml after add"
[ "$(grep -c '^\["github:' peak.lock)" = 4 ] || bad "peak.lock after add"
ok "peak.toml and peak.lock"

cat > src/main.peak <<'E'
from "std/console" import { console };
from "text" import { up };
from "beta" import { up as next };
from "router" import { route };
console.log("{up("a")} {next("b")} {route("/")}")!;
E
text="1.10:a beta:b route 1:/"
check_case "two versions of a package" 0 "$text" run

# The hash is the one that anybody can calculate.
sha=$(sed -n '/text@1.0.0/,/sha256/s/^sha256 = "\(.*\)"/\1/p' peak.lock)
stored=$XDG_CACHE_HOME/peak/github/ana/text@1.0.0/$sha
[ "$(cd "$stored" && find . -type f -printf '%P\0' | LC_ALL=C sort -z | xargs -0 sha256sum -z | sha256sum | cut -d' ' -f1)" = "$sha" ] || bad "sha256"
[ "$(git -C ../remote/ana/text.git rev-parse v1.0.0)" = "$(sed -n '/text@1.0.0/,/commit/s/^commit = "\(.*\)"/\1/p' peak.lock)" ] || bad "commit"
ok "sha256 and commit"
printf 'export fn up(text: string) -> string { return "1:" + text; }\r\n' | cmp - "$stored/src/lib.peak" || bad "bytes of the files"
[ ! -e "$stored/.git" ] || bad ".git in the cache"
ok "same bytes with other settings of git"
[ -z "$(find "$XDG_CACHE_HOME" -name 'download.*')" ] || bad "temporary folders"

check_case "install without changes" 0 "4 packages ready" install --ci
echo x >> "$stored/src/lib.peak"
check_case "repair the cache" 0 'Downloaded github:ana/text@1.0.0
4 packages ready' install
check_case "run after the repair" 0 "$text" run
check_case "version that does not exist" 1 "peak: error[C334]: github:ana/text@9.0.0: Cannot download the tag v9.0.0 of https://github.com/ana/text.git" add github:ana/text@9.0.0 --as nine
cmp -s peak.toml expected || bad "peak.toml after an error"
ok "peak.toml after an error"
check_case "repository that does not exist" 1 "peak: error[C334]: Cannot read the versions of https://github.com/ana/none.git" add github:ana/none
check_case "name that exists" 1 "peak.toml:6:1: error[C334]: 'text' already exists. Choose another name with --as" add github:ana/text@1.0.0
check_case "name of a path" 1 'peak: error[C334]: Expected a version, as in "github:ana/router@3.4.0"' add github:../text

# Two texts of the same package, one of them only in the lock.
rm -rf "$XDG_CACHE_HOME"
check_case "run without the packages" 1 "peak.toml:6:8: error[C334]: 'github:ana/text@1.10.0' is not downloaded. Run 'peak install'
peak.toml:7:10: error[C334]: 'github:ana/router@3.4.0' is not downloaded. Run 'peak install'
peak.toml:8:8: error[C334]: 'github:ana/text@2.0.0-beta' is not downloaded. Run 'peak install'
3 errors" run
check_case "install in another computer" 0 "4 packages ready" install --ci
check_case "vendor" 0 "4 packages in vendor" vendor
rm -rf "$XDG_CACHE_HOME"
check_case "run with vendor" 0 "$text" run
mv ../remote ../offline
check_case "install with vendor and no network" 0 "4 packages ready" install
mv ../offline ../remote
check_case "tests skip vendor" 1 "No tests found" test
printf '\n' >> vendor/github/ana/text@1.0.0/src/lib.peak
check_case "vendor with changes" 1 "vendor/github/ana/text@1.0.0: error[C334]: Its content does not have the sha256 of peak.lock" install
check_case "vendor again with changes" 1 "vendor/github/ana/text@1.0.0: error[C334]: This package has changes. Delete the folder to copy it again" vendor
rm -rf vendor

# Update keeps the comments and the packages of others.
sed -i 's/text@1.10.0"/text@1.2.0" # pinned/' peak.toml
check_case "peak.lock is old" 1 "peak.toml:6:8: error[C334]: github:ana/text@1.2.0: It is not in peak.lock. Run 'peak install' and save the file" install --ci
check_case "run with an old peak.lock" 1 "peak.toml:6:8: error[C334]: 'github:ana/text@1.2.0' is not in peak.lock. Run 'peak install'" run
check_case "update" 0 "text 1.2.0 -> 1.10.0 (peak.toml)" update text
grep -q '^text = "github:ana/text@1.10.0" # pinned$' peak.toml || bad "peak.toml after update"
check_case "nothing to update" 0 "Everything has its latest version" update
publish_from() { (cd .. && publish "$@"); }
publish_from ana/router 4.0.0 'export fn route(path: string) -> string { return "new " + path; }\n'
check_case "update to another major version" 0 "router 3.4.0 -> 4.0.0, which can break programs (peak.toml)
Downloaded github:ana/router@4.0.0" update
! grep -q 'text@1.0.0' peak.lock || bad "a package that nobody uses in peak.lock"
check_case "update an unknown name" 1 "peak.toml: error[C333]: No package has the dependency 'nope'" update nope

# A tag that changes is an error, also with the same content.
rm -rf "$XDG_CACHE_HOME"
git -C ../remote/ana/router.git commit -q --amend --allow-empty -m other
git -C ../remote/ana/router.git tag -f v4.0.0 > /dev/null
status=0
"$cli" install > out 2>&1 || status=$?
[ "$status" = 1 ] && grep -q 'github:ana/router@4.0.0: Its tag changed after peak.lock' out || bad "tag that changed"
ok "tag that changed"
sed -i '/router@4/,/sha256/s/^commit = .*/commit = "'"$(git -C ../remote/ana/router.git rev-parse v4.0.0)"'"/; /router@4/,/sha256/s/^sha256 = "./sha256 = "0/' peak.lock
sed -i '/router@4/,/sha256/s/^sha256 = "0/sha256 = "1/' peak.lock
"$cli" install > out 2>&1 && bad "content that changed"
grep -q 'router@4.0.0: Its content does not have the sha256' out || bad "content that changed"
ok "content that changed"
cd ..

# What a package cannot have.
mkdir other && cd other
"$cli" init > out
publish_from eva/links 1.0.0 'export let a = 1;\n'
ln -s /etc/passwd ../remote/eva/links.git/secret
publish_from eva/links 1.0.1 'export let a = 1;\n'
check_case "package with a link" 1 "peak: error[C334]: github:eva/links@1.0.1: A package only has files and folders, and 'secret' is a link" add github:eva/links
publish_from eva/number 1.0.0 'export let a = 1;\n'
git -C ../remote/eva/number.git tag v2.0.0
check_case "version of another tag" 1 "peak: error[C334]: github:eva/number@2.0.0: Its peak.toml says version 1.0.0 and not 2.0.0" add github:eva/number
publish_from eva/out 1.0.0 'from "x" import { a };\n' '\n[dependencies]\nx = "path:../../../../../../other"\n'
"$cli" add github:eva/out > out 2>&1 && bad "path outside a package"
grep -q "is outside the package" out || bad "path outside a package"
ok "path outside a package"
publish_from eva/member 1.0.0 'from "x" import { a };\n' '\n[dependencies]\nother = "workspace:"\n'
"$cli" add github:eva/member > out 2>&1 && bad "workspace outside a package"
grep -q "This package is not a member of a workspace" out || bad "workspace outside a package"
ok "workspace outside a package"
[ ! -e peak.lock ] || bad "peak.lock after errors"
[ -z "$(find "$XDG_CACHE_HOME" -name 'download.*')" ] || bad "temporary folders after errors"
ok "nothing left after errors"
cd ..

# A workspace has one peak.lock, and its catalog can use GitHub.
"$cli" init shop/apps/api > out
"$cli" init --lib shop/packages/users > out
printf '[workspace]\nmembers = ["apps/*", "packages/*"]\n\n[catalog]\ntext = "github:ana/text@1.0.0"\n' > shop/peak.toml
printf 'from "std/console" import { console };\nfrom "text" import { up };\nfrom "users" import { greet };\nconsole.log(up(greet("Eva")))!;\n' > shop/apps/api/src/main.peak
cd shop/apps/api
check_case "add a member" 0 'Added users = "workspace:users"' add workspace:users
check_case "add from the catalog" 0 'Added text = "catalog:"' add catalog: --as text
check_case "add from an empty catalog" 1 "peak: error[C334]: 'none' is not in [catalog] of ../../peak.toml" add catalog: --as none
check_case "run a member" 0 "1:Hello, Eva" run
[ -e ../../peak.lock ] && [ ! -e peak.lock ] || bad "peak.lock of the workspace"
check_case "update the catalog" 0 "text 1.0.0 -> 1.10.0 (../../peak.toml)
Downloaded github:ana/text@1.10.0" update
check_case "run after the update" 0 "1.10:Hello, Eva" run
cd ../..
check_case "add without a package" 1 "peak.toml: error[C333]: There is no [package] here. Go to the folder of the one that needs it" add github:ana/text
check_case "vendor of a workspace" 0 "1 package in vendor" vendor
mkdir -p vendor/github/ana/old@1.0.0
check_case "unused package in vendor" 0 "Nothing uses vendor/github/ana/old@1.0.0. You can delete it" vendor
rm -rf "$XDG_CACHE_HOME"
check_case "a workspace with vendor" 0 "1.10:Hello, Eva" run api

lock() {
    printf '%b' "$1" > peak.lock
    check_case "peak.lock: $2" 1 "peak.lock:$2" install
}
lock 'x = "a"\n' '1:1: error[C335]: Expected a package between brackets'
lock '["github:../a@1.0.0"]\n' '1:2: error[C335]: Expected "github:user/name@version"'
lock '["github:a/b@1.0.0"]\n' '1:1: error[C335]: A package has one commit and one sha256'
lock '["github:a/b@1.0.0"]\ncommit = "../../x"\n' '2:10: error[C335]: This is not a hash'
