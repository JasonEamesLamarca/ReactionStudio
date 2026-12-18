import { expect, test } from "@playwright/test";
import { calls, mockTauri, openDemo, project } from "./mock";

type Pip = { shape: unknown; border: unknown; shadow: boolean; crop: { zoom: number; cx: number; cy: number } };
const lastLayout = async (page: Parameters<typeof calls>[0]) => {
  const c = await calls(page, "project_settings_set");
  return (c.at(-1)?.args.export as { layout: unknown } | undefined)?.layout;
};

test("PiP style controls save shape, border, shadow, zoom and pan", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("tab", { name: "Layout" }).click();
  await page.getByLabel("Shape").selectOption("Circle");
  await expect.poll(async () => ((await lastLayout(page)) as { Pip: Pip } | undefined)?.Pip?.shape).toBe("Circle");
  await page.getByLabel("Shape").selectOption("Rounded");
  await expect.poll(async () => ((await lastLayout(page)) as { Pip: Pip } | undefined)?.Pip?.shape).toEqual({ Rounded: { radius_frac: 0.15 } });
  await page.getByLabel("Border", { exact: true }).check();
  await expect.poll(async () => ((await lastLayout(page)) as { Pip: Pip } | undefined)?.Pip?.border).toEqual({ width_px: 4, rgb: [255, 255, 255] });
  await page.getByLabel("Shadow").check();
  await expect.poll(async () => ((await lastLayout(page)) as { Pip: Pip } | undefined)?.Pip?.shadow).toBe(true);
  // the mock answers every save with the demo project, so each control is checked on its own
  await page.getByLabel("Zoom").fill("200");
  await page.getByLabel("Zoom").dispatchEvent("change");
  await expect.poll(async () => ((await lastLayout(page)) as { Pip: Pip } | undefined)?.Pip?.crop).toEqual({ zoom: 2, cx: 0.5, cy: 0.5 });
  await page.getByLabel("Pan horizontal").fill("100");
  await page.getByLabel("Pan horizontal").dispatchEvent("change");
  await expect.poll(async () => ((await lastLayout(page)) as { Pip: Pip } | undefined)?.Pip?.crop.cx).toBe(1);
});

test("side by side and split are selectable", async ({ page }) => {
  await mockTauri(page);
  await openDemo(page);
  await page.getByRole("tab", { name: "Layout" }).click();
  await page.getByRole("radio", { name: "Side by side" }).check();
  await expect.poll(() => lastLayout(page)).toBe("SideBySide");
  await page.getByRole("radio", { name: "Split screen" }).check();
  await expect.poll(() => lastLayout(page)).toBe("Split");
});

test("layout presets are saved, applied and deleted", async ({ page }) => {
  // saves answer with a split layout, so the store holds Split after the first save
  await mockTauri(page, { project_settings_set: { ...project, export: { ...project.export, layout: "Split" } } });
  await openDemo(page);
  await page.getByRole("tab", { name: "Layout" }).click();
  await page.getByRole("radio", { name: "Split screen" }).check();
  await page.getByLabel("Preset name").fill("Halves");
  await page.getByRole("button", { name: "Save preset" }).click();
  await expect.poll(async () => {
    const c = await calls(page, "settings_set");
    return (c.at(-1)?.args.settings as { layout_presets: unknown[] } | undefined)?.layout_presets;
  }).toEqual([{ name: "Halves", layout: "Split" }]);
  await page.getByRole("radio", { name: "Picture in picture" }).check();
  await expect.poll(() => lastLayout(page)).toHaveProperty("Pip");
  await page.getByLabel("Presets").selectOption("Halves");
  await page.getByRole("button", { name: "Apply preset" }).click();
  await expect.poll(() => lastLayout(page)).toBe("Split");
  await page.getByRole("button", { name: "Delete preset" }).click();
  await expect.poll(async () => {
    const c = await calls(page, "settings_set");
    return (c.at(-1)?.args.settings as { layout_presets: unknown[] } | undefined)?.layout_presets;
  }).toEqual([]);
});
