import type { Locale } from "./locales";

export const messages = {
  "en": {
    "description": "Peak documentation",
    "search": "Search",
    "theme": "Switch theme",
    "menu": "Menu",
    "copy": "Copy",
    "copied": "Copied",
    "manual": "Select text",
    "intro": "A small typed scripting language with errors you can see and tasks that run in parallel.",
    "start": "Get started",
    "examples": "Examples",
    "scene": "A capybara codes with friends in a hot spring.",
    "program": "Your first program",
    "errors": "Explicit errors",
    "parallel": "Parallel tasks",
    "read": "Read the guide",
    "outline": "On this page",
    "placeholder": "Search by title or topic",
    "empty": "No results. Try a shorter query.",
    "fallback": "This article is available in English.",
    "original": "View original"
  },
  "es": {
    "description": "Documentación de Peak",
    "search": "Buscar",
    "theme": "Cambiar tema",
    "menu": "Menú",
    "copy": "Copiar",
    "copied": "Copiado",
    "manual": "Copia manual",
    "intro": "Un lenguaje de scripting pequeño y tipado, con errores explícitos y tareas que se ejecutan en paralelo.",
    "start": "Empezar",
    "examples": "Ejemplos",
    "scene": "Una capibara programa en aguas termales con sus amigas.",
    "program": "Tu primer programa",
    "errors": "Errores explícitos",
    "parallel": "Tareas en paralelo",
    "read": "Leer la guía",
    "outline": "En esta página",
    "placeholder": "Buscar por título o tema",
    "empty": "Sin resultados. Prueba con otro término.",
    "fallback": "Este artículo todavía está en inglés.",
    "original": "Ver original"
  }
} satisfies Record<Locale, Record<string, string>>;
