vim.bo.commentstring = "// %s"
vim.bo.expandtab = true
vim.bo.shiftwidth = 2
vim.bo.softtabstop = 2
-- The colors of the grammar, if editors/build.sh built it.
pcall(vim.treesitter.start)
