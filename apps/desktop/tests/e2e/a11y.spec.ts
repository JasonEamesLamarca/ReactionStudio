import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import { menu, mockTauri, openDemo, openPanel } from "./mock";

async function noSeriousViolations(page: Page) {
  const r = await new AxeBuilder({ page }).analyze();
  const bad = r.violations
    .filter((v) => v.impact === "serious" || v.impact === "critical")
    .map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
  expect(bad).toEqual([]);
}

test("the empty window (no project) has no serious or critical axe violations", async ({ page }) => {
  await mockTauri(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await noSeriousViolations(page);
});

for (const tab of ["Recording", "Layout", "Audio mix", "Subtitles", "Export", "Jobs"]) {
  test(`the ${tab} panel has no serious or critical axe violations`, async ({ page }) => {
    await mockTauri(page);
    await openDemo(page);
    await openPanel(page, tab);
    await expect(page.getByRole("tab", { name: tab })).toHaveAttribute("aria-selected", "true");
    await noSeriousViolations(page);
  });
}

for (const [id, name] of [["options.preferences", "Settings"], ["file.manage", "Projects"], ["file.new", "New project"], ["help.shortcuts", "Keyboard shortcuts"], ["help.about", "About ReactionStudio"]]) {
  test(`the ${name} dialog has no serious or critical axe violations`, async ({ page }) => {
    await mockTauri(page);
    await page.goto("/");
    await menu(page, id);
    await expect(page.getByRole("dialog", { name })).toBeVisible();
    await noSeriousViolations(page);
  });
}
