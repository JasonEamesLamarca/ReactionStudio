// The window menu (ADR-0010). Rust builds it from menu-table.json with English labels; this module
// translates the labels and works out which items are enabled and checked.
import table from "./menu-table.json";
import type { Settings } from "./api";
import type { Panel } from "./stores";

export type MenuItem = { id?: string; label?: string; accel?: string; check?: boolean; separator?: boolean; submenu?: boolean };
export type Submenu = { id: string; label: string; items: MenuItem[] };

export const MENU = table as Submenu[];
/** Every item id, separators left out. */
export const ITEM_IDS = MENU.flatMap((m) => m.items.filter((i) => !i.separator).map((i) => i.id as string));

/** What the menu state depends on. */
export type MenuInputs = {
  hasProject: boolean;
  /** The project's video is open in the player. */
  hasVideo: boolean;
  hasSession: boolean;
  recording: boolean;
  previewing: boolean;
  jobsRunning: boolean;
  panel: Panel;
  /** The drawer of panels is open (Layout A). */
  drawerOpen?: boolean;
  /** View → Video only is on. */
  videoOnly?: boolean;
  /** Entries in File › Open Recent. */
  recentCount?: number;
  settings: Pick<Settings, "theme" | "advanced" | "auto_transcribe">;
};

/** Translated labels of every menu and item, by id. */
export function menuLabels(tr: (key: string) => string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of MENU) {
    out[m.id] = tr(m.label);
    for (const i of m.items) if (!i.separator) out[i.id as string] = tr(i.label as string);
  }
  return out;
}

export const PANEL_ITEMS: Record<string, Panel> = {
  "view.record": "record",
  "view.layout": "layout",
  "view.audio": "audio",
  "view.subtitles": "subtitles",
  "view.export": "export",
  "view.jobs": "jobs",
  "edit.layout": "layout",
  "edit.audio": "audio",
  "edit.subtitles": "subtitles",
  "file.export": "export",
  "jobs.show": "jobs",
};

/** Which items are enabled and checked. */
export function menuState(i: MenuInputs): { enabled: Record<string, boolean>; checked: Record<string, boolean> } {
  const free = !i.recording; // the project cannot change under a running recording
  const p = i.hasProject;
  const enabled: Record<string, boolean> = {};
  for (const id of ITEM_IDS) enabled[id] = true;
  Object.assign(enabled, {
    "file.new": free,
    "file.open": free,
    "file.recent": free && (i.recentCount ?? 0) > 0,
    "file.manage": free,
    "file.restore": free,
    "file.close": p && free,
    "file.duplicate": p && free,
    "file.archive": p && free,
    "record.preview": p && free,
    "record.toggle": p && i.hasVideo,
    "record.pause": i.recording,
    "record.play": p && i.hasVideo,
    "jobs.transcribe": p && i.hasSession && free,
    "jobs.cancelAll": i.jobsRunning,
  });
  for (const [id] of Object.entries(PANEL_ITEMS)) enabled[id] = p;
  enabled["view.panels"] = p;
  enabled["view.videoOnly"] = p;
  const checked: Record<string, boolean> = {
    "options.advanced": i.settings.advanced,
    "options.autoTranscribe": i.settings.auto_transcribe,
    "options.themeSystem": i.settings.theme === "system",
    "options.themeLight": i.settings.theme === "light",
    "options.themeDark": i.settings.theme === "dark",
  };
  // a panel is ticked while it shows: drawer open and the controls not hidden
  const panelShown = p && (i.drawerOpen ?? true) && !i.videoOnly;
  for (const [id, panel] of Object.entries(PANEL_ITEMS)) if (id.startsWith("view.")) checked[id] = panelShown && i.panel === panel;
  checked["view.panels"] = p && (i.drawerOpen ?? true);
  checked["view.videoOnly"] = p && !!i.videoOnly;
  return { enabled, checked };
}
