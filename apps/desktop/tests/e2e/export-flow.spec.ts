import { expect, test } from "@playwright/test";
import { calls, emit, mockTauri, openDemo } from "./mock";

test("the progress bar follows job://progress and cancel calls job_cancel", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("link", { name: "Export" }).click();
  await page.getByRole("button", { name: "Start export" }).click();
  await expect.poll(async () => (await calls(page, "export_start")).length).toBe(1);
  const [start] = await calls(page, "export_start");
  expect(start.args.kind).toEqual({ type: "Combined" });
  expect(start.args.session).toBe("22222222-2222-4222-8222-222222222222");
  await emit(page, "job://progress", { id: "job-1", fraction: 0.4, stage: "combined" });
  const bar = page.getByRole("progressbar");
  await expect(bar).toHaveAttribute("aria-valuenow", "40");
  await emit(page, "job://progress", { id: "job-1", fraction: 0.75, stage: "combined" });
  await expect(bar).toHaveAttribute("aria-valuenow", "75");
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect.poll(async () => (await calls(page, "job_cancel")).map((c) => c.args.id)).toEqual(["job-1"]);
  await emit(page, "job://failed", { id: "job-1", error: { code: "cancelled", message: "cancelled" } });
  await expect(page.getByText("Cancelled.")).toBeVisible();
});
