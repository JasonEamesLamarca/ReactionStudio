// Mocked Tauri IPC for browser tests: installs the same window internals as
// `@tauri-apps/api/mocks` before the app loads, so the production bundle carries no test code.
// Commands answer from `window.__responses` (an object of name -> value, or {__error: ApiError});
// `window.__calls` records every command; `window.__emit(name, payload)` sends an event.
import type { Page } from "@playwright/test";

export type Call = { cmd: string; args: Record<string, unknown> };

export const project = {
  id: "11111111-1111-4111-8111-111111111111",
  name: "Demo",
  path: "/home/u/ReactionStudio/Demo",
  source: "/home/u/clip.mp4",
  sessions: ["22222222-2222-4222-8222-222222222222"],
  export: {
    container: "Mp4",
    crf: 20,
    preset: "medium",
    max_height: null,
    layout: { Pip: { pos: { Corner: "BottomRight" }, width_frac: 0.25, margin_px: 24, opacity: 1.0 } },
    mix: {
      duck: { attenuation_db: 18, attack_ms: 120, release_ms: 600 },
      vad: { threshold_db: -45, min_speech_ms: 200, hangover_ms: 300 },
      loudness: { lufs: -16, true_peak_dbtp: -1 },
      commentary_gain_db: 0,
      original_gain_db: -6,
      voice: {
        enabled: true,
        highpass: true,
        echo_cancel: true,
        noise_reduction: true,
        noise_reduction_db: 12,
        eq: { low_db: 0, presence_db: 0, high_db: 0 },
        agc: true,
        agc_params: { target_db: -20, min_gain_db: -12, max_gain_db: 24, max_slew_db_per_s: 3 },
        compressor: true,
        compressor_params: { threshold_db: -12, ratio: 3, attack_ms: 10, release_ms: 150, knee_db: 6 },
      },
    },
  },
};

export const mixPreview = { from_ms: 0, len_ms: 8000, levels: [-14, -9, -6], needs_headphones: false };

export const status = (over: Record<string, unknown> = {}) => ({
  state: "recording",
  error: null,
  elapsed_ms: 0,
  camera_frames: 0,
  dropped_frames: 0,
  mic_peak_db: -20,
  free_bytes: 50e9,
  camera_ok: true,
  mic_ok: true,
  ...over,
});

export const subtitleDoc = {
  version: 1,
  language: "en",
  edited: false,
  cues: [
    { start: 1_000_000_000, end: 2_000_000_000, text: "first line" },
    { start: 2_500_000_000, end: 4_000_000_000, text: "second line" },
  ],
  style: {
    font: "Arial", size: 16, rgb: [255, 255, 255], background: null, opacity: 1, align: "Bottom", outline: 1, margin_v: 10,
  },
};

/** Settings' model status: `tiny` installed and measured, `base` recommended from an estimate
 * (`baseInstalled` false) or installed and measured (true). */
export function modelsStatus(baseInstalled: boolean) {
  const m = (name: string, rank: number, installed: boolean, speed: number, measured: boolean) => ({
    name, rank, installed, multilingual: true, size_bytes: 1, speed, measured, fits_memory: true, meets_target: speed >= 2,
  });
  return {
    dir: "/home/u/.cache/reactionstudio/models",
    measured_any: true,
    recommendation: {
      recommended: "base", reason: "", target_speed: 2, threads: 8, memory_available: null,
      models: [m("tiny", 1, true, 9.2, true), m("base", 2, baseInstalled, 4.1, baseInstalled), m("small", 3, false, 1.3, false)],
    },
  };
}

export const baseResponses: Record<string, unknown> = {
  settings_get: { theme: "system", language: "en", advanced: true, models_dir: null, model_download: false, layout_presets: [], auto_transcribe: true, transcribe_model: "base", projects_dir: null },
  settings_set: null,
  app_log_path: "/home/u/.local/share/reactionstudio/logs/reactionstudio.log",
  models_status: modelsStatus(false),
  models_measure: "job-3",
  model_install: "job-4",
  project_list: [{ id: project.id, name: project.name, path: project.path, updated_utc: 0, exists: true }],
  project_open: project,
  project_last: null,
  project_close: null,
  project_settings_set: project,
  mix_preview: mixPreview,
  mix_preview_stop: null,
  player_open: { duration_ms: 60000, audio_tracks: [1], subtitle_tracks: [] },
  player_state: {
    playing: false, rate: 1, position_ms: 0, duration_ms: 60000, ended: false, volume: 1,
    audio_track: 1, subtitle_track: null, subtitle_text: null,
  },
  encoders_list: [
    { name: "h264_nvenc", kind: "Nvenc", usable: true, detail: "" },
    { name: "h264_vaapi", kind: "Vaapi", usable: false, detail: "no /dev/dri render node" },
    { name: "libx264", kind: "Software", usable: true, detail: "" },
  ],
  devices_list: {
    cameras: [{ id: "/dev/video0", name: "Integrated Camera", formats: [] }, { id: "/dev/video2", name: "USB Camera", formats: [] }],
    mics: [{ id: "alsa:default", name: "Default", default: true }],
    warnings: [],
  },
  preview_start: null,
  preview_stop: null,
  stage_show: null,
  stage_panel: null,
  ui_ready: null,
  record_start: "33333333-3333-4333-8333-333333333333",
  record_stop: "33333333-3333-4333-8333-333333333333",
  record_pause: null,
  record_resume: null,
  record_cancel: null,
  export_start: "job-1",
  subtitles_get: subtitleDoc,
  subtitles_edit: subtitleDoc,
  subtitles_style_set: subtitleDoc,
  transcribe_start: "job-2",
  job_cancel: null,
  menu_update: null,
  "plugin:app|version": "0.1.0",
};

