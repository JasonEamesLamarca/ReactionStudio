<script lang="ts">
  // Layout A (owner, 2026-12-19): the slim bar under the video. Record / play / position, the mic
  // level with the quiet-mic warning, and a quick picture-in-picture picker; everything else is in
  // the drawer (Panels). The video itself is the native stage above (ADR-0005).
  import { t } from "../i18n";
  import type { Corner, Layout } from "../api";
  import { drawer, playerInfo, playerState, project, recordStatus } from "../stores";
  import {
    CAPTURING, fmtTime, playPause, player, previewStart, previewStop, previewing, recordCancel, recordRestart, recordStart,
    recordStop, recording, sessionPause, toggleFullscreen,
  } from "../controller";
  import { currentPip, saveLayout } from "../layoutEdit";
  import { quietTracker } from "../quietMic";
  import { clipTracker } from "../clipping";
  import Meter from "./Meter.svelte";

  // transport
  let dragging = $state<number | null>(null);
  const s = $derived($playerState);
  const pos = $derived(dragging ?? s?.position_ms ?? 0);
  const dur = $derived(s?.duration_ms ?? $playerInfo?.duration_ms ?? 0);
  const noVideo = $derived(!$playerInfo);

  // recording
  const st = $derived($recordStatus);
  const live = $derived($recording && CAPTURING.includes(st?.state ?? ""));
  const busy = $derived($recording);
  const quiet = quietTracker();
  let micQuiet = $state(false);
  const clips = clipTracker();
  let micClipping = $state(false);
  $effect(() => {
    const r = $recordStatus;
    if (!((live || $previewing) && r !== null)) {
      quiet.reset();
      clips.reset();
      micQuiet = false;
      micClipping = false;
      return;
    }
    micQuiet = quiet(r.mic_peak_db, Date.now());
    micClipping = clips(r.mic_clipped, Date.now());
  });
  // Discard and Restart delete the take: the first click asks, a second one within 5 s acts
  let confirming = $state<"cancel" | "restart" | null>(null);
  let confirmTimer: ReturnType<typeof setTimeout> | undefined;
  function guarded(what: "cancel" | "restart", run: () => Promise<void>) {
    if (confirming === what) {
      confirming = null;
      clearTimeout(confirmTimer);
      return run();
    }
    confirming = what;
    clearTimeout(confirmTimer);
    confirmTimer = setTimeout(() => (confirming = null), 5000);
  }

  // quick layout picker
  const CORNERS: [Corner, string][] = [
    ["TopLeft", "pip.topLeft"],
    ["TopRight", "pip.topRight"],
    ["BottomLeft", "pip.bottomLeft"],
    ["BottomRight", "pip.bottomRight"],
  ];
  const OTHERS: [Exclude<Layout, { Pip: unknown }>, string][] = [
    ["SideBySide", "pip.sideBySide"],
    ["Split", "pip.split"],
    ["ReactionOnly", "pip.reactionOnly"],
    ["OriginalOnly", "pip.originalOnly"],
  ];
  const layout = $derived<Layout | null>($project?.export.layout ?? null);
  const choice = $derived.by(() => {
    const l = layout;
    if (l === null) return "corner:BottomRight";
    if (typeof l === "string") return l;
    const p = l.Pip.pos;
    return "Corner" in p ? `corner:${p.Corner}` : "custom";
  });
  function pick(v: string) {
    if (v.startsWith("corner:")) {
      saveLayout({ Pip: { ...currentPip(layout), pos: { Corner: v.slice(7) as Corner } } });
    } else if (v !== "custom") {
      saveLayout(v as Layout);
    }
  }
</script>

