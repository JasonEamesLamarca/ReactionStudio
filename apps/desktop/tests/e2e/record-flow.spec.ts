import { expect, test } from "@playwright/test";
import { calls, emit, mockTauri, openDemo, status } from "./mock";

test("REC shows the elapsed time from record://status and goes away on stop", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await expect(page.getByTestId("rec")).toBeHidden();
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_start")).length).toBe(1);
  await emit(page, "record://status", status({ elapsed_ms: 1000 }));
  await expect(page.getByTestId("rec")).toContainText("00:01");
  await emit(page, "record://status", status({ elapsed_ms: 2500, dropped_frames: 3 }));
  await expect(page.getByTestId("rec")).toContainText("00:02");
  await expect(page.getByText("Dropped frames: 3")).toBeVisible();
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_stop")).length).toBe(1);
  await expect(page.getByTestId("rec")).toBeHidden();
});
