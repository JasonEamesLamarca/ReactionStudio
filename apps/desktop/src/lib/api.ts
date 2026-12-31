// Typed calls to the Rust backend (apps/desktop/src-tauri/src/commands) and its events.
// Video frames never pass through here: the native stage paints them (spec §3).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export const API_ERROR_CODES = ["invalid", "io", "processing", "cancelled", "busy", "model_missing", "folder_blocked"] as const;
/** Whisper models offered in the UI (the catalog in rs-transcribe's models.toml has these). */
export const WHISPER_MODELS = ["tiny", "base", "small"];
/** The model choice that lets the app pick the best installed model for this computer. */
export const AUTO_MODEL = "auto";
/** One catalogue model as this computer runs it (rs-transcribe `bench::ModelSpeed`). */
export type ModelSpeed = {
  name: string; rank: number; installed: boolean; multilingual: boolean; size_bytes: number;
  /** Seconds of speech per second of work; null when nothing has been measured. */
  speed: number | null;
  /** false: `speed` is an estimate from another model's measurement. */
  measured: boolean; fits_memory: boolean; meets_target: boolean;
};
export type ModelsStatus = {
  dir: string;
  recommendation: { recommended: string; reason: string; target_speed: number; threads: number; memory_available: number | null; models: ModelSpeed[] };
  measured_any: boolean;
};
export type ApiErrorCode = (typeof API_ERROR_CODES)[number];
export type ApiError = { code: string; message: string };
/** New menu labels and states, by menu item id (all optional). */
export type MenuUpdate = { labels?: Record<string, string>; enabled?: Record<string, boolean>; checked?: Record<string, boolean>; recent?: string[] };

function isApiError(e: unknown): e is ApiError {
  return typeof e === "object" && e !== null && typeof (e as ApiError).code === "string" && typeof (e as ApiError).message === "string";
}

/** Any thrown value as an ApiError; the message is kept for the details fold. */
export function toApiError(e: unknown): ApiError {
  if (isApiError(e)) return { code: e.code, message: e.message };
  if (e instanceof Error) return { code: "unknown", message: e.message };
  return { code: "unknown", message: String(e) };
}

/** The i18n key of the user-facing message for an error. */
export function errorKey(e: unknown): string {
  const code = isApiError(e) ? e.code : "";
  return (API_ERROR_CODES as readonly string[]).includes(code) ? `error.${code}` : "error.unknown";
}

export type Corner = "TopLeft" | "TopRight" | "BottomLeft" | "BottomRight";
export type PipPos = { Corner: Corner } | { Custom: { x_frac: number; y_frac: number } };
export type PipShape = "Rect" | { Rounded: { radius_frac: number } } | "Circle";
export type Border = { width_px: number; rgb: [number, number, number] };
export type Crop = { zoom: number; cx: number; cy: number };
export type Pip = {
  pos: PipPos;
  width_frac: number;
  margin_px: number;
  opacity: number;
  shape?: PipShape;
  border?: Border | null;
  shadow?: boolean;
  crop?: Crop;
};
export type Layout = { Pip: Pip } | "SideBySide" | "Split" | "ReactionOnly" | "OriginalOnly";
export type LayoutPreset = { name: string; layout: Layout };
export type ExportSettings = {
  container: "Mp4" | "Mkv";
  crf: number;
  preset: string;
  max_height: number | null;
  layout: Layout;
  mix: MixSettings;
  encoder?: EncoderChoice;
  /** Paint the subtitles into the picture instead of adding a subtitle track. Missing in older projects. */
  burn_subtitles?: boolean;
};
/** The export mix (rs-export MixSettings): levels in dB, times in ms. */
export type MixSettings = {
  duck: { attenuation_db: number; attack_ms: number; release_ms: number };
  vad: { threshold_db: number; min_speech_ms: number; hangover_ms: number };
  loudness: { lufs: number; true_peak_dbtp: number };
  commentary_gain_db: number;
  original_gain_db: number;
  voice: VoiceSettings;
};
/** rs-audio VoiceSettings: the commentary voice chain (spec §9). */
export type VoiceSettings = {
  enabled: boolean;
  highpass: boolean;
  echo_cancel: boolean;
  noise_reduction: boolean;
  noise_reduction_db: number;
  eq: { low_db: number; presence_db: number; high_db: number };
  agc: boolean;
  agc_params: { target_db: number; min_gain_db: number; max_gain_db: number; max_slew_db_per_s: number };
  compressor: boolean;
  compressor_params: { threshold_db: number; ratio: number; attack_ms: number; release_ms: number; knee_db: number };
};
export type PreviewPart = "Mixed" | "Commentary" | "Original";
export type MixPreview = { from_ms: number; len_ms: number; levels: [number, number, number]; needs_headphones: boolean };
export type EncoderChoice = "Auto" | "Software" | { Named: string };
export type EncoderInfo = { name: string; kind: string; usable: boolean; detail: string };
export type Project = { id: string; name: string; path: string; source: string; sessions: string[]; export: ExportSettings };
export type ProjectEntry = { id: string; name: string; path: string; updated_utc: number; exists: boolean };
export type PlayerInfo = { duration_ms: number; audio_tracks: number[]; subtitle_tracks: number[] };
export type PlayerState = {
  playing: boolean;
  rate: number;
  position_ms: number;
  duration_ms: number;
  ended: boolean;
  volume: number;
  audio_track: number | null;
  subtitle_track: number | null;
  subtitle_text: string | null;
};
export type PlayerCmd =
  | { type: "Play" }
  | { type: "Pause" }
  | { type: "Seek"; to_ms: number }
  | { type: "Rate"; r: number }
  | { type: "Step"; n: number }
  | { type: "Volume"; v: number }
  | { type: "Audio"; idx: number | null }
  | { type: "Subtitle"; idx: number | null };
