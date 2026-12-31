<script lang="ts">
  // Subtitles panel: transcribe a recording, then edit and style its cues.
  import { t } from "../i18n";
  import { AUTO_MODEL, WHISPER_MODELS } from "../api";
  import { transcribeSession } from "../controller";
  import { project, session, settings } from "../stores";
  import CommentaryLanguage from "../components/CommentaryLanguage.svelte";
  import SessionPicker from "../components/SessionPicker.svelte";
  import SubtitleEditor from "../components/SubtitleEditor.svelte";

  let model = $state($settings.transcribe_model);
  let language = $state($settings.transcribe_language ?? "auto");
</script>

{#if !$project || $project.sessions.length === 0}
  <p>{$t("export.noSessions")}</p>
{:else}
  <div class="row">
    <SessionPicker />
    <label>Whisper
      <select bind:value={model}><option value={AUTO_MODEL}>{$t("settings.modelAuto")}</option>{#each WHISPER_MODELS as m (m)}<option value={m}>{m}</option>{/each}</select>
    </label>
    <span class="lang"><CommentaryLanguage id="subs-language" value={language} onchange={(v) => (language = v)} /></span>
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
