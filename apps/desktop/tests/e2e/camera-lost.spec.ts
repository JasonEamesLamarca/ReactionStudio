import { expect, test } from "@playwright/test";
import { emit, mockTauri, openDemo, status } from "./mock";

test("a lost camera shows a banner whose action leads to the camera picker", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await emit(page, "record://status", status({ state: "failed", error: "camera disconnected", camera_ok: false }));
  const banner = page.getByRole("alert");
  await expect(banner).toContainText("Camera disconnected");
  await banner.getByText("Details").click();
  await expect(banner).toContainText("camera disconnected");
  await banner.getByRole("button", { name: "Choose another camera" }).click();
  await expect(page.getByLabel("Camera", { exact: true })).toBeFocused();
});
