// User actions shared by the buttons and the keyboard shortcuts.
import { get, writable } from "svelte/store";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, errorKey, toApiError, type PlayerCmd, type Project, type RecordStatus, type Settings } from "./api";
import type { Command } from "./shortcuts";
import {
  CAMERA_PICKER_ID, MIC_PICKER_ID, banner, dialog, drawer, jobs, notice, panel, playerInfo, playerState, project, recent, recordStatus,
  session, settings, videoOnly,
} from "./stores";
import { PANEL_ITEMS } from "./menu";
import { locale, t } from "./i18n";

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
    // Windows Controlled folder access guards Videos and Documents (seen on winarm-laptop, 2026-12-17)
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
    action: SETTINGS_FIXES.includes(code) ? { labelKey: "error.openSettings", run: () => dialog.set("settings") } : undefined,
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
  dialog.set(null);
  panel.set("record");
  // the picker is in the drawer (Layout A): show it
  videoOnly.set(false);
  drawer.update((d) => ({ ...d, open: true }));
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
  if (p) await show(p);
}

/** At most this many projects in File › Open Recent (as `MAX_RECENT` in menu.rs). */
export const MAX_RECENT = 8;

// A click on File › Open Recent can arrive before the list is first loaded: it waits for it.
let recentLoaded!: () => void;
let recentLoad: Promise<void> = new Promise((r) => (recentLoaded = r));

/** Fill File › Open Recent from the project index: folders still there, newest first. */
export async function refreshRecent() {
  const load = (async () => {
    const list = ((await attempt(api.projectList())) ?? []).filter((e) => e.exists).slice(0, MAX_RECENT);
    // a blank name (a hand-edited project.json) would be refused by the menu: use the folder's
    const names = list.map((e) => e.name.trim() || nameFromPath(e.path) || "Project");
    await api.menuUpdate({ recent: names }).catch(() => {});
    recent.set(list);
  })();
  recentLoad = load;
  await load;
  recentLoaded();
}

/** File › Open Recent › entry `n`. */
export async function openRecent(n: number) {
  await recentLoad;
  const e = get(recent)[n];
  if (e) await openProject(e.path);
}

/** File › Open…: pick a project folder. */
export async function openFolder() {
  const d = await attempt(open({ directory: true, multiple: false }));
  if (typeof d === "string") await openProject(d);
}

/** True until the launch has decided what to show (the last project reopened, or none): the
 *  empty window says nothing meanwhile, and menu commands wait for it (review I-1). */
export const starting = writable(true);
let started!: () => void;
const startup = new Promise<void>((r) => (started = r));

/** At launch: the project that was open when the app last ran. One that no longer opens is
 *  forgotten (the error is shown) and the window stays empty. */
export async function reopenLast() {
  try {
    const path = await api.projectLast().catch(() => null);
    if (!path) return;
    const p = await attempt(api.projectOpen(path));
    if (p) await show(p);
    else await api.projectClose().catch(() => {});
  } finally {
    starting.set(false);
    started();
  }
}

/** Make `p` the open project: the workspace (the drawer keeps its last panel), its video in
 *  the player. */
async function show(p: Project) {
  project.set(p);
  playerInfo.set(null);
  playerState.set(null);
  session.set(p.sessions.at(-1) ?? "");
  dialog.set(null);
  videoOnly.set(false);
  const info = await attempt(api.playerOpen(p.path));
  if (info) playerInfo.set(info);
  await refreshRecent();
}

export const VIDEO_EXTENSIONS = ["mp4", "mkv", "mov", "webm", "avi", "m4v"];

/** A project from the video at `source`, opened. */
export async function createProject(source: string, name: string, onError: (e: unknown) => void = showError) {
  let p: Project | undefined;
  try {
    p = await api.projectCreate(source, name.trim() || "Project");
  } catch (e) {
    onError(e);
    return;
  }
  await show(p);
}

/** File › New project: the wizard (video, devices, create). */
export function newProject() {
  dialog.set("new");
}

/** Pick a video file to react to (null when the dialog is cancelled). */
export async function chooseVideo(): Promise<string | null> {
  const f = await attempt(open({ multiple: false, directory: false, filters: [{ name: get(t)("projects.video"), extensions: VIDEO_EXTENSIONS }] }));
  return typeof f === "string" ? f : null;
}

/** A project name from a video path: the file name without its extension. */
export function nameFromPath(path: string): string {
  return path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? "";
}

/** File › Close project: the empty window, and no project at the next launch (refused while
 *  recording). */
