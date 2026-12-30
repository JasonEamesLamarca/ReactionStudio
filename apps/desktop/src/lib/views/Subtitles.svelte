<script lang="ts">
  // Subtitles panel: transcribe a recording, then edit and style its cues.
  import { t } from "../i18n";
  import { AUTO_MODEL, WHISPER_MODELS } from "../api";
  import { transcribeSession } from "../controller";
  import { project, session, settings } from "../stores";
  import SessionPicker from "../components/SessionPicker.svelte";
  import SubtitleEditor from "../components/SubtitleEditor.svelte";

  let model = $state($settings.transcribe_model);
  let language = $state("auto");
</script>

{#if !$project || $project.sessions.length === 0}
  <p>{$t("export.noSessions")}</p>
{:else}
  <div class="row">
    <SessionPicker />
    <label>Whisper
      <select bind:value={model}><option value={AUTO_MODEL}>{$t("settings.modelAuto")}</option>{#each WHISPER_MODELS as m (m)}<option value={m}>{m}</option>{/each}</select>
    </label>
    <label>{$t("settings.language")}
      <select bind:value={language}>
        <option value="auto">auto</option>
        {#each ["en", "es", "ca", "fr"] as l (l)}<option value={l}>{l}</option>{/each}
      </select>
    </label>
    <button type="button" disabled={!$session} onclick={() => transcribeSession($session, model, language)}>{$t("export.transcribe")}</button>
  </div>
  {#if $session}{#key $session}<SubtitleEditor session={$session} />{/key}{/if}
{/if}

<style>
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
</style>
