// User actions shared by the buttons and the keyboard shortcuts.
import { get, writable } from "svelte/store";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorKey, toApiError, type PlayerCmd, type RecordStatus } from "./api";
import type { Command } from "./shortcuts";
import { CAMERA_PICKER_ID, MIC_PICKER_ID, banner, jobs, playerInfo, playerState, project, recordStatus, settings, view } from "./stores";
import { t } from "./i18n";

/** Devices and options chosen in the RecordPanel. */
export const deviceSel = writable<{ camera: string | null; mic: string | null; gain_db: number; mirror: boolean }>({
  camera: null,
  mic: null,
  gain_db: 0,
  mirror: true,
});
/** A recording was started and not yet stopped or discarded. */
export const recording = writable(false);
/** Devices are open for preview (camera light on) outside a recording. */
export const previewing = writable(false);

/** Capture states in which the REC indicator shows. */
export const CAPTURING = ["starting", "recording", "paused"];

export async function previewStart() {
  const s = get(deviceSel);
  if ((await attempt(api.previewStart({ camera: s.camera, mic: s.mic, gain_db: s.gain_db }))) !== undefined) previewing.set(true);
}

export async function previewStop() {
  previewing.set(false);
  await attempt(api.previewStop());
}

/** Errors whose fix is in Settings get a button that opens it. */
const SETTINGS_FIXES = ["model_missing"];

const onWindows = () => typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");

/** Pick another projects folder and save it in the settings. */
export async function chooseProjectsFolder() {
  const d = await attempt(open({ directory: true, multiple: false }));
  if (typeof d !== "string") return;
  const next = { ...get(settings), projects_dir: d };
  if ((await attempt(api.settingsSet(next))) !== undefined) settings.set(next);
}

export function showError(e: unknown) {
  const code = toApiError(e).code;
  if (code === "folder_blocked") {
    // Windows Controlled folder access guards Videos and Documents (seen on jasonyoga, 2026-12-17)
    banner.set({
      titleKey: onWindows() ? "error.folder_blocked_windows" : "error.folder_blocked",
      detail: toApiError(e).message,
      action: { labelKey: "error.chooseProjectsFolder", run: () => void chooseProjectsFolder() },
    });
    return;
  }
  banner.set({
    titleKey: errorKey(e),
    detail: toApiError(e).message,
    action: SETTINGS_FIXES.includes(code) ? { labelKey: "error.openSettings", run: () => view.set("settings") } : undefined,
  });
}

/** Run `p`, showing any error in the banner; undefined on error. */
export async function attempt<T>(p: Promise<T>): Promise<T | undefined> {
  try {
    return await p;
  } catch (e) {
    showError(e);
    return undefined;
  }
}

function focusLater(id: string) {
  setTimeout(() => document.getElementById(id)?.focus(), 0);
}

/** Banner action: end the recording if one is still running (keeping it), then go to a picker. */
async function chooseDevice(id: string) {
  if (get(recording)) await recordStop();
  view.set("studio");
  focusLater(id);
}

/** React to record://status: a failed session is stopped (what was recorded is kept and added
 *  to the project) and a banner explains what happened. */
export function onStatus(s: RecordStatus) {
  recordStatus.set(s);
  statusBanner(s);
  if (s.state === "failed" && get(recording)) void recordStop();
}

/** Banner for a recording problem reported in record://status. */
export function statusBanner(s: RecordStatus) {
  const err = s.error ?? "";
  const failed = s.state === "failed";
  if ((failed && /camera/i.test(err)) || (!s.camera_ok && get(recording))) {
    banner.set({
      titleKey: "banner.cameraLost",
      detail: err || "camera stopped",
      action: { labelKey: "banner.chooseCamera", run: () => void chooseDevice(CAMERA_PICKER_ID) },
    });
  } else if ((failed && /microphone|mic/i.test(err)) || (!s.mic_ok && get(recording))) {
    banner.set({
      titleKey: "banner.micLost",
      detail: err || "microphone stopped",
      action: { labelKey: "banner.chooseMic", run: () => void chooseDevice(MIC_PICKER_ID) },
    });
  } else if (failed && /disk/i.test(err)) {
    banner.set({ titleKey: "banner.diskLow", detail: err });
  } else if (failed) {
    banner.set({ titleKey: "banner.recordFailed", detail: err });
  }
}

