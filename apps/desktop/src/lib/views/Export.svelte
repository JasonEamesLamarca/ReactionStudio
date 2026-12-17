<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { t } from "../i18n";
  import { api, type EncoderChoice, type EncoderInfo, type ExportKind, WHISPER_MODELS } from "../api";
  import { attempt } from "../controller";
  import { jobs, project } from "../stores";
  import JobQueue from "../components/JobQueue.svelte";
  import SubtitleEditor from "../components/SubtitleEditor.svelte";

  const PRESETS = ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow"];
  const HEIGHTS = [2160, 1440, 1080, 720, 480];
  const MODELS = WHISPER_MODELS;
  const OUTPUTS: { key: string; kind: ExportKind }[] = [
    { key: "export.reaction", kind: { type: "Reaction" } },
    { key: "export.combined", kind: { type: "Combined" } },
    { key: "export.audioTracks", kind: { type: "AudioTracks" } },
    { key: "export.srt", kind: { type: "Subtitles", format: "srt" } },
    { key: "export.vtt", kind: { type: "Subtitles", format: "vtt" } },
    { key: "export.ass", kind: { type: "Subtitles", format: "ass" } },
  ];

  const sessions = $derived($project?.sessions ?? []);
  let session = $state("");
  let chosen = $state<Record<string, boolean>>({ "export.combined": true });
  let preset = $state($project?.export.preset ?? "medium");
  let maxHeight = $state($project?.export.max_height == null ? "" : String($project.export.max_height));
  let subtitles = $state(true);
  let outDir = $state($project ? `${$project.path}/exports` : "");
  let model = $state("base");
  let language = $state("auto");
  let encoders = $state<EncoderInfo[]>([]);
  const enc0 = $project?.export.encoder ?? "Auto";
  let encoder = $state(typeof enc0 === "string" ? enc0 : `Named:${enc0.Named}`);
  const hardware = $derived(encoders.filter((e) => e.usable && e.kind !== "Software"));

  $effect(() => {
    attempt(api.encodersList()).then((l) => {
      if (l) encoders = l;
    });
  });

  function encoderChoice(v: string): EncoderChoice {
    return v === "Auto" || v === "Software" ? v : { Named: v.slice("Named:".length) };
  }

  $effect(() => {
    if (!sessions.includes(session)) session = sessions[sessions.length - 1] ?? "";
  });

  async function chooseFolder() {
    const d = await attempt(open({ directory: true, multiple: false }));
    if (typeof d === "string") outDir = d;
  }

  // one export at a time from here: a second click must not start the same files again
  let starting = $state(false);
  const exporting = $derived(starting || $jobs.some((j) => j.kind === "export" && j.state === "running"));

  async function start() {
    if (exporting) return;
    starting = true;
    try {
      await startExports();
    } finally {
      starting = false;
    }
  }

  async function startExports() {
    const p = $project;
    if (!p || !session) return;
    const mh = maxHeight === "" ? null : Number(maxHeight);
    const enc = encoderChoice(encoder);
    if (p.export.preset !== preset || p.export.max_height !== mh || JSON.stringify(p.export.encoder ?? "Auto") !== JSON.stringify(enc)) {
      const r = await attempt(api.projectSettingsSet({ ...p.export, preset, max_height: mh, encoder: enc }));
      if (!r) return;
      project.set(r);
    }
    for (const o of OUTPUTS.filter((o) => chosen[o.key])) {
      const id = await attempt(api.exportStart(o.kind, session, outDir, subtitles));
      if (id) jobs.update((js) => [...js, { id, label: $t(o.key), fraction: 0, stage: "", state: "running", kind: "export" }]);
    }
  }

  async function transcribe() {
    if (!session) return;
    const id = await attempt(api.transcribeStart(session, model, language));
    if (id) jobs.update((js) => [...js, { id, label: $t("export.transcribe"), fraction: 0, stage: "", state: "running" }]);
  }
</script>

<h1>{$t("export.heading")}</h1>
{#if !$project || sessions.length === 0}
  <p>{$project ? $t("export.noSessions") : $t("studio.noProject")}</p>
{:else}
  <form class="wizard" onsubmit={(e) => { e.preventDefault(); start(); }}>
    <label>{$t("export.session")}
      <select bind:value={session}>
        {#each sessions as s, i (s)}<option value={s}>{i + 1}. {s.slice(0, 8)}</option>{/each}
      </select>
    </label>
    <fieldset>
      <legend>{$t("export.outputs")}</legend>
      {#each OUTPUTS as o (o.key)}
        <label><input type="checkbox" bind:checked={chosen[o.key]} /> {$t(o.key)}</label>
      {/each}
    </fieldset>
    <label>{$t("export.quality")}
      <select bind:value={preset}>{#each PRESETS as p (p)}<option value={p}>{p}</option>{/each}</select>
    </label>
    <label>{$t("export.encoder")}
      <select bind:value={encoder}>
        <option value="Auto">{$t("export.encoderAuto")}</option>
        <option value="Software">{$t("export.encoderSoftware")}</option>
        {#each hardware as e (e.name)}<option value={`Named:${e.name}`}>{e.name}</option>{/each}
      </select>
    </label>
    <label>{$t("export.maxHeight")}
      <select bind:value={maxHeight}>
        <option value="">{$t("export.original")}</option>
        {#each HEIGHTS as h (h)}<option value={String(h)}>{h}p</option>{/each}
      </select>
    </label>
    <label><input type="checkbox" bind:checked={subtitles} /> {$t("export.burnSubtitles")}</label>
    <div class="row">
      <label for="outdir">{$t("export.folder")}</label>
      <input id="outdir" bind:value={outDir} />
      <button type="button" onclick={chooseFolder}>{$t("export.chooseFolder")}</button>
    </div>
    <button type="submit" disabled={!Object.values(chosen).some(Boolean) || !outDir || exporting}>{$t("export.start")}</button>
  </form>
  <div class="row">
    <label>Whisper
      <select bind:value={model}>{#each MODELS as m (m)}<option value={m}>{m}</option>{/each}</select>
    </label>
    <label>{$t("settings.language")}
      <select bind:value={language}>
        <option value="auto">auto</option>
        {#each ["en", "es", "ca", "fr"] as l (l)}<option value={l}>{l}</option>{/each}
      </select>
    </label>
    <button type="button" onclick={transcribe}>{$t("export.transcribe")}</button>
  </div>
  {#if session}<SubtitleEditor {session} />{/if}
{/if}
<JobQueue />

<style>
  .wizard {
    display: grid;
    gap: 0.6rem;
    justify-items: start;
  }
  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    border: 1px solid var(--border);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
</style>
