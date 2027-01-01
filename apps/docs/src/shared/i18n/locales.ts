export const languages = { en: "English", es: "Español" } as const;
export type Locale = keyof typeof languages;
export const locales = Object.keys(languages) as Locale[];
export const primary: Locale = "en";

export function pathFor(lang: Locale, slug = "") {
  return [lang === primary ? "" : lang, slug].filter(Boolean).join("/");
}

export function url(lang: Locale, slug = "") {
  const path = pathFor(lang, slug);
  return import.meta.env.BASE_URL + (path ? path + "/" : "");
}

export const sections = {
  guide: ["Guide", "Guía"],
  reference: ["Reference", "Referencia"],
  examples: ["Examples", "Ejemplos"],
} as const;

export type Section = keyof typeof sections;
export const categories = Object.keys(sections) as Section[];
export function label(section: Section, lang: Locale) {
  return sections[section][lang === "es" ? 1 : 0];
}
