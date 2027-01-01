import type { Locale } from "../../../shared/i18n/locales";
import { messages } from "../../../shared/i18n/messages";

export function guideTopics(lang: Locale) {
  const ui = messages[lang];
  return [
    { title: ui.begin, pages: ["install", "first-program"] },
    { title: ui.basics, pages: ["bindings", "functions", "control-flow", "strings", "lists"] },
    { title: ui.data, pages: ["ownership", "records", "matching", "options", "errors"] },
    { title: ui.projects, pages: ["modules", "testing"] },
    { title: ui.concurrency, pages: ["tasks", "parallel"] },
  ];
}