export async function mockTauri(page: Page, overrides: Record<string, unknown> = {}) {
  await page.addInitScript((responses) => {
    type Cb = (d: unknown) => void;
    const w = window as unknown as Record<string, unknown>;
    const callbacks = new Map<number, Cb>();
    const listeners = new Map<string, number[]>();
    let next = 1;
    const calls: unknown[] = [];
    w.__calls = calls;
    w.__responses = responses;
    w.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback(cb: Cb, once = false) {
        const id = next++;
        callbacks.set(id, (d) => {
          if (once) callbacks.delete(id);
          cb?.(d);
        });
        return id;
      },
      unregisterCallback(id: number) {
        callbacks.delete(id);
      },
      runCallback(id: number, d: unknown) {
        callbacks.get(id)?.(d);
      },
      callbacks,
      convertFileSrc: (p: string) => p,
      async invoke(cmd: string, args: Record<string, unknown>) {
        if (cmd === "plugin:event|listen") {
          const l = listeners.get(args.event as string) ?? [];
          l.push(args.handler as number);
          listeners.set(args.event as string, l);
          return args.handler;
        }
        if (cmd === "plugin:event|unlisten") {
          const l = listeners.get(args.event as string) ?? [];
          listeners.set(args.event as string, l.filter((h) => h !== args.eventId));
          return null;
        }
        calls.push({ cmd, args });
        // a held command answers only when the test releases it (see `hold`)
        const held = w.__held as Map<string, () => void> | undefined;
        if (held?.has(cmd)) await new Promise<void>((go) => held.set(cmd, go));
        const r = (w.__responses as Record<string, unknown>)[cmd];
        if (r && typeof r === "object" && "__error" in (r as object)) throw (r as { __error: unknown }).__error;
        return r === undefined ? null : structuredClone(r);
      },
    };
    w.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener(_e: string, id: number) {
        callbacks.delete(id);
      },
    };
    w.__listening = (event: string) => (listeners.get(event) ?? []).length > 0;
    w.__emit = (event: string, payload: unknown) => {
      for (const h of listeners.get(event) ?? []) callbacks.get(h)?.({ event, id: h, payload });
    };
  }, { ...baseResponses, ...overrides });
}

export async function emit(page: Page, event: string, payload: unknown) {
  await page.evaluate(([e, p]) => (window as unknown as { __emit: (e: string, p: unknown) => void }).__emit(e as string, p), [event, payload]);
}

/** Click a menu item: menu://command once the app listens for it. */
export async function menu(page: Page, id: string) {
  await page.waitForFunction(() => (window as unknown as { __listening: (e: string) => boolean }).__listening("menu://command"));
  await emit(page, "menu://command", id);
}

/** Make `cmd` wait until `release(page, cmd)` (call before page.goto). */
export async function hold(page: Page, cmd: string) {
  await page.addInitScript((c) => {
    const w = window as unknown as { __held?: Map<string, () => void> };
    w.__held ??= new Map();
    w.__held.set(c, () => {});
  }, cmd);
}

/** Let a held command answer. */
export async function release(page: Page, cmd: string) {
  await page.evaluate((c) => {
    const held = (window as unknown as { __held: Map<string, () => void> }).__held;
    const go = held.get(c);
    held.delete(c);
    go?.();
  }, cmd);
}

export async function calls(page: Page, cmd: string): Promise<Call[]> {
  const all = (await page.evaluate(() => (window as unknown as { __calls: Call[] }).__calls)) as Call[];
  return all.filter((c) => c.cmd === cmd);
}

/** Show a panel: open the drawer if it is closed (Layout A), then choose the tab. */
export async function openPanel(page: Page, name: string) {
  if ((await page.getByRole("tablist").count()) === 0) await page.getByRole("button", { name: "Panels", exact: true }).click();
  await page.getByRole("tab", { name }).click();
}

/** Start the app and open the Demo project (File › Open Recent, first entry). */
export async function openDemo(page: Page) {
  await page.goto("/");
  await menu(page, "file.recent.0");
  await page.getByRole("region", { name: "Controls" }).waitFor();
}

/** File › New… with the wizard: the video picked by the mocked file dialog, the devices step
 *  passed, then Create and open. */
export async function wizardCreate(page: Page, name?: string) {
  await menu(page, "file.new");
  const dlg = page.getByRole("dialog", { name: "New project" });
  await dlg.getByRole("button", { name: "Choose video…" }).click();
  if (name !== undefined) await dlg.getByLabel("Project name").fill(name);
  await dlg.getByRole("button", { name: "Next" }).click();
  await dlg.getByRole("button", { name: "Next" }).click();
  await dlg.getByRole("button", { name: "Create and open" }).click();
}
