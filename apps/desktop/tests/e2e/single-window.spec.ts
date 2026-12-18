// One window with a menu bar instead of four screens (owner, 2026-12-17).
import { expect, test } from "@playwright/test";
import { calls, emit, mockTauri, openDemo, project } from "./mock";

const menu = (page: import("@playwright/test").Page, id: string) => emit(page, "menu://command", id);

test("without a project the window shows the three steps and the projects", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Make a reaction video in three steps");
  await expect(page.getByRole("button", { name: "Choose a video…" }).first()).toBeVisible();
  await expect(page.getByRole("button", { name: "Open Demo" })).toBeVisible();
  await expect(page.getByRole("tablist")).toHaveCount(0);
  await expect.poll(async () => (await calls(page, "stage_show")).at(-1)?.args).toEqual({ visible: false });
});

test("opening a project shows the workspace with the Record panel and the stage", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
  await expect(page.getByRole("tab", { name: "Record" })).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await calls(page, "stage_show")).at(-1)?.args).toEqual({ visible: true });
});

test("tabs switch the panel", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("tab", { name: "Export" }).click();
  await expect(page.getByRole("button", { name: "Start export" })).toBeVisible();
  await page.getByRole("tab", { name: "Subtitles" }).click();
  await expect(page.getByRole("region", { name: "Subtitles" })).toBeVisible();
  await page.getByRole("tab", { name: "Jobs" }).click();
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

test("File › Open project shows the projects dialog; opening one closes it", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await menu(page, "file.open");
  const dlg = page.getByRole("dialog", { name: "Projects" });
  await expect(dlg).toBeVisible();
  await dlg.getByRole("button", { name: "Open Demo" }).click();
  await expect(dlg).toHaveCount(0);
});

test("File › New project asks for a video and opens the new project", async ({ page }) => {
  await mockTauri(page, { "plugin:dialog|open": "/home/u/clip.mp4", project_create: project });
  await page.goto("/");
  await menu(page, "file.new");
  await expect.poll(async () => (await calls(page, "project_create")).at(-1)?.args).toEqual({ sourcePath: "/home/u/clip.mp4", name: "clip" });
  await expect(page.getByRole("tab", { name: "Record" })).toBeVisible();
});

test("File › Close project goes back to the start page", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await menu(page, "file.close");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Make a reaction video in three steps");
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
  await expect.poll(async () => ((await calls(page, "menu_update")).at(-1)?.args.update as { labels: Record<string, string> } | undefined)?.labels?.file).toBe("File");
  await menu(page, "options.preferences");
  await page.getByLabel("Language").selectOption("es");
  await expect.poll(async () => ((await calls(page, "menu_update")).at(-1)?.args.update as { labels: Record<string, string> } | undefined)?.labels?.file).toBe("Archivo");
});

test("the menu state follows the app: Export is enabled only with a project", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  const last = async () => ((await calls(page, "menu_update")).filter((c) => (c.args.update as { enabled?: object }).enabled).at(-1)?.args.update as { enabled: Record<string, boolean> } | undefined)?.enabled["file.export"];
  await expect.poll(last).toBe(false);
  await page.getByRole("button", { name: "Open Demo" }).click();
  await expect.poll(last).toBe(true);
});

test("Help › About shows the version and the licence", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await menu(page, "help.about");
  const dlg = page.getByRole("dialog", { name: "About ReactionStudio" });
  await expect(dlg).toContainText("GPL-3.0-or-later");
});
