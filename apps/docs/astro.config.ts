import mdx from "@astrojs/mdx";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "astro/config";

import peak from "./peak.tmLanguage.json";

export default defineConfig({
  integrations: [mdx()],
  markdown: { shikiConfig: { theme: "github-dark", langs: [peak] } },
  site: "https://ggonzalesd.github.io",
  base: "/peak-lang/",
  vite: {
    plugins: [tailwindcss()],
  },
});
