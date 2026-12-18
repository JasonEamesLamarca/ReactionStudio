import { expect, test } from "@playwright/test";
import { calls, mockTauri, openDemo } from "./mock";

const fullscreenCalls = async (page: import("@playwright/test").Page) =>
  (await calls(page, "plugin:window|set_fullscreen")).map((c) => c.args.value);

test("full screen shows how to leave it, and Esc leaves it", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Full screen" }).click();
  await expect.poll(() => fullscreenCalls(page)).toEqual([true]);
  await expect(page.getByRole("status").filter({ hasText: "Esc" })).toContainText("Press Esc to leave full screen");
  await page.keyboard.press("Escape");
  await expect.poll(() => fullscreenCalls(page)).toEqual([true, false]);
});

test("Esc does nothing when not in full screen", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(200);
  expect(await fullscreenCalls(page)).toEqual([]);
});
