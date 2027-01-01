#!/bin/sh
# Opens a program in Neovim, without the configuration of the user, and waits
# for what `peak lsp` gives.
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
  if vim.uv.fs_stat(vim.env.PEAK_ROOT .. "/editors/neovim/parser/peak.so") then
    assert(vim.treesitter.highlighter.active[vim.api.nvim_get_current_buf()], "no grammar")
    local captures = vim.treesitter.get_captures_at_pos(0, 0, 0)
    assert(#captures == 1 and captures[1].capture == "keyword", vim.inspect(captures))
  end
  assert(ready, "no errors: " .. vim.inspect(vim.diagnostic.get(0)))
  local found = vim.diagnostic.get(0)[1]
  assert(found.lnum == 0 and found.col == 15 and found.code == "C001", vim.inspect(found))
  vim.lsp.buf.format({ timeout_ms = 5000 })
  assert(vim.api.nvim_buf_get_lines(0, 1, 2, true)[1] == "let c = 1;", "no format")
  vim.api.nvim_buf_set_lines(0, 0, 1, true, { "let a = 2;" })
  local errors = { severity = vim.diagnostic.severity.ERROR }
  assert(vim.wait(10000, function() return #vim.diagnostic.get(0, errors) == 0 end, 20), "the error stays")
  vim.api.nvim_buf_set_lines(0, 2, 2, true, { "let d = a + c;" })
  vim.api.nvim_win_set_cursor(0, { 3, 8 })
  local function painted()
    local found = vim.inspect_pos(0, 0, 0).semantic_tokens
    return found[1] and found[1].opts.hl_group_link ~= nil
  end
  assert(vim.wait(10000, painted, 20), "no colors")
  local function ask(method)
    local params = vim.lsp.util.make_position_params(0, "utf-8")
    params.newName = "total"
    return vim.lsp.buf_request_sync(0, "textDocument/" .. method, params, 5000)[1].result
  end
  assert(ask("hover").contents.value:find("let a: int", 1, true), "no type")
  vim.lsp.util.apply_workspace_edit(ask("rename"), "utf-8")
  assert(vim.api.nvim_buf_get_lines(0, 2, 3, true)[1] == "let d = total + c;", "no rename")
  vim.o.virtualedit = "onemore"
  vim.api.nvim_buf_set_lines(0, 3, 3, true, { 'let e = "a".', "let f = int.parse(" })
  vim.api.nvim_win_set_cursor(0, { 4, 12 })
  local offers = ask("completion")
  local function offered(item) return item.label == "trim" end
  assert(vim.iter(offers):any(offered), "no completion: " .. vim.inspect(offers))
  vim.api.nvim_buf_set_lines(0, 3, 4, true, { 'let e = "a";' })
  vim.api.nvim_win_set_cursor(0, { 5, 18 })
  assert(ask("signatureHelp").signatures[1].label:find("parse(string)", 1, true), "no parameters")
  vim.api.nvim_win_set_cursor(0, { 3, 8 })
  vim.api.nvim_buf_set_lines(0, 0, 0, true, { "/** @deprecated No. */", "let old = 1;", "let b = old;" })
  local function deprecated(found) return found.code == "W001" end
  assert(vim.wait(10000, function() return vim.iter(vim.diagnostic.get(0)):any(deprecated) end, 20), "no warning")
  vim.api.nvim_win_set_cursor(0, { 3, 9 })
  assert(ask("hover").contents.value:find("@deprecated** — No.", 1, true), "no documentation")
  vim.api.nvim_buf_set_lines(0, 0, 3, true, {})
  vim.api.nvim_win_set_cursor(0, { 3, 8 })
  vim.lsp.buf.definition()
  assert(vim.wait(5000, function() return vim.api.nvim_win_get_cursor(0)[1] == 1 end, 20), "no definition")
end
local good, problem = pcall(check)
if not good then
  io.stderr:write("FAILED: Neovim: " .. problem .. "\n")
  vim.cmd("cquit 1")
end
vim.cmd("qall!")
LUA
PEAK_ROOT="$root" PATH="$root/build:$PATH" XDG_STATE_HOME="$work" XDG_CACHE_HOME="$work" timeout 60 nvim --headless --clean \
    --cmd "set runtimepath+=$root/editors/neovim" \
    -c "lua vim.lsp.enable('peak')" -c "edit $work/main.peak" -c "luafile $work/test.lua"
echo "OK: Neovim"
