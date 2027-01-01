import mdx from "@astrojs/mdx";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "astro/config";

export default defineConfig({
  integrations: [mdx()],
  markdown: { shikiConfig: { theme: "github-dark" } },
  site: "https://ggonzalesd.github.io",
  base: "/peak-lang/",
  vite: {
    plugins: [tailwindcss()],
  },
});
