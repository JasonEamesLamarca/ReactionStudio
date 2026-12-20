import { expect, test } from "@playwright/test";
import { calls, menu, mockTauri } from "./mock";

test("switching the language to Catalan changes the visible labels", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("No project open");
  await menu(page, "options.preferences");
  await page.getByLabel("Language").selectOption("ca");
  await expect(page.getByRole("dialog", { name: "Configuració" })).toBeVisible();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Cap projecte obert");
  await expect(page.locator("html")).toHaveAttribute("lang", "ca");
  const [set] = await calls(page, "settings_set");
  expect((set.args.settings as { language: string }).language).toBe("ca");
});
