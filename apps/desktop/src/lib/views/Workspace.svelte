<script lang="ts">
  // The one window with a project open (Layout A, owner 2026-12-19): the native video stage above
  // this page (ADR-0005), the slim control bar, and the panels in a drawer that opens on demand.
  // App.svelte tells Rust how tall this page is so the stage takes the rest of the window.
  import { t } from "../i18n";
  import { DRAWER_MIN, drawer, jobs, notice, panel, type Panel } from "../stores";
  import ControlBar from "../components/ControlBar.svelte";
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

  // the drawer never takes more than 60 % of the screen: the video keeps the rest
  const maxHeight = () => Math.max(DRAWER_MIN, Math.round((globalThis.screen?.availHeight ?? 1000) * 0.6));
  const setHeight = (h: number) => drawer.update((d) => ({ ...d, height: Math.min(maxHeight(), Math.max(DRAWER_MIN, Math.round(h))) }));
  let resizing: { y: number; h: number } | null = null;
  function down(e: PointerEvent) {
    // screen coordinates: the webview itself moves while it grows
    resizing = { y: e.screenY, h: $drawer.height };
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    // the page grows upwards into the stage: moving the pointer up makes the drawer taller
    if (resizing) setHeight(resizing.h + (resizing.y - e.screenY));
  }
  function up() {
    resizing = null;
  }
  function keyResize(e: KeyboardEvent) {
    const step = e.key === "ArrowUp" ? 24 : e.key === "ArrowDown" ? -24 : 0;
    if (!step) return;
    e.preventDefault();
    e.stopPropagation();
    setHeight($drawer.height + step);
  }
  const showStatus = $derived($jobs.length > 0 || $notice !== "");
</script>

<ControlBar />
{#if $drawer.open}
  <div id="drawer" class="drawer">
    <!-- drag, or focus and use the arrow keys, to resize the drawer -->
    <button
      type="button"
      class="grip"
      aria-label={$t("drawer.resize")}
      title={$t("drawer.resize")}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={up}
      onkeydown={keyResize}
    ></button>
    <div class="tabs" role="tablist" aria-label={$t("panel.label")} tabindex="-1" onkeydown={onKey}>
      {#each PANELS as p (p)}
        <button type="button" role="tab" id={`tab-${p}`} aria-selected={$panel === p} aria-controls="panel" tabindex={$panel === p ? 0 : -1}
          onclick={() => panel.set(p)}>{$t(`panel.${p}`)}</button>
      {/each}
    </div>
    <div id="panel" class="panel" role="tabpanel" aria-labelledby={`tab-${$panel}`} style:height={`${$drawer.height}px`}>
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
  </div>
{/if}
{#if showStatus}
  <JobBar />
{/if}

<style>
  .drawer {
    display: grid;
    gap: 0.4rem;
    padding: 0 0.6rem;
  }
  .grip {
    display: block;
    width: calc(100% + 1.2rem);
    height: 8px;
    margin: 0 -0.6rem;
    padding: 0;
    border: none;
    border-radius: 0;
    border-bottom: 1px solid var(--border);
    cursor: ns-resize;
    background: var(--surface);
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
    overflow: auto;
  }
</style>
