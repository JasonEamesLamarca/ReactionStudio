<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { LANGUAGE_NAMES, LOCALES, locale, t } from "../i18n";
  import { WHISPER_MODELS, api, type Settings } from "../api";
  import { attempt, chooseProjectsFolder } from "../controller";
  import { settings } from "../stores";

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
</script>

<h1>{$t("settings.heading")}</h1>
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
      {#each WHISPER_MODELS as m (m)}<option value={m}>{m}</option>{/each}
    </select>
  </label>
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
