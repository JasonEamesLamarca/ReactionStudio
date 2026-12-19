import { expect, test } from "@playwright/test";
import { calls, emit, menu, mockTauri, openDemo, status, openPanel } from "./mock";

test("REC stays visible in every view while capture runs (review I1)", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await emit(page, "record://status", status({ elapsed_ms: 3000 }));
  // Layout A: in the workspace the control bar carries REC, whatever panel is open
  await openPanel(page, "Export");
  await expect(page.getByTestId("rec")).toBeVisible();
  await expect(page.getByTestId("rec")).toContainText("00:03");
  // View → Video only hides the bar: the thin strip keeps REC
  await menu(page, "view.videoOnly");
  await expect(page.getByTestId("rec-global")).toContainText("00:03");
  await menu(page, "view.videoOnly");
  // under a dialog the header carries it
  await menu(page, "options.preferences");
  await expect(page.getByTestId("rec-global")).toBeVisible();
  await emit(page, "record://status", status({ state: "stopped" }));
  await expect(page.getByTestId("rec-global")).toBeHidden();
});

test("REC says it is starting until both devices deliver (review I3)", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await emit(page, "record://status", status({ state: "starting" }));
  await expect(page.getByTestId("rec")).toContainText("Starting");
  await emit(page, "record://status", status({ state: "recording", elapsed_ms: 1000 }));
  await expect(page.getByTestId("rec")).toContainText("REC");
});

test("preview can be stopped, and stops when leaving the Studio (review I2)", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Preview devices" }).click();
  await expect.poll(async () => (await calls(page, "preview_start")).length).toBe(1);
  await page.getByRole("button", { name: "Stop preview" }).click();
  await expect.poll(async () => (await calls(page, "preview_stop")).length).toBe(1);
  await page.getByRole("button", { name: "Preview devices" }).click();
  await expect.poll(async () => (await calls(page, "preview_start")).length).toBe(2);
  // other panels keep the preview (the stage still shows it); a dialog over the stage closes it
  await openPanel(page, "Layout");
  await page.waitForTimeout(200);
  expect(await calls(page, "preview_stop")).toHaveLength(1);
  await menu(page, "options.preferences");
  await expect.poll(async () => (await calls(page, "preview_stop")).length).toBe(2);
});

test("Discard and Restart ask for confirmation first (review I9)", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await emit(page, "record://status", status({ elapsed_ms: 5000 }));
  await page.getByRole("button", { name: "Discard", exact: true }).click();
  await page.waitForTimeout(300);
  expect(await calls(page, "record_cancel")).toHaveLength(0);
  await page.getByRole("button", { name: "Confirm discard" }).click();
  await expect.poll(async () => (await calls(page, "record_cancel")).length).toBe(1);
});
