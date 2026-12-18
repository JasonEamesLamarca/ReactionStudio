// The audio mixer (spec §9: "separate original, commentary and mixed audio level controls"; owner,
// 2026-12-17: easy by default, full control when wanted).
import { expect, test, type Page } from "@playwright/test";
import { baseResponses, calls, mockTauri, openDemo, project } from "./mock";

type Mix = typeof project.export.mix;
const lastMix = async (page: Page) => ((await calls(page, "project_settings_set")).at(-1)?.args.export as { mix: Mix } | undefined)?.mix;

async function openMixer(page: Page) {
  await openDemo(page);
  await page.getByRole("tab", { name: "Audio mix" }).click();
  await expect(page.getByRole("region", { name: "Audio mix" })).toBeVisible();
}

test("the mixer shows the project's levels", async ({ page }) => {
  await mockTauri(page);
  await openMixer(page);
  await expect(page.getByLabel("Original video level")).toHaveValue("-6");
  await expect(page.getByLabel("Your voice level")).toHaveValue("0");
  await expect(page.getByLabel("Lower the original while you speak")).toHaveValue("18");
});

test("moving a level saves it and keeps the rest of the mix", async ({ page }) => {
  await mockTauri(page);
  await openMixer(page);
  await page.getByLabel("Original video level").fill("-12");
  await expect.poll(async () => (await lastMix(page))?.original_gain_db).toBe(-12);
  const m = (await lastMix(page)) as Mix;
  expect(m.duck).toEqual(project.export.mix.duck);
  expect(m.loudness).toEqual(project.export.mix.loudness);
  expect(m.vad).toEqual(project.export.mix.vad);
});

test("ducking 0 turns it off and says so", async ({ page }) => {
  // the mock answers with a fixed project: here, the one saved with ducking off
  const off = { ...project, export: { ...project.export, mix: { ...project.export.mix, duck: { ...project.export.mix.duck, attenuation_db: 0 } } } };
  await mockTauri(page, { project_settings_set: off });
  await openMixer(page);
  await page.getByLabel("Lower the original while you speak").fill("0");
  await expect.poll(async () => (await lastMix(page))?.duck.attenuation_db).toBe(0);
  await expect(page.getByRole("region", { name: "Audio mix" })).toContainText("Off");
});

test("Reset to defaults restores the recommended mix", async ({ page }) => {
  const louder = { ...project, export: { ...project.export, mix: { ...project.export.mix, original_gain_db: 0, duck: { attenuation_db: 3, attack_ms: 50, release_ms: 100 } } } };
  await mockTauri(page, { project_open: louder });
  await openMixer(page);
  await page.getByRole("button", { name: "Reset to defaults" }).click();
  await expect.poll(async () => await lastMix(page)).toEqual({
    duck: { attenuation_db: 18, attack_ms: 120, release_ms: 600 },
    vad: project.export.mix.vad,
    loudness: { lufs: -16, true_peak_dbtp: -1 },
    commentary_gain_db: 0,
    original_gain_db: -6,
  });
});

test("timing and loudness are in advanced mode only", async ({ page }) => {
  const simple = { ...(baseResponses.settings_get as object), advanced: false };
  await mockTauri(page, { settings_get: simple });
  await openMixer(page);
  await expect(page.getByLabel("Loudness target")).toHaveCount(0);
  await expect(page.getByLabel("Fade down")).toHaveCount(0);
});

test("advanced mode sets the loudness target and the fades", async ({ page }) => {
  await mockTauri(page);
  await openMixer(page);
  await page.getByLabel("Loudness target").fill("-14");
  await expect.poll(async () => (await lastMix(page))?.loudness.lufs).toBe(-14);
  await page.getByLabel("Peak ceiling").fill("-2");
  await expect.poll(async () => (await lastMix(page))?.loudness.true_peak_dbtp).toBe(-2);
  await page.getByLabel("Fade down").fill("200");
  await expect.poll(async () => (await lastMix(page))?.duck.attack_ms).toBe(200);
  await page.getByLabel("Fade up").fill("1000");
  await expect.poll(async () => (await lastMix(page))?.duck.release_ms).toBe(1000);
});

test("a refused value shows the error and the panel keeps the saved mix", async ({ page }) => {
  await mockTauri(page, { project_settings_set: { __error: { code: "invalid", message: "original level -70 dB is outside -60…12 dB" } } });
  await openMixer(page);
  await page.getByLabel("Original video level").fill("-12");
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByLabel("Original video level")).toHaveValue("-6");
});
