import { getCollection, type CollectionEntry } from "astro:content";
import { categories, locales, primary, type Locale, type Section } from "../../../shared/i18n/locales";

export interface Article {
  slug: string;
  section: Section;
  entry: CollectionEntry<"docs">;
  fallback: boolean;
}

export async function catalog(lang: Locale): Promise<Article[]> {
  const files = new Map((await getCollection("docs")).map(entry => [entry.id, entry]));
  const articles: Article[] = [];
  for (const id of files.keys()) {
    const [language, group, ...parts] = id.split("/");
    const section = categories.find(name => name === group);
    const slug = [group, ...parts].join("/");
    if (!section || !parts.length || !locales.some(key => key === language)) {
      throw new Error("Expected <locale>/<section>/<slug> in " + id);
    }
    const original = files.get(primary + "/" + slug);
    if (!original) throw new Error("Missing English source for " + id);
    if (language !== primary) continue;
    const translation = files.get(lang + "/" + slug);
    articles.push({ slug, section, entry: translation ?? original, fallback: !translation });
  }
  return articles.sort((a, b) => a.entry.data.order - b.entry.data.order || a.slug.localeCompare(b.slug));
}
