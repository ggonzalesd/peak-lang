import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "astro/config";

export default defineConfig({
  site: "https://ggonzalesd.github.io",
  base: "/peak-lang/",
  vite: {
    plugins: [tailwindcss()],
  },
});