export async function closeProject() {
  if (get(recording)) {
    banner.set({ titleKey: "error.stopRecordingFirst", detail: "" });
    return;
  }
  if (get(previewing)) await previewStop();
  if (get(playerState)?.playing) await player({ type: "Pause" });
  project.set(null);
  playerInfo.set(null);
  playerState.set(null);
  session.set("");
  await attempt(api.projectClose());
}

export async function duplicateProject() {
  const p = get(project);
  if (!p) return;
  const name = get(t)("projects.copyName", { name: p.name });
  if (await attempt(api.projectDuplicate(p.path, name))) {
    notice.set(get(t)("projects.duplicated", { name }));
    await refreshRecent();
  }
}

export async function archiveProject(includeSource = false) {
  const p = get(project);
  if (!p) return;
  const out = await attempt(save({ defaultPath: `${p.name}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] }));
  if (typeof out !== "string") return;
  notice.set(get(t)("projects.archiving"));
  const r = await attempt(api.projectArchive(p.path, out, includeSource));
  notice.set(r ? get(t)("projects.archived", { files: r.files, mb: (r.bytes / 1e6).toFixed(1), path: out }) : "");
}

/** File › Restore from archive: restore, then show the projects list. */
export async function restoreProject() {
  const zip = await attempt(open({ multiple: false, directory: false, filters: [{ name: "Zip", extensions: ["zip"] }] }));
  if (typeof zip !== "string") return;
  if (await attempt(api.projectRestore(zip))) {
    dialog.set("projects");
    await refreshRecent();
  }
}

export async function cancelAllJobs() {
  for (const j of get(jobs).filter((j) => j.state === "running")) await attempt(api.jobCancel(j.id));
}

/** Save one change to the settings (and apply the language). */
export async function updateSettings(over: Partial<Settings>) {
  const next = { ...get(settings), ...over };
  if ((await attempt(api.settingsSet(next))) === undefined) return;
  settings.set(next);
  locale.set(next.language);
}

/** A click on a menu item (menu://command); one given while the app starts waits for it. */
export async function runMenu(id: string) {
  await startup;
  const p = get(project);
  if (id.startsWith("file.recent.")) {
    if (!get(recording)) void openRecent(Number(id.slice("file.recent.".length)));
    return;
  }
  const to = PANEL_ITEMS[id];
  if (to) {
    if (p) {
      dialog.set(null);
      panel.set(to);
      // a panel chosen from the menu shows: open the drawer and the controls
      drawer.update((d) => ({ ...d, open: true }));
      videoOnly.set(false);
    }
    return;
  }
  const s = get(settings);
  const actions: Record<string, () => unknown> = {
    "file.new": newProject,
    "file.open": openFolder,
    "file.manage": () => dialog.set("projects"),
    "file.close": closeProject,
    "file.duplicate": duplicateProject,
    "file.archive": () => archiveProject(false),
    "file.restore": restoreProject,
    "view.fullscreen": toggleFullscreen,
    "view.panels": () => p && drawer.update((d) => ({ ...d, open: !d.open })),
    "view.videoOnly": () => p && videoOnly.update((v) => !v),
    "record.preview": () => (get(previewing) ? previewStop() : previewStart()),
    "record.toggle": () => p && recordToggle(),
    "record.pause": sessionPause,
    "record.play": () => p && playPause(),
    "jobs.transcribe": () => p && get(session) && transcribeSession(get(session), s.transcribe_model, s.transcribe_language ?? "auto"),
    "jobs.cancelAll": cancelAllJobs,
    "options.preferences": () => dialog.set("settings"),
    "options.advanced": () => updateSettings({ advanced: !s.advanced }),
    "options.autoTranscribe": () => updateSettings({ auto_transcribe: !s.auto_transcribe }),
    "options.themeSystem": () => updateSettings({ theme: "system" }),
    "options.themeLight": () => updateSettings({ theme: "light" }),
    "options.themeDark": () => updateSettings({ theme: "dark" }),
    "help.shortcuts": () => dialog.set("shortcuts"),
    "help.about": () => dialog.set("about"),
  };
  void actions[id]?.();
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
  session.set(id);
  // spec §11: post-recording transcription is the default mode
  const s = get(settings);
  if (s.auto_transcribe) await transcribeSession(id, s.transcribe_model, s.transcribe_language ?? "auto");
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

/** Run a keyboard command (with a project open and no dialog over it; Esc anywhere). */
export function runCommand(c: Command) {
  if (c === "exitFullscreen") {
    void exitFullscreen();
    return;
  }
  if (get(dialog) || !get(project)) return;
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
    videoOnly: () => videoOnly.update((v) => !v),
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
