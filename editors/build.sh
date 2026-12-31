#!/bin/sh
# Builds what the editors load: the grammar for Neovim, and the extension for Zed
# in build/zed. With --install it also links the extension in Zed.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
grammar=$root/editors/tree-sitter-peak
source=$root/editors/zed
extension=$root/build/zed
zed_data=${ZED_DATA:-${XDG_DATA_HOME:-$HOME/.local/share}/zed}

for tool in tree-sitter cargo rustup; do
    if ! command -v "$tool" > /dev/null; then
        echo "This needs $tool" >&2
        exit 1
    fi
done
if ! rustup target list --installed | grep -qx wasm32-wasip2; then
    echo "This needs: rustup target add wasm32-wasip2" >&2
    exit 1
fi

mkdir -p "$root/editors/neovim/parser" "$extension/grammars"
tree-sitter build -o "$root/editors/neovim/parser/peak.so" "$grammar"
# The first time it downloads the wasi-sdk.
tree-sitter build --wasm -o "$extension/grammars/peak.wasm" "$grammar"

CARGO_TARGET_DIR=$root/build/cargo-zed cargo build -q --release --locked \
    --target wasm32-wasip2 --manifest-path "$source/Cargo.toml"
cp "$root/build/cargo-zed/wasm32-wasip2/release/peak_zed.wasm" "$extension/extension.wasm"

rm -rf "$extension/languages" "$extension/src"
cp -R "$source/languages" "$source/src" "$source/Cargo.toml" "$source/Cargo.lock" "$extension/"
cp "$grammar/queries/highlights.scm" "$extension/languages/peak/highlights.scm"
commit=$(git -C "$root" rev-parse HEAD)
sed "s|@ROOT@|$root|; s|@REV@|$commit|" "$source/extension.toml" > "$extension/extension.toml"
sh "$root/editors/zed/icons.sh" "$root/design/svg" "$zed_data/extensions/installed" "$extension"
echo "Built $extension and editors/neovim/parser/peak.so"

if [ "${1:-}" = "--install" ]; then
    installed=$zed_data/extensions/installed
    if [ -e "$installed/peak" ] && [ ! -L "$installed/peak" ]; then
        echo "$installed/peak exists and is not a link" >&2
        exit 1
    fi
    mkdir -p "$installed"
    ln -sfn "$extension" "$installed/peak"
    echo "Linked in $installed"
fi
