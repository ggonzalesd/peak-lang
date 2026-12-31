#!/bin/sh
# Opens a program in Neovim, without the configuration of the user, and waits
# for the errors and the format of `peak lsp`.
set -eu

if ! command -v nvim > /dev/null; then
    echo "SKIPPED: Neovim is not installed"
    exit 0
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf 'let a = "ñ" + b;\nlet  c = 1;\n' > "$work/main.peak"
cat > "$work/test.lua" <<'LUA'
local function check()
  assert(vim.bo.filetype == "peak", "no filetype")
  local ready = vim.wait(10000, function() return #vim.diagnostic.get(0) == 1 end, 20)
  assert(ready, "no errors: " .. vim.inspect(vim.diagnostic.get(0)))
  local found = vim.diagnostic.get(0)[1]
  assert(found.lnum == 0 and found.col == 15 and found.code == "C001", vim.inspect(found))
  vim.lsp.buf.format({ timeout_ms = 5000 })
  assert(vim.api.nvim_buf_get_lines(0, 1, 2, true)[1] == "let c = 1;", "no format")
  vim.api.nvim_buf_set_lines(0, 0, 1, true, { "let a = 2;" })
  assert(vim.wait(10000, function() return #vim.diagnostic.get(0) == 0 end, 20), "the error stays")
end
local good, problem = pcall(check)
if not good then
  io.stderr:write("FAILED: Neovim: " .. problem .. "\n")
  vim.cmd("cquit 1")
end
vim.cmd("qall!")
LUA
PATH="$root/build:$PATH" XDG_STATE_HOME="$work" XDG_CACHE_HOME="$work" timeout 60 nvim --headless --clean \
    --cmd "set runtimepath+=$root/editors/neovim" \
    -c "lua vim.lsp.enable('peak')" -c "edit $work/main.peak" -c "luafile $work/test.lua"
echo "OK: Neovim"
