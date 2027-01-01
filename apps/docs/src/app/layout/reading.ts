import { messages } from "../../shared/i18n/messages";

function addCopyControl(pre: HTMLElement, copyLabel: string, copiedLabel: string, manualLabel: string) {
  if (pre.dataset.readingEnhanced === "true") return;
  pre.dataset.readingEnhanced = "true";

  const copy = document.createElement("button");
  copy.className = "copy-code";
  copy.type = "button";
  copy.setAttribute("aria-live", "polite");
  copy.textContent = copyLabel;
  copy.addEventListener("click", async () => {
    const source = pre.querySelector("code")?.textContent ?? "";
    try {
      await navigator.clipboard.writeText(source);
      copy.textContent = copiedLabel;
    } catch {
      copy.textContent = manualLabel;
    }
    window.setTimeout(() => { copy.textContent = copyLabel; }, 1800);
  });
  pre.prepend(copy);
}

function addTableLabels(table: HTMLTableElement) {
  if (table.dataset.readingEnhanced === "true") return;
  const headings = Array.from(table.tHead?.rows[0]?.cells ?? []).map(cell => cell.textContent?.trim() ?? "");
  if (!headings.length) return;
  for (const row of Array.from(table.tBodies).flatMap(body => Array.from(body.rows))) {
    Array.from(row.cells).forEach((cell, index) => {
      const heading = headings[index];
      if (heading) cell.dataset.label = heading;
    });
  }
  table.dataset.readingEnhanced = "true";
}

export function setupReading() {
  const lang = document.documentElement.lang === "es" ? "es" : "en";
  const ui = messages[lang];
  for (const pre of document.querySelectorAll<HTMLElement>("pre")) {
    addCopyControl(pre, ui.copy, ui.copied, ui.manual);
  }
  for (const table of document.querySelectorAll<HTMLTableElement>("article table")) {
    addTableLabels(table);
  }
}
