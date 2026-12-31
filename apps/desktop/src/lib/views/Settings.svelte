<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { LANGUAGE_NAMES, LOCALES, locale, t } from "../i18n";
  import { AUTO_MODEL, UI_SCALES, WHISPER_MODELS, api, type ModelsStatus, type Settings } from "../api";
  import { attempt, chooseProjectsFolder } from "../controller";
  import { jobs, settings } from "../stores";
  import CommentaryLanguage from "../components/CommentaryLanguage.svelte";

  async function update(over: Partial<Settings>) {
    const next = { ...$settings, ...over };
    const r = await attempt(api.settingsSet(next));
    if (r === undefined) return;
    settings.set(next);
    locale.set(next.language);
  }

  // the log file helps with problem reports (owner, 2026-12-17)
  let logPath = $state("");
  $effect(() => {
    api.appLogPath().then((p) => (logPath = p)).catch(() => {});
  });

  async function chooseModels() {
    const d = await attempt(open({ directory: true, multiple: false }));
    if (typeof d === "string") update({ models_dir: d });
  }

  // which model suits this computer (measured by the app, see `reactionstudio models recommend`)
  let models = $state<ModelsStatus | null>(null);
  /** Measure and install jobs started here; the status is read again when one ends. */
  let pending = $state<string[]>([]);
  const recommended = $derived(models?.recommendation.models.find((m) => m.name === models?.recommendation.recommended) ?? null);
  const busy = $derived(pending.length > 0);
  function loadModels() {
    api.modelsStatus().then((m) => (models = m)).catch(() => {});
  }
  $effect(() => {
    // the folder decides what is installed
    void $settings.models_dir;
    loadModels();
  });
  $effect(() => {
    const ended = pending.filter((id) => $jobs.some((j) => j.id === id && j.state !== "running"));
    if (ended.length > 0) {
      pending = pending.filter((id) => !ended.includes(id));
      loadModels();
    }
  });
  async function startJob(p: Promise<string>, label: string) {
    const id = await attempt(p);
    if (!id) return;
    jobs.update((js) => [...js, { id, label, fraction: 0, stage: "", state: "running" }]);
    pending = [...pending, id];
  }
</script>

<div class="form">
  <label>{$t("settings.theme")}
    <select value={$settings.theme} onchange={(e) => update({ theme: (e.currentTarget as HTMLSelectElement).value as Settings["theme"] })}>
      <option value="system">{$t("settings.themeSystem")}</option>
      <option value="light">{$t("settings.themeLight")}</option>
      <option value="dark">{$t("settings.themeDark")}</option>
    </select>
  </label>
  <label>{$t("settings.language")}
    <select value={$settings.language} onchange={(e) => update({ language: (e.currentTarget as HTMLSelectElement).value })}>
      {#each LOCALES as l (l)}<option value={l} lang={l}>{LANGUAGE_NAMES[l]}</option>{/each}
    </select>
  </label>
  <label>{$t("settings.uiScale")}
    <select data-testid="ui-scale" value={String($settings.ui_scale ?? 75)} onchange={(e) => update({ ui_scale: Number((e.currentTarget as HTMLSelectElement).value) })}>
      {#each UI_SCALES as s (s)}<option value={String(s)}>{$t("settings.uiScale" + s)}</option>{/each}
    </select>
  </label>
  <label><input type="checkbox" checked={$settings.advanced} onchange={(e) => update({ advanced: (e.currentTarget as HTMLInputElement).checked })} /> {$t("settings.advanced")}</label>
  <div class="row">
    <span>{$t("settings.modelsDir")}: {$settings.models_dir ?? $t("settings.modelsDefault")}</span>
    <button type="button" onclick={chooseModels}>{$t("export.chooseFolder")}</button>
    {#if $settings.models_dir}<button type="button" onclick={() => update({ models_dir: null })}>{$t("settings.modelsDefault")}</button>{/if}
  </div>
  <label><input type="checkbox" checked={$settings.model_download} onchange={(e) => update({ model_download: (e.currentTarget as HTMLInputElement).checked })} /> {$t("settings.modelDownload")}</label>
  <div class="row">
    <span>{$t("settings.projectsDir")}: {$settings.projects_dir ?? $t("settings.projectsDefault")}</span>
    <button type="button" onclick={chooseProjectsFolder}>{$t("export.chooseFolder")}</button>
    {#if $settings.projects_dir}<button type="button" onclick={() => update({ projects_dir: null })}>{$t("settings.projectsDefault")}</button>{/if}
  </div>
  <label><input type="checkbox" checked={$settings.auto_transcribe} onchange={(e) => update({ auto_transcribe: (e.currentTarget as HTMLInputElement).checked })} /> {$t("settings.autoTranscribe")}</label>
  <label>{$t("settings.transcribeModel")}
    <select value={$settings.transcribe_model} onchange={(e) => update({ transcribe_model: (e.currentTarget as HTMLSelectElement).value })}>
      <option value={AUTO_MODEL}>{$t("settings.modelAuto")}</option>
      {#each WHISPER_MODELS as m (m)}<option value={m}>{m}</option>{/each}
    </select>
  </label>
  <div class="row"><CommentaryLanguage id="settings-commentary-language" value={$settings.transcribe_language ?? "auto"} onchange={(v) => update({ transcribe_language: v })} /></div>
  {#if models}
    <div class="row" data-testid="model-recommendation">
      {#if recommended && recommended.speed !== null}
        <span>{$t("settings.modelRecommended", { name: recommended.name, speed: recommended.speed.toFixed(1) })}{recommended.measured ? "" : $t("settings.modelEstimated")}</span>
      {:else}
        <span>{$t("settings.modelNotMeasured")}</span>
      {/if}
      {#if models.recommendation.models.some((m) => m.installed)}
        <button type="button" disabled={busy} onclick={() => startJob(api.modelsMeasure(), $t("settings.modelMeasure"))}>{$t("settings.modelMeasure")}</button>
      {/if}
      {#if recommended && !recommended.installed}
        <button type="button" disabled={busy} onclick={() => startJob(api.modelInstall(recommended.name), $t("settings.modelInstall", { name: recommended.name }))}>{$t("settings.modelInstall", { name: recommended.name })}</button>
      {/if}
    </div>
  {/if}
  {#if logPath}
    <p class="log">{$t("settings.logFile")}: <code data-testid="log-path">{logPath}</code></p>
  {/if}
</div>

<style>
  .form {
    display: grid;
    gap: 0.75rem;
    justify-items: start;
  }
  .log code {
    user-select: all;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
</style>
