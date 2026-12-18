import { expect, test } from "@playwright/test";
import { menu, mockTauri } from "./mock";

test("Settings shows where the log file is", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await menu(page, "options.preferences");
  await expect(page.getByTestId("log-path")).toHaveText("/home/u/.local/share/reactionstudio/logs/reactionstudio.log");
});
