import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { mockTauri, openDemo } from "./mock";

for (const view of ["Projects", "Studio", "Export", "Settings"]) {
  test(`${view} has no serious or critical axe violations`, async ({ page }) => {
    await mockTauri(page);
    await openDemo(page);
    await page.getByRole("link", { name: view }).click();
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    const r = await new AxeBuilder({ page }).analyze();
    const bad = r.violations
      .filter((v) => v.impact === "serious" || v.impact === "critical")
      .map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
    expect(bad).toEqual([]);
  });
}
