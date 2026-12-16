import { expect, test } from "@playwright/test";
import { calls, mockTauri } from "./mock";

test("switching the language to Catalan changes the visible labels", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await expect(page.getByRole("link", { name: "Projects" })).toBeVisible();
  await page.getByRole("link", { name: "Settings" }).click();
  await page.getByLabel("Language").selectOption("ca");
  await expect(page.getByRole("link", { name: "Projectes" })).toBeVisible();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Configuració");
  await expect(page.locator("html")).toHaveAttribute("lang", "ca");
  const [set] = await calls(page, "settings_set");
  expect((set.args.settings as { language: string }).language).toBe("ca");
});
