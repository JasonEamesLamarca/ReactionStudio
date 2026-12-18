import { expect, test } from "@playwright/test";
import { calls, emit, mockTauri, openDemo, status } from "./mock";

const SID = "33333333-3333-4333-8333-333333333333";

async function recordAndStop(page: import("@playwright/test").Page) {
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_start")).length).toBe(1);
  await emit(page, "record://status", status({ elapsed_ms: 1000 }));
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_stop")).length).toBe(1);
}

test("stopping a recording starts its transcription (spec §11 default mode)", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await recordAndStop(page);
  await expect.poll(async () => (await calls(page, "transcribe_start")).length).toBe(1);
  const [c] = await calls(page, "transcribe_start");
  expect(c.args).toMatchObject({ session: SID, model: "base", language: "auto" });
});

test("with automatic transcription off, stopping does not transcribe", async ({ page }) => {
  await mockTauri(page, { settings_get: { theme: "system", language: "en", advanced: true, models_dir: null, model_download: false, layout_presets: [], auto_transcribe: false, transcribe_model: "base", projects_dir: null } });
  await openDemo(page);
  await recordAndStop(page);
  await page.waitForTimeout(300);
  expect((await calls(page, "transcribe_start")).length).toBe(0);
});

test("a missing model is explained with how to allow the download", async ({ page }) => {
  await mockTauri(page, { transcribe_start: { __error: { code: "model_missing", message: "the Whisper model 'base' is not installed" } } });
  await openDemo(page);
  await recordAndStop(page);
  await expect(page.getByRole("alert")).toContainText("Settings");
  await expect(page.getByRole("alert")).toContainText("download");
});
