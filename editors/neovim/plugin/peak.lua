-- The icons of the files, if nvim-web-devicons is installed. Neovim draws the letters
-- of a Nerd Font, so there is a fruit instead of the capybara.
vim.api.nvim_create_autocmd("VimEnter", {
  once = true,
  callback = function()
    local found, icons = pcall(require, "nvim-web-devicons")
    if not found then return end
    local function icon(name, code, color, cterm)
      return { icon = vim.fn.nr2char(code), color = color, cterm_color = cterm, name = name }
    end
    local test = icon("PeakTest", 0xf1042, "#3dae6b", "35")
    icons.set_icon({
      peak = icon("Peak", 0xf1042, "#ff5a36", "203"),
      ["test.peak"] = test,
      ["spec.peak"] = test,
      peakc = icon("PeakBytecode", 0xf01a7, "#4c7dff", "69"),
      ["peak.toml"] = icon("PeakConfig", 0xf0493, "#e8a317", "178"),
      ["peak.lock"] = icon("PeakLock", 0xf033e, "#8a90a0", "245"),
    })
  end,
})
