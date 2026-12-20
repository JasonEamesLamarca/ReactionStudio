// Plan 4e (owner, 2026-12-19): no start page. The app reopens the last project; without one it
// shows the empty video area. File › New… is a wizard, File › Open… a folder picker, File › Open
// Recent a submenu, File › Manage projects… the list with duplicate / archive / restore.
import { expect, test } from "@playwright/test";
import { calls, emit, hold, menu, mockTauri, project, release, status } from "./mock";

test("without a last project the window shows the empty video area, not a start page", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("No project open");
  // one quiet line: New and Open, as in the File menu
  await expect(page.getByRole("button", { name: "New project…" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Open project…" })).toBeVisible();
  await expect(page.getByText("three steps")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Open Demo" })).toHaveCount(0);
  await expect(page.getByRole("tablist")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Record", exact: true })).toBeDisabled();
  await expect.poll(async () => (await calls(page, "stage_show")).at(-1)?.args).toEqual({ visible: false });
  expect(await calls(page, "preview_start")).toHaveLength(0); // the camera stays off
  await page.getByRole("button", { name: "New project…" }).click();
  await expect(page.getByRole("dialog", { name: "New project" })).toBeVisible();
});

test("the last project is reopened at launch", async ({ page }) => {
  await mockTauri(page, { project_last: project.path });
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
  await expect(page.getByRole("region", { name: "Controls" })).toBeVisible();
  expect((await calls(page, "project_open")).at(-1)?.args).toEqual({ path: project.path });
});

test("a last project that no longer opens leaves the empty area and is forgotten", async ({ page }) => {
  await mockTauri(page, { project_last: project.path, project_open: { __error: { code: "invalid", message: "not a project" } } });
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("No project open");
  await expect.poll(async () => (await calls(page, "project_close")).length).toBe(1);
});

test("File › Close forgets the project and shows the empty area", async ({ page }) => {
  await mockTauri(page, { project_last: project.path });
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
  await menu(page, "file.close");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("No project open");
  expect(await calls(page, "project_close")).toHaveLength(1);
});

test("File › Open… picks a project folder", async ({ page }) => {
  await mockTauri(page, { "plugin:dialog|open": project.path });
  await page.goto("/");
  await menu(page, "file.open");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
  const pick = (await calls(page, "plugin:dialog|open")).at(-1)?.args as { options: { directory: boolean } };
  expect(pick.options.directory).toBe(true);
  expect((await calls(page, "project_open")).at(-1)?.args).toEqual({ path: project.path });
});

test("File › Manage projects… lists the projects without a new-project form", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await menu(page, "file.manage");
  const dlg = page.getByRole("dialog", { name: "Projects" });
  await expect(dlg.getByRole("button", { name: "Open Demo" })).toBeVisible();
  await expect(dlg.getByRole("button", { name: "Duplicate Demo" })).toBeVisible();
  await expect(dlg.getByRole("heading", { name: "New project" })).toHaveCount(0);
  await dlg.getByRole("button", { name: "Open Demo" }).click();
  await expect(dlg).toHaveCount(0);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
});

test("File › Open Recent lists the projects, newest first, and opens one", async ({ page }) => {
  const other = { id: "44444444-4444-4444-8444-444444444444", name: "Gone", path: "/home/u/ReactionStudio/Gone", updated_utc: 5, exists: false };
  await mockTauri(page, {
    project_list: [
      { id: project.id, name: project.name, path: project.path, updated_utc: 9, exists: true },
      other,
      { id: "55555555-5555-4555-8555-555555555555", name: "Older", path: "/home/u/ReactionStudio/Older", updated_utc: 1, exists: true },
    ],
  });
  await page.goto("/");
  // folders that are gone are left out
  await expect
    .poll(async () => (await calls(page, "menu_update")).map((c) => (c.args.update as { recent?: string[] }).recent).filter(Boolean).at(-1))
    .toEqual(["Demo", "Older"]);
  await menu(page, "file.recent.1");
  await expect.poll(async () => (await calls(page, "project_open")).at(-1)?.args).toEqual({ path: "/home/u/ReactionStudio/Older" });
});

test("the recent list is refreshed after a project is opened", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await expect.poll(async () => (await calls(page, "project_list")).length).toBeGreaterThan(0);
  const before = (await calls(page, "project_list")).length;
  await menu(page, "file.recent.0");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
  await expect.poll(async () => (await calls(page, "project_list")).length).toBeGreaterThan(before);
});

test("File › New… walks through video, devices and create", async ({ page }) => {
  await mockTauri(page, { "plugin:dialog|open": "/home/u/clip.mp4", project_create: project });
  await page.goto("/");
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await expect(dlg).toBeVisible();
  await expect(dlg.getByText("Step 1 of 3")).toBeVisible();
  const next = dlg.getByRole("button", { name: "Next" });
  await expect(next).toBeDisabled();
  await dlg.getByRole("button", { name: "Choose video…" }).click();
  await expect(dlg.getByLabel("Project name")).toHaveValue("clip");
  await next.click();

  await expect(dlg.getByText("Step 2 of 3")).toBeVisible();
  await expect(dlg.getByLabel("Camera")).toBeVisible();
  await expect.poll(async () => (await calls(page, "preview_start")).length).toBe(1);
  await emit(page, "record://status", status({ state: "previewing", camera_ok: true, mic_ok: true, mic_peak_db: -12 }));
  await expect(dlg.getByText("Camera: working")).toBeVisible();
  await expect(dlg.getByText("Microphone: working")).toBeVisible();
  await expect(dlg.getByRole("meter")).toBeVisible();
  await next.click();

  await expect(dlg.getByText("Step 3 of 3")).toBeVisible();
  await expect(dlg.getByText("/home/u/clip.mp4")).toBeVisible();
  await dlg.getByRole("button", { name: "Create and open" }).click();
  await expect(dlg).toHaveCount(0);
  expect((await calls(page, "project_create")).at(-1)?.args).toEqual({ sourcePath: "/home/u/clip.mp4", name: "clip" });
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
});

test("the wizard's Back keeps the choices and Cancel turns the devices off", async ({ page }) => {
  await mockTauri(page, { "plugin:dialog|open": "/home/u/clip.mp4" });
  await page.goto("/");
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await dlg.getByRole("button", { name: "Choose video…" }).click();
  await dlg.getByLabel("Project name").fill("My reaction");
  await dlg.getByRole("button", { name: "Next" }).click();
  await expect.poll(async () => (await calls(page, "preview_start")).length).toBe(1);
  await dlg.getByRole("button", { name: "Back" }).click();
  await expect(dlg.getByLabel("Project name")).toHaveValue("My reaction");
  await dlg.getByRole("button", { name: "Cancel" }).click();
  await expect(dlg).toHaveCount(0);
  await expect.poll(async () => (await calls(page, "preview_stop")).length).toBeGreaterThan(0);
  expect(await calls(page, "project_create")).toHaveLength(0);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("No project open");
});

// fresh review of Plan 4e (2026-12-20), I-1: the reopen at launch and a command given meanwhile
test("while the last project opens the window says nothing, and a command waits for it", async ({ page }) => {
  await mockTauri(page, { project_last: project.path });
  await hold(page, "project_open");
  await page.goto("/");
  await expect.poll(async () => (await calls(page, "project_open")).length).toBe(1);
  // no "No project open" flash while it opens
  await expect(page.getByText("No project open")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "New project…" })).toHaveCount(0);
  await menu(page, "file.new");
  await release(page, "project_open");
  await expect.poll(async () => (await calls(page, "player_open")).length).toBe(1);
  // the wizard asked for meanwhile is there, over the reopened project
  await expect(page.getByRole("dialog", { name: "New project" })).toBeVisible();
});

