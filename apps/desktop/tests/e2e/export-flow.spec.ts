import { expect, test } from "@playwright/test";
import { calls, emit, mockTauri, openDemo, openPanel } from "./mock";

test("the progress bar follows job://progress and cancel calls job_cancel", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await openPanel(page, "Export");
  await page.getByRole("button", { name: "Start export" }).click();
  await expect.poll(async () => (await calls(page, "export_start")).length).toBe(1);
  const [start] = await calls(page, "export_start");
  expect(start.args.kind).toEqual({ type: "Combined" });
  expect(start.args.session).toBe("22222222-2222-4222-8222-222222222222");
  await emit(page, "job://progress", { id: "job-1", fraction: 0.4, stage: "combined" });
  const bar = page.getByRole("progressbar");
  await expect(bar).toHaveAttribute("aria-valuenow", "40");
  await emit(page, "job://progress", { id: "job-1", fraction: 0.75, stage: "combined" });
  await expect(bar).toHaveAttribute("aria-valuenow", "75");
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect.poll(async () => (await calls(page, "job_cancel")).map((c) => c.args.id)).toEqual(["job-1"]);
  await emit(page, "job://failed", { id: "job-1", error: { code: "cancelled", message: "cancelled" } });
  await expect(page.getByText("Cancelled.")).toBeVisible();
});

test("the encoder choice lists usable hardware encoders and is saved in the project", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await openPanel(page, "Export");
  const sel = page.getByLabel("Video encoder");
  const options = await sel.locator("option").allTextContents();
  expect(options).toEqual(["Automatic (hardware when it works)", "Software (x264)", "h264_nvenc"]);
  await sel.selectOption({ label: "h264_nvenc" });
  await page.getByRole("button", { name: "Start export" }).click();
  await expect.poll(async () => (await calls(page, "project_settings_set")).length).toBe(1);
  const [set] = await calls(page, "project_settings_set");
  expect((set.args.export as { encoder: unknown }).encoder).toEqual({ Named: "h264_nvenc" });
});

test("Start export is disabled while an export runs, so a second click starts nothing", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await openPanel(page, "Export");
  const start = page.getByRole("button", { name: "Start export" });
  await start.click();
  await expect.poll(async () => (await calls(page, "export_start")).length).toBe(1);
  await expect(start).toBeDisabled();
  await emit(page, "job://done", { id: "job-1", outputs: ["/home/u/out/combined.mp4"] });
  await expect(start).toBeEnabled();
});

test("subtitles can be a track, painted into the picture, or left out", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await openPanel(page, "Export");
  const mode = page.getByLabel("Subtitles in the video");
  await expect(mode).toHaveValue("track");
  await mode.selectOption({ label: "Painted into the picture (always visible)" });
  await page.getByRole("button", { name: "Start export" }).click();
  await expect.poll(async () => (await calls(page, "project_settings_set")).length).toBe(1);
  const [set] = await calls(page, "project_settings_set");
  expect((set.args.export as { burn_subtitles: unknown }).burn_subtitles).toBe(true);
  await expect.poll(async () => (await calls(page, "export_start")).length).toBe(1);
  expect((await calls(page, "export_start"))[0].args.subtitles).toBe(true);
});

test("choosing no subtitles exports without them", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await openPanel(page, "Export");
  await page.getByLabel("Subtitles in the video").selectOption({ label: "None" });
  await page.getByRole("button", { name: "Start export" }).click();
  await expect.poll(async () => (await calls(page, "export_start")).length).toBe(1);
  expect((await calls(page, "export_start"))[0].args.subtitles).toBe(false);
  expect((await calls(page, "project_settings_set")).length).toBe(0);
});