export type Camera = { id: string; name: string; formats: { width: number; height: number; fps: number }[] };
export type Mic = { id: string; name: string; default: boolean };
export type Devices = { cameras: Camera[]; mics: Mic[]; warnings: string[] };
export type RecordStatus = {
  state: "previewing" | "starting" | "recording" | "paused" | "stopped" | "failed";
  error: string | null;
  elapsed_ms: number;
  camera_frames: number;
  dropped_frames: number;
  mic_peak_db: number;
  /** Microphone samples at full scale so far (spec §9 clipping detection). */
  mic_clipped?: number;
  free_bytes: number;
  camera_ok: boolean;
  mic_ok: boolean;
};
export type ExportKind =
  | { type: "Reaction" }
  | { type: "Combined" }
  | { type: "AudioTracks" }
  | { type: "Subtitles"; format: "srt" | "vtt" | "ass" };

/** Nanoseconds on the session clock. */
export type Cue = { start: number; end: number; text: string };
export type SubtitleStyle = {
  font: string;
  size: number;
  rgb: [number, number, number];
  background: [number, number, number] | null;
  opacity: number;
  align: "Bottom" | "Middle" | "Top";
  outline: number;
  margin_v: number;
};
export type CueDoc = { version: number; language: string | null; cues: Cue[]; style: SubtitleStyle; edited: boolean };
export type EditOp =
  | { op: "SetText"; index: number; text: string }
  | { op: "SetTimes"; index: number; start: number; end: number }
  | { op: "Split"; index: number; at: number }
  | { op: "Merge"; index: number }
  | { op: "Delete"; index: number }
  | { op: "ReplaceAll"; find: string; replace: string; case_sensitive: boolean }
  | { op: "SetLanguage"; language: string | null }
  | { op: "Regenerate"; from: number; to: number }
  | { op: "RegenerateAll" };
export type Settings = {
  theme: "system" | "light" | "dark";
  language: string;
  advanced: boolean;
  models_dir: string | null;
  model_download: boolean;
  /** Missing in settings saved before Plan 4. */
  layout_presets?: LayoutPreset[];
  /** Transcribe each recording when it stops (default true). */
  auto_transcribe: boolean;
  transcribe_model: string;
  /** Where new projects go; null = ReactionStudio in the Videos folder. */
  projects_dir: string | null;
  /** Language of the commentary for transcription: "auto" or a two-letter code. Missing in older settings. */
  transcribe_language?: string;
  /** Interface text size in percent of the system default (75, 85 or 100). Missing in older settings. */
  ui_scale?: number;
};
/** `transcribe_language` value: Whisper detects the language. */
export const AUTO_LANGUAGE = "auto";
/** Commentary languages offered (ISO 639-1 code, own name); Whisper knows all of them. */
export const COMMENTARY_LANGUAGES: [string, string][] = [
  ["ca", "Català"], ["es", "Español"], ["en", "English"], ["fr", "Français"], ["de", "Deutsch"],
  ["it", "Italiano"], ["pt", "Português"], ["gl", "Galego"], ["eu", "Euskara"], ["nl", "Nederlands"],
];
export const UI_SCALES = [75, 85, 100];
export type JobProgress = { id: string; fraction: number; stage: string };
export type JobDone = { id: string; outputs: string[] };
export type JobFailed = { id: string; error: ApiError };

