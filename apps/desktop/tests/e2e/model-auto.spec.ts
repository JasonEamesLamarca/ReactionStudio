import { expect, test } from "@playwright/test";
import { calls, emit, menu, mockTauri, modelsStatus, openDemo, status } from "./mock";

const AUTO = { theme: "system", language: "en", advanced: true, models_dir: null, model_download: false, layout_presets: [], auto_transcribe: true, transcribe_model: "auto", projects_dir: null };

async function openSettings(page: import("@playwright/test").Page) {
  await page.goto("/");
  await menu(page, "options.preferences");
  return page.getByRole("dialog", { name: "Settings" });
}

test("Settings offers Automatic and saves it as the model", async ({ page }) => {
  await mockTauri(page);
  const dlg = await openSettings(page);
  const model = dlg.getByLabel("Transcription model");
  await expect(model).toHaveValue("base");
  await model.selectOption({ label: "Automatic (best for this computer)" });
  await expect.poll(async () => (await calls(page, "settings_set")).length).toBe(1);
  const [c] = await calls(page, "settings_set");
  expect(c.args).toMatchObject({ settings: { transcribe_model: "auto" } });
});

test("Settings names the recommended model, marks an estimate, and installs it", async ({ page }) => {
  await mockTauri(page);
  const dlg = await openSettings(page);
  const line = dlg.getByTestId("model-recommendation");
  await expect(line).toContainText("Recommended for this computer: base (4.1× real time), estimated");
  const install = line.getByRole("button", { name: "Install base" });
  await install.click();
  await expect.poll(async () => (await calls(page, "model_install")).length).toBe(1);
  expect((await calls(page, "model_install"))[0].args).toMatchObject({ name: "base" });
  await expect(install).toBeDisabled();
  // the job ends: the status is read again; the model is installed and measured now
  const before = (await calls(page, "models_status")).length;
  await page.evaluate((r) => ((window as unknown as { __responses: Record<string, unknown> }).__responses.models_status = r), modelsStatus(true));
  await emit(page, "job://done", { id: "job-4", outputs: [] });
  await expect.poll(async () => (await calls(page, "models_status")).length).toBeGreaterThan(before);
  await expect(line.getByRole("button", { name: "Install base" })).toHaveCount(0);
  await expect(line).toContainText("base (4.1× real time)");
  await expect(line).not.toContainText("estimated");
});

test("Measure starts a measurement job", async ({ page }) => {
  await mockTauri(page);
  const dlg = await openSettings(page);
  await dlg.getByTestId("model-recommendation").getByRole("button", { name: "Measure" }).click();
  await expect.poll(async () => (await calls(page, "models_measure")).length).toBe(1);
});

test("with nothing installed there is nothing to measure and the smallest model is offered", async ({ page }) => {
  const m = (name: string, rank: number) => ({ name, rank, installed: false, multilingual: true, size_bytes: 1, speed: null, measured: false, fits_memory: true, meets_target: false });
  await mockTauri(page, {
    models_status: { dir: "/m", measured_any: false, recommendation: { recommended: "tiny", reason: "", target_speed: 2, threads: 8, memory_available: null, models: [m("tiny", 1), m("base", 2), m("small", 3)] } },
  });
  const dlg = await openSettings(page);
  const line = dlg.getByTestId("model-recommendation");
  await expect(line).toContainText("Not measured on this computer yet");
  await expect(line.getByRole("button", { name: "Measure" })).toHaveCount(0);
  await expect(line.getByRole("button", { name: "Install tiny" })).toBeVisible();
});

test("with Automatic, stopping a recording transcribes with model auto", async ({ page }) => {
  await mockTauri(page, { settings_get: AUTO });
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_start")).length).toBe(1);
  await emit(page, "record://status", status({ elapsed_ms: 1000 }));
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect.poll(async () => (await calls(page, "transcribe_start")).length).toBe(1);
  expect((await calls(page, "transcribe_start"))[0].args).toMatchObject({ model: "auto" });
});
