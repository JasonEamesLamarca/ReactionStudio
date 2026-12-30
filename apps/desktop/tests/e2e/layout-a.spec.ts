// Layout A (owner, 2026-12-19): the video gets most of the window; a slim control bar under it
// holds record / play / position, the mic level and a quick PiP picker; the panels open on demand
// in a drawer whose panel and height are remembered; View → Video only hides the bar.
import { expect, test } from "@playwright/test";
import { calls, emit, menu, mockTauri, openDemo, status } from "./mock";

const lastPanelHeight = async (page: import("@playwright/test").Page) =>
  ((await calls(page, "stage_panel")).at(-1)?.args as { height: number } | undefined)?.height ?? -1;

test("a project opens with the slim bar and the drawer closed", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  const bar = page.getByRole("region", { name: "Controls" });
  await expect(bar.getByRole("button", { name: "Record", exact: true })).toBeVisible();
  await expect(bar.getByRole("button", { name: "Play" })).toBeVisible();
  await expect(bar.getByRole("slider", { name: "Position" })).toBeVisible();
  await expect(bar.getByRole("meter", { name: "Microphone level" })).toBeVisible();
  await expect(bar.getByRole("combobox", { name: "Picture-in-picture" })).toBeVisible();
  await expect(page.getByRole("tablist")).toHaveCount(0);
  // the webview asks only for the bar: the stage gets the rest of the window
  await expect.poll(() => lastPanelHeight(page)).toBeGreaterThan(20);
  expect(await lastPanelHeight(page)).toBeLessThan(140);
});

test("Panels opens the drawer under the video, and the webview asks for more height", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await expect.poll(() => lastPanelHeight(page)).toBeGreaterThan(20);
  const closed = await lastPanelHeight(page);
  await page.getByRole("button", { name: "Panels", exact: true }).click();
  await expect(page.getByRole("button", { name: "Panels", exact: true })).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("tab", { name: "Recording" })).toHaveAttribute("aria-selected", "true");
  await expect.poll(() => lastPanelHeight(page)).toBeGreaterThan(closed + 100);
  await page.getByRole("button", { name: "Panels", exact: true }).click();
  await expect(page.getByRole("tablist")).toHaveCount(0);
  await expect.poll(() => lastPanelHeight(page)).toBe(closed);
});

test("the drawer's state and panel are remembered", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await menu(page, "view.audio");
  await expect(page.getByRole("tab", { name: "Audio mix" })).toHaveAttribute("aria-selected", "true");
  await openDemo(page);
  await expect(page.getByRole("tab", { name: "Audio mix" })).toHaveAttribute("aria-selected", "true");
});

test("View → Video only hides the bar; V or the button brings it back", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await expect.poll(() => lastPanelHeight(page)).toBeGreaterThan(20);
  const withBar = await lastPanelHeight(page);
  await menu(page, "view.videoOnly");
  await expect(page.getByRole("region", { name: "Controls" })).toHaveCount(0);
  await expect.poll(() => lastPanelHeight(page)).toBeLessThan(withBar);
  await page.getByRole("button", { name: "Show controls" }).click();
  await expect(page.getByRole("region", { name: "Controls" })).toBeVisible();
  await page.keyboard.press("v");
  await expect(page.getByRole("region", { name: "Controls" })).toHaveCount(0);
  await page.keyboard.press("v");
  await expect(page.getByRole("region", { name: "Controls" })).toBeVisible();
});

test("the quick PiP picker changes the layout", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("combobox", { name: "Picture-in-picture" }).selectOption({ label: "Top left" });
  await expect
    .poll(async () => JSON.stringify((await calls(page, "project_settings_set")).at(-1)?.args ?? null))
    .toContain('"Corner":"TopLeft"');
  await page.getByRole("combobox", { name: "Picture-in-picture" }).selectOption({ label: "Side by side" });
  await expect
    .poll(async () => JSON.stringify((await calls(page, "project_settings_set")).at(-1)?.args ?? null))
    .toContain('"layout":"SideBySide"');
});

test("while recording with the drawer closed, the bar shows REC, the timer and Stop", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_start")).length).toBe(1);
  await emit(page, "record://status", status({ elapsed_ms: 12000, mic_peak_db: -20 }));
  const bar = page.getByRole("region", { name: "Controls" });
  await expect(bar.getByTestId("rec")).toContainText("00:12");
  await expect(bar.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await expect(bar.getByRole("button", { name: "Pause recording", exact: true })).toBeVisible();
});
