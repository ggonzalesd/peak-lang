vim.bo.commentstring = "// %s"
-- A new line inside `/** */` starts with ` * `.
vim.bo.comments = "sO:* -,mO:*  ,exO:*/,s1:/*,mb:*,ex:*/,://"
vim.opt_local.formatoptions:append("ro")
vim.bo.expandtab = true
vim.bo.shiftwidth = 2
vim.bo.softtabstop = 2
-- The colors of the grammar, if editors/build.sh built it.
pcall(vim.treesitter.start)
