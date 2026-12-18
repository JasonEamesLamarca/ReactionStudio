import { expect, test } from "@playwright/test";
import { calls, emit, mockTauri, openDemo, status } from "./mock";

// On winarm-laptop the microphone peaked near -45 dB: speech was too quiet to be found.
test("a microphone below -40 dB for 5 s while recording gets a warning that goes when the level recovers", async ({ page }) => {
  await page.clock.install();
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("button", { name: "Record", exact: true }).click();
  await expect.poll(async () => (await calls(page, "record_start")).length).toBe(1);
  const warning = page.getByTestId("quiet-mic");
  await emit(page, "record://status", status({ elapsed_ms: 0, mic_peak_db: -60 }));
  await page.clock.runFor(3000);
  await emit(page, "record://status", status({ elapsed_ms: 3000, mic_peak_db: -60 }));
  await expect(warning).toBeHidden();
  await page.clock.runFor(2500);
  await emit(page, "record://status", status({ elapsed_ms: 5500, mic_peak_db: -58 }));
  await expect(warning).toBeVisible();
  await expect(warning).toContainText("very quiet");
  await expect(warning).toContainText("input level");
  await emit(page, "record://status", status({ elapsed_ms: 5600, mic_peak_db: -20 }));
  await expect(warning).toBeHidden();
});

test("no warning while the microphone is not in use", async ({ page }) => {
  await page.clock.install();
  await mockTauri(page);
  await openDemo(page);
  await page.clock.runFor(10000);
  await expect(page.getByTestId("quiet-mic")).toBeHidden();
});
