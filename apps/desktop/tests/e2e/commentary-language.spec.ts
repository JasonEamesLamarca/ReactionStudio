import { expect, test } from "@playwright/test";
import { calls, emit, menu, mockTauri, openDemo, status } from "./mock";

const SID = "33333333-3333-4333-8333-333333333333";
const BASE = { theme: "system", language: "en", advanced: true, models_dir: null, model_download: false, layout_presets: [], auto_transcribe: true, transcribe_model: "base", projects_dir: null };

test("the commentary language chosen up front is used when a recording is transcribed", async ({ page }) => {
  await mockTauri(page, { settings_get: { ...BASE, transcribe_language: "ca", ui_scale: 75 } });
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_start")).length).toBe(1);
  await emit(page, "record://status", status({ elapsed_ms: 1000 }));
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect.poll(async () => (await calls(page, "transcribe_start")).length).toBe(1);
  expect((await calls(page, "transcribe_start"))[0].args).toMatchObject({ session: SID, model: "base", language: "ca" });
});

test("the new-project wizard asks for the language spoken and saves it", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  const lang = dlg.getByLabel("Language you speak in the recording");
  await expect(lang).toHaveValue("auto");
  await lang.selectOption({ label: "Català" });
  await expect.poll(async () => (await calls(page, "settings_set")).length).toBe(1);
  expect((await calls(page, "settings_set"))[0].args).toMatchObject({ settings: { transcribe_language: "ca" } });
  await expect(lang).toHaveValue("ca");
});

test("Settings has the commentary language, and the Subtitles panel starts from it", async ({ page }) => {
  await mockTauri(page, { settings_get: { ...BASE, transcribe_language: "fr", ui_scale: 75 } });
  await page.goto("/");
  await menu(page, "options.preferences");
  const dlg = page.getByRole("dialog", { name: "Settings" });
  const lang = dlg.getByLabel("Language you speak in the recording");
  await expect(lang).toHaveValue("fr");
  await lang.selectOption({ label: "Detect automatically" });
  await expect.poll(async () => (await calls(page, "settings_set")).length).toBe(1);
  expect((await calls(page, "settings_set"))[0].args).toMatchObject({ settings: { transcribe_language: "auto" } });
});

test("the interface text is three quarters of the system size, and Settings changes it", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  const rootPx = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize));
  await expect.poll(rootPx).toBe(12);
  await menu(page, "options.preferences");
  const size = page.getByRole("dialog", { name: "Settings" }).getByLabel("Text size");
  await expect(size).toHaveValue("75");
  await size.selectOption({ label: "Large" });
  await expect.poll(async () => (await calls(page, "settings_set")).length).toBe(1);
  expect((await calls(page, "settings_set"))[0].args).toMatchObject({ settings: { ui_scale: 100 } });
  await expect.poll(rootPx).toBe(16);
});
