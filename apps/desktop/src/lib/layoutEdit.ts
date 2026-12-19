// Changing the export layout from the Layout panel or the control bar's quick picker: the
// project updates at once (the stage preview follows) and is saved a moment later.
import { get } from "svelte/store";
import { api, type Layout, type Pip } from "./api";
import { project } from "./stores";
import { attempt } from "./controller";

export const DEFAULT_PIP: Pip = {
  pos: { Corner: "BottomRight" }, width_frac: 0.25, margin_px: 24, opacity: 1,
  shape: "Rect", border: null, shadow: false, crop: { zoom: 1, cx: 0.5, cy: 0.5 },
};

let timer: ReturnType<typeof setTimeout> | undefined;

export function saveLayout(l: Layout) {
  const p = get(project);
  if (!p) return;
  project.set({ ...p, export: { ...p.export, layout: l } });
  clearTimeout(timer);
  timer = setTimeout(async () => {
    const cur = get(project);
    if (!cur) return;
    const r = await attempt(api.projectSettingsSet(cur.export));
    if (r) project.set(r);
  }, 250);
}

/** The project's PiP settings with Plan 3 defaults filled in (whatever the current layout). */
export function currentPip(l: Layout | null | undefined): Pip {
  return { ...DEFAULT_PIP, ...(l && typeof l === "object" ? l.Pip : {}) };
}
