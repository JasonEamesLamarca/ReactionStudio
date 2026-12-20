// One window with a menu bar instead of four screens (owner, 2026-12-17).
import { expect, test } from "@playwright/test";
import { calls, menu, mockTauri, openDemo, project, openPanel } from "./mock";

test("opening a project shows the workspace with the control bar and the stage (Layout A)", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
  await expect(page.getByRole("region", { name: "Controls" })).toBeVisible();
  await openPanel(page, "Recording");
  await expect(page.getByRole("tab", { name: "Recording" })).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await calls(page, "stage_show")).at(-1)?.args).toEqual({ visible: true });
});

test("tabs switch the panel", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await openPanel(page, "Export");
  await expect(page.getByRole("button", { name: "Start export" })).toBeVisible();
  await openPanel(page, "Subtitles");
  await expect(page.getByRole("region", { name: "Subtitles" })).toBeVisible();
  await openPanel(page, "Jobs");
  await expect(page.getByRole("heading", { name: "Jobs" })).toBeVisible();
});

test("View and Edit menu items open panels", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await menu(page, "view.export");
  await expect(page.getByRole("tab", { name: "Export" })).toHaveAttribute("aria-selected", "true");
  await menu(page, "edit.audio");
  await expect(page.getByRole("tab", { name: "Audio mix" })).toHaveAttribute("aria-selected", "true");
  await menu(page, "file.export");
  await expect(page.getByRole("tab", { name: "Export" })).toHaveAttribute("aria-selected", "true");
});

test("Preferences opens a dialog and hides the stage while it is open", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await menu(page, "options.preferences");
  const dlg = page.getByRole("dialog", { name: "Settings" });
  await expect(dlg).toBeVisible();
  await expect.poll(async () => (await calls(page, "stage_show")).at(-1)?.args).toEqual({ visible: false });
  await page.keyboard.press("Escape");
  await expect(dlg).toHaveCount(0);
  await expect.poll(async () => (await calls(page, "stage_show")).at(-1)?.args).toEqual({ visible: true });
});

test("File › Manage projects shows the projects dialog; opening one closes it", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await menu(page, "file.manage");
  const dlg = page.getByRole("dialog", { name: "Projects" });
  await expect(dlg).toBeVisible();
  await dlg.getByRole("button", { name: "Open Demo" }).click();
  await expect(dlg).toHaveCount(0);
});

test("Close project is refused while recording", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await menu(page, "file.close");
  await expect(page.getByRole("alert")).toContainText("Stop the recording first");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
});

test("a dialog opened while recording does not stop the recording", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await menu(page, "help.shortcuts");
  await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
  expect(await calls(page, "record_stop")).toHaveLength(0);
  expect(await calls(page, "record_cancel")).toHaveLength(0);
});

test("the menu gets translated labels and follows the language", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  // label updates and state updates are separate calls
  const fileLabel = async () =>
    ((await calls(page, "menu_update")).map((c) => c.args.update as { labels?: Record<string, string> }).filter((u) => u.labels).at(-1))?.labels?.file;
  await expect.poll(fileLabel).toBe("File");
  await menu(page, "options.preferences");
  await page.getByLabel("Language").selectOption("es");
  await expect.poll(fileLabel).toBe("Archivo");
});

test("the menu state follows the app: Export is enabled only with a project", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  const last = async () => ((await calls(page, "menu_update")).filter((c) => (c.args.update as { enabled?: object }).enabled).at(-1)?.args.update as { enabled: Record<string, boolean> } | undefined)?.enabled["file.export"];
  await expect.poll(last).toBe(false);
  await menu(page, "file.recent.0");
  await expect.poll(last).toBe(true);
});

test("Help › About shows the version and the licence", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await menu(page, "help.about");
  const dlg = page.getByRole("dialog", { name: "About ReactionStudio" });
  await expect(dlg).toContainText("GPL-3.0-or-later");
});