<section class="bar" aria-label={$t("bar.label")}>
  <h1 class="name" title={$project?.name}>{$project?.name}</h1>
  <div class="group rec-group">
    {#if !busy}
      <button type="button" class="rec-btn" disabled={noVideo} onclick={recordStart}>{$t("record.start")}</button>
      {#if $previewing}
        <button type="button" onclick={previewStop}>{$t("record.stopPreview")}</button>
      {:else}
        <button type="button" onclick={previewStart}>{$t("record.preview")}</button>
      {/if}
    {:else}
      <button type="button" class="rec-btn" onclick={recordStop}>{$t("record.stop")}</button>
      {#if st?.state === "paused"}
        <button type="button" onclick={sessionPause}>{$t("record.resume")}</button>
      {:else}
        <button type="button" onclick={sessionPause} disabled={st?.state !== "recording"}>{$t("record.pause")}</button>
      {/if}
      <button type="button" onclick={() => guarded("cancel", recordCancel)}>
        {confirming === "cancel" ? $t("record.confirmCancel") : $t("record.cancel")}
      </button>
      <button type="button" onclick={() => guarded("restart", recordRestart)}>
        {confirming === "restart" ? $t("record.confirmRestart") : $t("record.restart")}
      </button>
    {/if}
    {#if live && st}
      <p class="rec" data-testid="rec" aria-live="polite">
        <span class="dot" aria-hidden="true">●</span>
        {st.state === "paused" ? $t("record.paused") : st.state === "starting" ? $t("record.starting") : $t("record.rec")}
        <span class="time" aria-label={$t("record.elapsed")}>{fmtTime(st.elapsed_ms)}</span>
      </p>
      {#if st.dropped_frames > 0}
        <p class="dropped">{$t("record.dropped", { n: st.dropped_frames })}</p>
      {/if}
    {/if}
  </div>
  <div class="group transport">
    <button type="button" disabled={noVideo} onclick={playPause}>{s?.playing ? $t("transport.pause") : $t("transport.play")}</button>
    <input
      class="seek"
      type="range"
      min="0"
      max={dur}
      step="40"
      value={pos}
      disabled={noVideo}
      aria-label={$t("transport.seek")}
      aria-valuetext={`${fmtTime(pos)} / ${fmtTime(dur)}`}
      oninput={(e) => (dragging = Number((e.currentTarget as HTMLInputElement).value))}
      onchange={(e) => {
        const to = Number((e.currentTarget as HTMLInputElement).value);
        dragging = null;
        player({ type: "Seek", to_ms: to });
      }}
    />
    <span class="time">{fmtTime(pos)} / {fmtTime(dur)}</span>
  </div>
  <div class="group">
    <Meter db={st?.mic_peak_db ?? -60} compact />
    <label class="pip">
      <span class="sr-only">{$t("bar.pip")}</span>
      <select aria-label={$t("bar.pip")} value={choice} onchange={(e) => pick((e.currentTarget as HTMLSelectElement).value)}>
        <optgroup label={$t("pip.pip")}>
          {#each CORNERS as [c, key] (c)}
            <option value={`corner:${c}`}>{$t(key)}</option>
          {/each}
          {#if choice === "custom"}<option value="custom" disabled>{$t("bar.pipCustom")}</option>{/if}
        </optgroup>
        {#each OTHERS as [l, key] (l)}
          <option value={l}>{$t(key)}</option>
        {/each}
      </select>
    </label>
    <button type="button" aria-label={$t("transport.fullscreen")} title={$t("transport.fullscreen")} onclick={toggleFullscreen}>⛶</button>
    <button type="button" class="panels" aria-expanded={$drawer.open} aria-controls="drawer"
      onclick={() => drawer.update((d) => ({ ...d, open: !d.open }))}>{$t("bar.panels")}</button>
  </div>
  {#if micQuiet}
    <p class="quiet-mic" data-testid="quiet-mic" role="status">{$t("record.quietMic")}</p>
  {/if}
  {#if micClipping}
    <p class="quiet-mic" data-testid="mic-clipping" role="status">{$t("record.clipping")}</p>
  {/if}
  {#if s?.subtitle_text}
    <p class="subtitle" aria-live="polite">{s.subtitle_text}</p>
  {/if}
</section>

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.3rem 1rem;
    padding: 0.3rem 0.6rem;
    border-bottom: 1px solid var(--border);
  }
  .bar :global(button) {
    padding: 0.2rem 0.6rem;
  }
  .name {
    font-size: 0.95rem;
    margin: 0;
    max-width: 12rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  .transport {
    flex: 1 1 14rem;
  }
  .seek {
    flex: 1 1 8rem;
    min-width: 6rem;
  }
  .rec-btn {
    font-weight: 700;
    color: var(--rec);
  }
  .rec {
    margin: 0;
    font-weight: 700;
    color: var(--rec);
    white-space: nowrap;
  }
  .dropped {
    margin: 0;
    white-space: nowrap;
    color: var(--rec);
  }
  .time {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .panels[aria-expanded="true"] {
    border-color: var(--accent);
    font-weight: 600;
  }
  .quiet-mic,
  .subtitle {
    flex-basis: 100%;
    margin: 0;
  }
  .quiet-mic {
    padding: 0.2rem 0.6rem;
    border-left: 4px solid var(--rec);
    background: var(--surface);
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
</style>