// I-2: a device that does not start is explained in the wizard, not in a banner under it
test("the wizard shows why the devices did not start", async ({ page }) => {
  await mockTauri(page, {
    "plugin:dialog|open": "/home/u/clip.mp4",
    preview_start: { __error: { code: "busy", message: "camera is used by another app" } },
  });
  await page.goto("/");
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await dlg.getByRole("button", { name: "Choose video…" }).click();
  await dlg.getByRole("button", { name: "Next" }).click();
  await expect(dlg.getByRole("alert")).toContainText("camera is used by another app");
  await expect(dlg.getByText("Camera: no picture")).toBeVisible();
  await expect(dlg.getByText("Microphone: no sound")).toBeVisible();
  await dlg.getByRole("button", { name: "Cancel" }).click();
  await expect(dlg).toHaveCount(0);
  // nothing left over in the window's banner
  await expect(page.getByText("camera is used by another app")).toHaveCount(0);
});

// I-3: a video that cannot be used keeps the wizard and the choices
test("a create that fails keeps the wizard open on the video step with the reason", async ({ page }) => {
  await mockTauri(page, {
    "plugin:dialog|open": "/home/u/clip.mp4",
    project_create: { __error: { code: "invalid", message: "no video stream in /home/u/clip.mp4" } },
  });
  await page.goto("/");
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await dlg.getByRole("button", { name: "Choose video…" }).click();
  await dlg.getByLabel("Project name").fill("My reaction");
  await dlg.getByRole("button", { name: "Next" }).click();
  await dlg.getByRole("button", { name: "Next" }).click();
  await dlg.getByRole("button", { name: "Create and open" }).click();
  await expect(dlg.getByText("Step 1 of 3")).toBeVisible();
  await expect(dlg.getByRole("alert")).toContainText("no video stream");
  await expect(dlg.getByLabel("Project name")).toHaveValue("My reaction");
  await expect(dlg.getByLabel("Video file")).toHaveValue("/home/u/clip.mp4");
});

// M-1: each step's heading takes the focus, so the keyboard and a screen reader follow
test("the wizard moves the focus to each step's heading", async ({ page }) => {
  await mockTauri(page, { "plugin:dialog|open": "/home/u/clip.mp4" });
  await page.goto("/");
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await dlg.getByRole("button", { name: "Choose video…" }).click();
  await dlg.getByRole("button", { name: "Next" }).click();
  await expect(dlg.getByRole("heading", { name: "Check your camera and microphone" })).toBeFocused();
  await dlg.getByRole("button", { name: "Next" }).click();
  await expect(dlg.getByRole("heading", { name: "Ready" })).toBeFocused();
  await dlg.getByRole("button", { name: "Back" }).click();
  await expect(dlg.getByRole("heading", { name: "Check your camera and microphone" })).toBeFocused();
});

// M-6: the wizard leaves the camera as it found it
test("cancelling the wizard keeps a preview that was on before", async ({ page }) => {
  await mockTauri(page, { project_last: project.path });
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Demo");
  await menu(page, "record.preview");
  await expect.poll(async () => (await calls(page, "preview_start")).length).toBe(1);
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await dlg.getByRole("button", { name: "Cancel" }).click();
  await expect(dlg).toHaveCount(0);
  expect(await calls(page, "preview_stop")).toHaveLength(0);
});
