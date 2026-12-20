import { expect, test } from "@playwright/test";
import { calls, emit, menu, mockTauri, openDemo, status } from "./mock";

// Spec §9: clipping detection. The microphone overloads: say so while it happens.
test("a rising clipped-sample count while recording shows a warning that goes 3 s after it stops", async ({ page }) => {
  await page.clock.install();
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_start")).length).toBe(1);
  const warning = page.getByTestId("mic-clipping");
  await emit(page, "record://status", status({ elapsed_ms: 0, mic_clipped: 0 }));
  await expect(warning).toBeHidden();
  await emit(page, "record://status", status({ elapsed_ms: 500, mic_clipped: 37 }));
  await expect(warning).toBeVisible();
  await expect(warning).toHaveAttribute("role", "status");
  await expect(warning).toContainText("clipping");
  await expect(warning).toContainText("input level");
  await page.clock.runFor(3100);
  await emit(page, "record://status", status({ elapsed_ms: 3600, mic_clipped: 37 }));
  await expect(warning).toBeHidden();
});

test("the wizard's microphone check shows clipping under the meter", async ({ page }) => {
  await mockTauri(page, { "plugin:dialog|open": "/home/u/clip.mp4" });
  await page.goto("/");
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await dlg.getByRole("button", { name: "Choose video…" }).click();
  await dlg.getByRole("button", { name: "Next" }).click();
  await expect(dlg.getByText("Step 2 of 3")).toBeVisible();
  await emit(page, "record://status", status({ state: "previewing", mic_clipped: 0 }));
  await expect(dlg.getByTestId("mic-clipping")).toBeHidden();
  await emit(page, "record://status", status({ state: "previewing", mic_clipped: 5 }));
  await expect(dlg.getByTestId("mic-clipping")).toBeVisible();
});
