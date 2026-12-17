import { expect, test } from "@playwright/test";
import { calls, mockTauri } from "./mock";

const blocked = { __error: { code: "folder_blocked", message: "C:\\Users\\u\\Videos\\ReactionStudio: Access is denied. (os error 5)" } };

async function createProject(page: import("@playwright/test").Page) {
  await page.goto("/");
  await page.getByLabel("Project name").fill("test");
  await page.getByLabel("Video file").fill("/home/u/clip.mp4");
  await page.getByLabel("Video file").press("Tab"); // the field takes its value on change
  await page.getByRole("button", { name: "Create", exact: true }).click();
}

test("a blocked projects folder is explained, with a button to choose another", async ({ page }) => {
  await mockTauri(page, { project_create: blocked, "plugin:dialog|open": "/home/u/Elsewhere" });
  await createProject(page);
  const alert = page.getByRole("alert");
  await expect(alert).toContainText("not allowed to write");
  await alert.getByRole("button", { name: "Choose projects folder" }).click();
  await expect.poll(async () => (await calls(page, "settings_set")).length).toBe(1);
  const [c] = await calls(page, "settings_set");
  expect((c.args.settings as { projects_dir: string }).projects_dir).toBe("/home/u/Elsewhere");
});

test.describe("on Windows", () => {
  test.use({ userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36 Edg/120.0" });
  test("the message explains Controlled folder access and how to allow the app", async ({ page }) => {
    await mockTauri(page, { project_create: blocked });
    await createProject(page);
    const alert = page.getByRole("alert");
    await expect(alert).toContainText("Controlled folder access");
    await expect(alert).toContainText("Allow an app through Controlled folder access");
  });
});
