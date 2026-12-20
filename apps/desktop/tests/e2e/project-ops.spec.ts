import { expect, test } from "@playwright/test";
import { calls, menu, mockTauri, project } from "./mock";

const entry = (name: string, id: string) => ({
  id,
  name,
  path: `/home/u/ReactionStudio/${name}`,
  updated_utc: 0,
  exists: true,
});

test("duplicate, archive and restore in File › Manage projects", async ({ page }) => {
  await mockTauri(page, {
    project_duplicate: [entry("Demo (copy)", "44444444-4444-4444-8444-444444444444"), entry("Demo", project.id)],
    project_archive: { files: 7, bytes: 123456 },
    project_restore: [entry("Old", "55555555-5555-4555-8555-555555555555"), entry("Demo", project.id)],
    "plugin:dialog|save": "/home/u/Demo.zip",
    "plugin:dialog|open": "/home/u/Old.zip",
  });
  await page.goto("/");
  await menu(page, "file.manage");
  await page.getByRole("button", { name: "Duplicate Demo" }).click();
  await expect.poll(async () => (await calls(page, "project_duplicate")).at(-1)?.args).toEqual({
    path: project.path,
    name: "Demo (copy)",
  });
  await expect(page.getByText("Demo (copy)", { exact: true })).toBeVisible();

  await page.getByLabel("Include the original video").check();
  await page.getByRole("button", { name: "Archive Demo…" }).first().click();
  await expect.poll(async () => (await calls(page, "project_archive")).at(-1)?.args).toEqual({
    path: project.path,
    out: "/home/u/Demo.zip",
    includeSource: true,
  });
  await expect(page.getByRole("status")).toContainText("7 files");

  await page.getByRole("button", { name: "Restore…" }).click();
  await expect.poll(async () => (await calls(page, "project_restore")).at(-1)?.args).toEqual({ zip: "/home/u/Old.zip" });
  await expect(page.getByText("Old", { exact: true })).toBeVisible();
});

test("archiving is not started when the save dialog is cancelled", async ({ page }) => {
  await mockTauri(page, { "plugin:dialog|save": null });
  await page.goto("/");
  await menu(page, "file.manage");
  await page.getByRole("button", { name: "Archive Demo…" }).click();
  await page.waitForTimeout(200);
  expect(await calls(page, "project_archive")).toHaveLength(0);
});
