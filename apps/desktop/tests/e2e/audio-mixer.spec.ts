// The audio mixer (spec §9: "separate original, commentary and mixed audio level controls"; owner,
// 2026-12-17: easy by default, full control when wanted).
import { expect, test, type Page } from "@playwright/test";
import { baseResponses, calls, hold, mixPreview, mockTauri, openDemo, project, openPanel, release } from "./mock";

type Mix = typeof project.export.mix;
const lastMix = async (page: Page) => ((await calls(page, "project_settings_set")).at(-1)?.args.export as { mix: Mix } | undefined)?.mix;

async function openMixer(page: Page) {
  await openDemo(page);
  await openPanel(page, "Audio mix");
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
    voice: project.export.mix.voice,
  });
});

test("the mix loudness is in easy mode; fades, EQ and the noise amount in advanced mode only", async ({ page }) => {
  // spec §9: separate original, commentary and mixed level controls
  const simple = { ...(baseResponses.settings_get as object), advanced: false };
  await mockTauri(page, { settings_get: simple });
  await openMixer(page);
  await expect(page.getByLabel("Loudness target")).toBeVisible();
  await expect(page.getByLabel("Fade down")).toHaveCount(0);
  await expect(page.getByLabel("Presence")).toHaveCount(0);
  await expect(page.getByLabel("Noise reduction amount")).toHaveCount(0);
  await expect(page.getByLabel("Reduce background noise")).toBeVisible();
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

// ---------------------------------------------------------------- Plan 5: voice processing and Listen

const region = (page: Page) => page.getByRole("region", { name: "Audio mix" });

test("the voice switches save the voice settings", async ({ page }) => {
  await mockTauri(page);
  await openMixer(page);
  for (const label of ["Clean up my voice", "Remove echo of the video", "Reduce background noise", "Even out my level"]) {
    await expect(page.getByLabel(label)).toBeChecked();
  }
  // the mock answers with the stored project, so the box shows the stored value again: check what was saved
  await page.getByLabel("Reduce background noise").click();
  await expect.poll(async () => (await lastMix(page))?.voice.noise_reduction).toBe(false);
  const m = (await lastMix(page)) as Mix;
  expect({ ...m.voice, noise_reduction: true }).toEqual(project.export.mix.voice);
  await page.getByLabel("Even out my level").click();
  await expect.poll(async () => {
    const v = (await lastMix(page))?.voice;
    return v && [v.agc, v.compressor];
  }).toEqual([false, false]);
});

test("advanced mode sets the EQ and the noise reduction amount", async ({ page }) => {
  await mockTauri(page);
  await openMixer(page);
  await page.getByLabel("Presence").fill("4");
  await expect.poll(async () => (await lastMix(page))?.voice.eq.presence_db).toBe(4);
  await page.getByLabel("Noise reduction amount").fill("18");
  await expect.poll(async () => (await lastMix(page))?.voice.noise_reduction_db).toBe(18);
});

test("Listen plays a part of the latest session from the chosen time", async ({ page }) => {
  await mockTauri(page);
  await openMixer(page);
  const listen = region(page).getByRole("group", { name: "Listen" });
  await listen.getByLabel("Listen from").fill("12");
  await listen.getByRole("button", { name: "Mix", exact: true }).click();
  await expect.poll(async () => (await calls(page, "mix_preview")).at(-1)?.args).toEqual({ session: project.sessions[0], atMs: 12000, part: "Mixed" });
  await expect(listen.getByRole("meter", { name: "Mix" })).toBeVisible();
  await listen.getByRole("button", { name: "Voice only" }).click();
  await expect.poll(async () => (await calls(page, "mix_preview")).at(-1)?.args.part).toBe("Commentary");
  await listen.getByRole("button", { name: "Original only" }).click();
  await expect.poll(async () => (await calls(page, "mix_preview")).at(-1)?.args.part).toBe("Original");
  await listen.getByRole("button", { name: "Stop" }).click();
  await expect.poll(async () => (await calls(page, "mix_preview_stop")).length).toBe(1);
});

test("changing the mix while listening plays it again from the same point", async ({ page }) => {
  await mockTauri(page);
  await openMixer(page);
  const listen = region(page).getByRole("group", { name: "Listen" });
  await listen.getByLabel("Listen from").fill("5");
  await listen.getByRole("button", { name: "Mix", exact: true }).click();
  await expect.poll(async () => (await calls(page, "mix_preview")).length).toBe(1);
  await page.getByLabel("Original video level").fill("-12");
  await expect.poll(async () => (await calls(page, "mix_preview")).length).toBe(2);
  expect((await calls(page, "mix_preview")).at(-1)?.args).toEqual({ session: project.sessions[0], atMs: 5000, part: "Mixed" });
});

test("echo that stays in the voice brings the headphones advice", async ({ page }) => {
  await mockTauri(page, { mix_preview: { ...mixPreview, needs_headphones: true } });
  await openMixer(page);
  await expect(region(page).getByText("Headphones fix this")).toHaveCount(0);
  await region(page).getByRole("group", { name: "Listen" }).getByRole("button", { name: "Mix", exact: true }).click();
  await expect(region(page).getByText("Headphones fix this")).toBeVisible();
});

test("a refused Listen shows why", async ({ page }) => {
  await mockTauri(page, { mix_preview: { __error: { code: "busy", message: "stop the recording first" } } });
  await openMixer(page);
  await region(page).getByRole("group", { name: "Listen" }).getByRole("button", { name: "Mix", exact: true }).click();
  await expect(page.getByRole("alert")).toBeVisible();
});

test("without a session there is nothing to listen to", async ({ page }) => {
  await mockTauri(page, { project_open: { ...project, sessions: [] } });
  await openMixer(page);
  await expect(region(page).getByRole("group", { name: "Listen" }).getByRole("button", { name: "Mix", exact: true })).toBeDisabled();
});

test("Stop while a Listen is being prepared: nothing starts and changes do not start it", async ({ page }) => {
  await mockTauri(page);
  await hold(page, "mix_preview");
  await openMixer(page);
  const listen = region(page).getByRole("group", { name: "Listen" });
  await listen.getByRole("button", { name: "Mix", exact: true }).click();
  await listen.getByRole("button", { name: "Stop" }).click();
  await expect.poll(async () => (await calls(page, "mix_preview_stop")).length).toBe(1);
  await release(page, "mix_preview");
  await expect(listen.getByRole("button", { name: "Mix", exact: true })).toHaveAttribute("aria-pressed", "false");
  await expect(listen.getByRole("meter", { name: "Mix" })).toHaveCount(0);
  const before = (await calls(page, "mix_preview")).length;
  await region(page).getByLabel("Your voice level").press("ArrowRight");
  await expect.poll(async () => (await calls(page, "project_settings_set")).length).toBeGreaterThan(0);
  await page.waitForTimeout(300);
  expect((await calls(page, "mix_preview")).length).toBe(before);
});
