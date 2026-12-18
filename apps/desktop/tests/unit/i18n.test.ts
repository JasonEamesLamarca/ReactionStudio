import { describe, expect, test } from "vitest";
import { get } from "svelte/store";
import en from "../../src/lib/locales/en.json";
import es from "../../src/lib/locales/es.json";
import ca from "../../src/lib/locales/ca.json";
import fr from "../../src/lib/locales/fr.json";
import { LOCALES, locale, t, translate } from "../../src/lib/i18n";

const all: Record<string, Record<string, string>> = { en, es, ca, fr };

describe("locales", () => {
  test("the app offers exactly en, es, ca and fr", () => {
    expect([...LOCALES].sort()).toEqual(["ca", "en", "es", "fr"]);
  });

  test.each(["es", "ca", "fr"])("%s has the same keys as en", (l) => {
    expect(Object.keys(all[l]).sort()).toEqual(Object.keys(en).sort());
  });

  test.each(["en", "es", "ca", "fr"])("%s has no empty values", (l) => {
    const empty = Object.entries(all[l]).filter(([, v]) => typeof v !== "string" || v.trim() === "");
    expect(empty).toEqual([]);
  });

  test.each(["es", "ca", "fr"])("%s keeps every {placeholder} of en", (l) => {
    const ph = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort();
    for (const k of Object.keys(en)) expect([k, ph(all[l][k])]).toEqual([k, ph((en as Record<string, string>)[k])]);
  });
});

describe("translate", () => {
  test("fills placeholders", () => {
    expect(translate("en", "record.dropped", { n: 3 })).toBe("Dropped frames: 3");
  });
  test("falls back to English, then to the key", () => {
    expect(translate("ca", "no.such.key")).toBe("no.such.key");
  });
  test("the t store follows the locale", () => {
    locale.set("ca");
    expect(get(t)("projects.heading")).toBe("Projectes");
    locale.set("en");
    expect(get(t)("projects.heading")).toBe("Projects");
  });
});
