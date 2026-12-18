import { expect, test, type Page } from "@playwright/test";
import { calls, mockTauri, openDemo } from "./mock";

type Op = Record<string, unknown>;
const ops = async (page: Page) => (await calls(page, "subtitles_edit")).map((c) => c.args.op as Op);
const lastOp = async (page: Page) => (await ops(page)).at(-1);

async function openEditor(page: Page) {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("tab", { name: "Subtitles" }).click();
  await expect(page.getByRole("region", { name: "Subtitles" })).toBeVisible();
  await expect.poll(async () => (await calls(page, "subtitles_get")).length).toBeGreaterThan(0);
}

test("cue text and times are edited", async ({ page }) => {
  await openEditor(page);
  const text = page.getByLabel("Text of cue 1");
  await text.fill("new text");
  await text.blur();
  await expect.poll(() => lastOp(page)).toEqual({ op: "SetText", index: 0, text: "new text" });
  const start = page.getByLabel("Start of cue 2");
  await start.fill("2.100");
  await start.blur();
  await expect.poll(() => lastOp(page)).toEqual({ op: "SetTimes", index: 1, start: 2_100_000_000, end: 4_000_000_000 });
});

test("split, merge and delete", async ({ page }) => {
  await openEditor(page);
  await page.getByRole("button", { name: "Split cue 1" }).click();
  await expect.poll(() => lastOp(page)).toEqual({ op: "Split", index: 0, at: 1_500_000_000 });
  await page.getByRole("button", { name: "Merge cue 1 with the next" }).click();
  await expect.poll(() => lastOp(page)).toEqual({ op: "Merge", index: 0 });
  await page.getByRole("button", { name: "Delete cue 2" }).click();
  await expect.poll(() => lastOp(page)).toEqual({ op: "Delete", index: 1 });
});

test("search and replace, language", async ({ page }) => {
  await openEditor(page);
  await page.getByLabel("Find").fill("LINE");
  await expect(page.getByText("2 matches")).toBeVisible();
  await page.getByLabel("Match case").check();
  await expect(page.getByText("0 matches")).toBeVisible();
  await page.getByLabel("Match case").uncheck();
  await page.getByLabel("Replace with").fill("row");
  await page.getByRole("button", { name: "Replace all" }).click();
  await expect.poll(() => lastOp(page)).toEqual({ op: "ReplaceAll", find: "LINE", replace: "row", case_sensitive: false });
  const lang = page.getByLabel("Subtitle language");
  await lang.fill("es");
  await lang.blur();
  await expect.poll(() => lastOp(page)).toEqual({ op: "SetLanguage", language: "es" });
});

test("regenerate selection", async ({ page }) => {
  await openEditor(page);
  await expect(page.getByRole("button", { name: "Regenerate selection" })).toBeDisabled();
  await page.getByLabel("Select cue 1").check();
  await page.getByLabel("Select cue 2").check();
  await page.getByRole("button", { name: "Regenerate selection" }).click();
  await expect.poll(() => lastOp(page)).toEqual({ op: "Regenerate", from: 1_000_000_000, to: 4_000_000_000 });
});

test("style panel previews and saves", async ({ page }) => {
  await openEditor(page);
  const preview = page.getByTestId("subtitle-preview");
  await expect(preview).toHaveCSS("font-size", "16px");
  await page.getByLabel("Font size").fill("24");
  await page.getByLabel("Font size").dispatchEvent("change");
  await expect(preview).toHaveCSS("font-size", "24px");
  await page.getByRole("combobox", { name: "Position" }).selectOption("Top");
  await page.getByRole("button", { name: "Save style" }).click();
  await expect.poll(async () => (await calls(page, "subtitles_style_set")).at(-1)?.args.style).toMatchObject({ size: 24, align: "Top" });
});
