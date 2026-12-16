import { derived, writable } from "svelte/store";
import en from "./locales/en.json";
import es from "./locales/es.json";
import ca from "./locales/ca.json";
import fr from "./locales/fr.json";

const tables: Record<string, Record<string, string>> = { en, es, ca, fr };
export const LOCALES = ["en", "es", "ca", "fr"] as const;
export const LANGUAGE_NAMES: Record<string, string> = { en: "English", es: "Español", ca: "Català", fr: "Français" };

export type Vars = Record<string, string | number>;

/** The text for `key` in `lang` with `{name}` placeholders filled; English, then the key, if missing. */
export function translate(lang: string, key: string, vars: Vars = {}): string {
  const s = tables[lang]?.[key] ?? tables.en[key] ?? key;
  return s.replace(/\{(\w+)\}/g, (m, k: string) => (k in vars ? String(vars[k]) : m));
}

export const locale = writable<string>("en");
export const t = derived(locale, (l) => (key: string, vars?: Vars) => translate(l, key, vars));
