import { writable } from "svelte/store";
import type { ApiError, JobProgress, PlayerInfo, PlayerState, Project, ProjectEntry, RecordStatus, Settings } from "./api";

/** The workspace panels (one shown at a time) and the dialogs over the window (ADR-0010). */
export type Panel = "record" | "layout" | "audio" | "subtitles" | "export" | "jobs";
export type Dialog = "projects" | "settings" | "shortcuts" | "about" | "new";

/** A problem shown in the ErrorBanner: a translated title, an optional action, the raw detail. */
export type Banner = {
  titleKey: string;
  detail: string;
  action?: { labelKey: string; run: () => void };
};

export type Job = { id: string; label: string; fraction: number; stage: string; state: "running" | "done" | "failed"; error?: ApiError; outputs?: string[]; kind?: "export" };

export const panel = writable<Panel>("record");
export const dialog = writable<Dialog | null>(null);
/** A short message in the status line (e.g. "Archived…"). */
export const notice = writable("");
/** The recording session the Subtitles and Export panels work on (the latest by default). */
export const session = writable("");
export const project = writable<Project | null>(null);
export const playerInfo = writable<PlayerInfo | null>(null);
export const playerState = writable<PlayerState | null>(null);
export const recordStatus = writable<RecordStatus | null>(null);
export const settings = writable<Settings>({ theme: "system", language: "en", advanced: false, models_dir: null, model_download: false, layout_presets: [], auto_transcribe: true, transcribe_model: "base", projects_dir: null, transcribe_language: "auto", ui_scale: 75 });
export const jobs = writable<Job[]>([]);
/** File › Open Recent: projects whose folder is still there, newest first (at most 8). */
export const recent = writable<ProjectEntry[]>([]);
export const banner = writable<Banner | null>(null);
/** Ids of the camera and mic pickers, so banner actions can focus them. */
export const CAMERA_PICKER_ID = "camera-picker";
export const MIC_PICKER_ID = "mic-picker";

export function updateJob(p: JobProgress) {
  jobs.update((js) => js.map((j) => (j.id === p.id ? { ...j, fraction: p.fraction, stage: p.stage } : j)));
}

/** The drawer of panels under the control bar (Layout A): open or closed and its height (CSS px),
 * remembered between runs. Closed by default so the video gets the window. */
export type Drawer = { open: boolean; height: number };
export const DRAWER_KEY = "rs.drawer";
export const DRAWER_MIN = 160;
export const DRAWER_DEFAULT: Drawer = { open: false, height: 300 };

function loadDrawer(): Drawer {
  try {
    const raw = globalThis.localStorage?.getItem(DRAWER_KEY);
    const d = raw ? (JSON.parse(raw) as Partial<Drawer>) : {};
    const height = typeof d.height === "number" && Number.isFinite(d.height) ? Math.max(DRAWER_MIN, d.height) : DRAWER_DEFAULT.height;
    return { open: d.open === true, height };
  } catch {
    return { ...DRAWER_DEFAULT };
  }
}
export const drawer = writable<Drawer>(loadDrawer());
drawer.subscribe((d) => {
  try {
    globalThis.localStorage?.setItem(DRAWER_KEY, JSON.stringify(d));
  } catch {
    /* storage unavailable: the state lasts for this run only */
  }
});

/** The panel last shown in the drawer, remembered like the drawer. */
const PANEL_KEY = "rs.panel";
const PANELS: Panel[] = ["record", "layout", "audio", "subtitles", "export", "jobs"];
try {
  const p = globalThis.localStorage?.getItem(PANEL_KEY) as Panel | null;
  if (p && PANELS.includes(p)) panel.set(p);
} catch {
  /* ignore */
}
panel.subscribe((p) => {
  try {
    globalThis.localStorage?.setItem(PANEL_KEY, p);
  } catch {
    /* ignore */
  }
});

/** View → Video only: the control bar and the drawer are hidden (V or the menu brings them back). */
export const videoOnly = writable(false);