export async function openProject(path: string) {
  const p = await attempt(api.projectOpen(path));
  if (!p) return;
  project.set(p);
  playerInfo.set(null);
  playerState.set(null);
  view.set("studio");
  const info = await attempt(api.playerOpen(p.path));
  if (info) playerInfo.set(info);
}

export async function player(cmd: PlayerCmd) {
  const s = await attempt(api.playerCmd(cmd));
  if (s) playerState.set(s);
}

export function playPause() {
  return player({ type: get(playerState)?.playing ? "Pause" : "Play" });
}

export function seekBy(ms: number) {
  const s = get(playerState);
  if (!s) return;
  return player({ type: "Seek", to_ms: Math.min(Math.max(0, s.position_ms + ms), s.duration_ms) });
}

export async function recordStart() {
  const sel = get(deviceSel);
  const id = await attempt(api.recordStart(sel));
  if (id) {
    banner.set(null);
    recording.set(true);
    previewing.set(false); // the recording took the previewed devices over
  }
}

export async function recordStop() {
  const id = await attempt(api.recordStop());
  recording.set(false);
  recordStatus.set(null);
  if (!id) return;
  project.update((p) => (p ? { ...p, sessions: [...p.sessions, id] } : p));
  // spec §11: post-recording transcription is the default mode
  const s = get(settings);
  if (s.auto_transcribe) await transcribeSession(id, s.transcribe_model, "auto");
}

/** Start transcribing `session` as a background job (shown in the job list). */
export async function transcribeSession(session: string, model: string, language: string) {
  const jid = await attempt(api.transcribeStart(session, model, language));
  if (jid) jobs.update((js) => [...js, { id: jid, label: get(t)("export.transcribe"), fraction: 0, stage: "", state: "running" }]);
}

export async function recordCancel() {
  await attempt(api.recordCancel());
  recording.set(false);
  recordStatus.set(null);
}

export async function recordRestart() {
  await recordCancel();
  await recordStart();
}

export function recordToggle() {
  return get(recording) ? recordStop() : recordStart();
}

export function sessionPause() {
  const s = get(recordStatus);
  if (!get(recording) || !s) return;
  if (s.state === "recording") return attempt(api.recordPause());
  if (s.state === "paused") return attempt(api.recordResume());
}

/** Whether the window is in full screen (set by the app; it is the only way in). */
export const fullscreen = writable(false);

async function setFullscreen(on: boolean) {
  if ((await attempt(getCurrentWindow().setFullscreen(on))) !== undefined) fullscreen.set(on);
}

export async function toggleFullscreen() {
  await setFullscreen(!get(fullscreen));
}

export async function exitFullscreen() {
  if (get(fullscreen)) await setFullscreen(false);
}

/** Run a keyboard command (only in the Studio, with a project open; Esc anywhere). */
export function runCommand(c: Command) {
  if (c === "exitFullscreen") {
    void exitFullscreen();
    return;
  }
  if (get(view) !== "studio" || !get(project)) return;
  const step = (n: number) => player({ type: "Step", n });
  const actions: Record<Command, () => unknown> = {
    playPause,
    back5: () => seekBy(-5000),
    forward5: () => seekBy(5000),
    stepBack: () => step(-1),
    stepForward: () => step(1),
    record: recordToggle,
    sessionPause,
    fullscreen: toggleFullscreen,
    exitFullscreen,
  };
  actions[c]();
}

export function fmtTime(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const mm = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function fmtBytes(b: number): string {
  if (b >= 1e9) return `${(b / 1e9).toFixed(1)} GB`;
  return `${Math.round(b / 1e6)} MB`;
}
