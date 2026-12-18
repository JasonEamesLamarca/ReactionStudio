<script lang="ts">
  // The one window with a project open: transport, one panel at a time (tabs or the menu), and the
  // status line. The video is the native stage above this page (spec §3, ADR-0005).
  import { t } from "../i18n";
  import { panel, project, type Panel } from "../stores";
  import Transport from "../components/Transport.svelte";
  import RecordPanel from "../components/RecordPanel.svelte";
  import PipEditor from "../components/PipEditor.svelte";
  import AudioMixer from "../components/AudioMixer.svelte";
  import JobQueue from "../components/JobQueue.svelte";
  import JobBar from "../components/JobBar.svelte";
  import Export from "./Export.svelte";
  import Subtitles from "./Subtitles.svelte";

  const PANELS: Panel[] = ["record", "layout", "audio", "subtitles", "export", "jobs"];

  function onKey(e: KeyboardEvent) {
    // arrow keys move between the tabs (WAI-ARIA tabs pattern)
    const i = PANELS.indexOf($panel);
    const next = e.key === "ArrowRight" ? i + 1 : e.key === "ArrowLeft" ? i - 1 : e.key === "Home" ? 0 : e.key === "End" ? PANELS.length - 1 : null;
    if (next === null) return;
    e.preventDefault();
    e.stopPropagation(); // not a seek
    const p = PANELS[(next + PANELS.length) % PANELS.length];
    panel.set(p);
    document.getElementById(`tab-${p}`)?.focus();
  }
</script>

<h1>{$project?.name}</h1>
<Transport />
<div class="tabs" role="tablist" aria-label={$t("panel.label")} tabindex="-1" onkeydown={onKey}>
  {#each PANELS as p (p)}
    <button type="button" role="tab" id={`tab-${p}`} aria-selected={$panel === p} aria-controls="panel" tabindex={$panel === p ? 0 : -1}
      onclick={() => panel.set(p)}>{$t(`panel.${p}`)}</button>
  {/each}
</div>
<div id="panel" class="panel" role="tabpanel" aria-labelledby={`tab-${$panel}`}>
  {#if $panel === "record"}
    <RecordPanel />
  {:else if $panel === "layout"}
    <PipEditor />
  {:else if $panel === "audio"}
    <AudioMixer />
  {:else if $panel === "subtitles"}
    <Subtitles />
  {:else if $panel === "export"}
    <Export />
  {:else}
    <JobQueue />
  {/if}
</div>
<JobBar />

<style>
  h1 {
    font-size: 1.1rem;
    margin: 0;
  }
  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    border-bottom: 1px solid var(--border);
  }
  .tabs button {
    border-radius: 0.3rem 0.3rem 0 0;
    border-bottom: none;
  }
  .tabs button[aria-selected="true"] {
    background: var(--bg);
    border-color: var(--accent);
    border-top-width: 3px;
    font-weight: 600;
  }
  .panel {
    display: grid;
    gap: 0.75rem;
    align-content: start;
  }
</style>
