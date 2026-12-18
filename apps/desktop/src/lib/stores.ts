import { writable } from "svelte/store";
import type { ApiError, JobProgress, PlayerInfo, PlayerState, Project, RecordStatus, Settings } from "./api";

/** The workspace panels (one shown at a time) and the dialogs over the window (ADR-0010). */
export type Panel = "record" | "layout" | "audio" | "subtitles" | "export" | "jobs";
export type Dialog = "projects" | "settings" | "shortcuts" | "about";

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
export const settings = writable<Settings>({ theme: "system", language: "en", advanced: false, models_dir: null, model_download: false, layout_presets: [], auto_transcribe: true, transcribe_model: "base", projects_dir: null });
export const jobs = writable<Job[]>([]);
export const banner = writable<Banner | null>(null);
/** Ids of the camera and mic pickers, so banner actions can focus them. */
export const CAMERA_PICKER_ID = "camera-picker";
export const MIC_PICKER_ID = "mic-picker";

export function updateJob(p: JobProgress) {
  jobs.update((js) => js.map((j) => (j.id === p.id ? { ...j, fraction: p.fraction, stage: p.stage } : j)));
}