export const api = {
  uiReady: () => invoke<void>("ui_ready"),
  stageShow: (visible: boolean) => invoke<void>("stage_show", { visible }),
  /** How tall (CSS px) the page under the stage is; the stage takes the rest (Layout A). */
  stagePanel: (height: number) => invoke<void>("stage_panel", { height }),
  menuUpdate: (update: MenuUpdate) => invoke<void>("menu_update", { update }),
  projectList: () => invoke<ProjectEntry[]>("project_list"),
  projectCreate: (sourcePath: string, name: string) => invoke<Project>("project_create", { sourcePath, name }),
  projectOpen: (path: string) => invoke<Project>("project_open", { path }),
  /** The project to reopen at launch, or null. */
  projectLast: () => invoke<string | null>("project_last"),
  /** File › Close: start without a project next time. */
  projectClose: () => invoke<void>("project_close"),
  projectDuplicate: (path: string, name: string) => invoke<ProjectEntry[]>("project_duplicate", { path, name }),
  projectArchive: (path: string, out: string, includeSource: boolean) =>
    invoke<{ files: number; bytes: number }>("project_archive", { path, out, includeSource }),
  projectRestore: (zip: string) => invoke<ProjectEntry[]>("project_restore", { zip }),
  projectSettingsSet: (exp: ExportSettings) => invoke<Project>("project_settings_set", { export: exp }),
  mixPreview: (session: string, atMs: number, part: PreviewPart) => invoke<MixPreview>("mix_preview", { session, atMs, part }),
  mixPreviewStop: () => invoke<null>("mix_preview_stop"),
  playerOpen: (project: string) => invoke<PlayerInfo>("player_open", { project }),
  playerCmd: (cmd: PlayerCmd) => invoke<PlayerState>("player_cmd", { cmd }),
  devicesList: () => invoke<Devices>("devices_list"),
  encodersList: () => invoke<EncoderInfo[]>("encoders_list"),
  previewStart: (args: { camera: string | null; mic: string | null; gain_db: number }) => invoke<void>("preview_start", { args }),
  previewStop: () => invoke<void>("preview_stop"),
  recordStart: (args: { camera: string | null; mic: string | null; gain_db: number; mirror: boolean }) =>
    invoke<string>("record_start", { args }),
  recordPause: () => invoke<void>("record_pause"),
  recordResume: () => invoke<void>("record_resume"),
  recordStop: () => invoke<string>("record_stop"),
  recordCancel: () => invoke<void>("record_cancel"),
  /** `subtitles` false: no subtitles burned in even when the session has a transcript. */
  exportStart: (kind: ExportKind, session: string, outDir: string, subtitles = true) =>
    invoke<string>("export_start", { kind, session, outDir, subtitles }),
  transcribeStart: (session: string, model: string, language: string) =>
    invoke<string>("transcribe_start", { session, model, language }),
  jobCancel: (id: string) => invoke<void>("job_cancel", { id }),
  subtitlesGet: (session: string) => invoke<CueDoc>("subtitles_get", { session }),
  subtitlesEdit: (session: string, op: EditOp) => invoke<CueDoc>("subtitles_edit", { session, op }),
  subtitlesStyleSet: (session: string, style: SubtitleStyle) =>
    invoke<CueDoc>("subtitles_style_set", { session, style }),
  settingsGet: () => invoke<Settings>("settings_get"),
  settingsSet: (settings: Settings) => invoke<Settings>("settings_set", { settings }),
  appLogPath: () => invoke<string>("app_log_path"),
  /** Installed models and the recommendation from saved measurements (never measures). */
  modelsStatus: () => invoke<ModelsStatus>("models_status"),
  /** Measure the installed models (a job). */
  modelsMeasure: () => invoke<string>("models_measure"),
  /** Download and verify one model (a job). */
  modelInstall: (name: string) => invoke<string>("model_install", { name }),
};

export type Events = {
  "player://state": PlayerState;
  "record://status": RecordStatus;
  "job://progress": JobProgress;
  "job://done": JobDone;
  "job://failed": JobFailed;
  /** Id of the clicked menu item (ADR-0010). */
  "menu://command": string;
};

export function on<K extends keyof Events>(name: K, cb: (p: Events[K]) => void): Promise<UnlistenFn> {
  return listen<Events[K]>(name, (e) => cb(e.payload));
}
