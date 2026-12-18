<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../i18n";
  import { api, type Devices } from "../api";
  import { CAMERA_PICKER_ID, MIC_PICKER_ID, playerInfo, recordStatus, settings } from "../stores";
  import {
    attempt, CAPTURING, deviceSel, fmtBytes, fmtTime, previewStart, previewStop, previewing, recordCancel, recordRestart,
    recordStart, recordStop, recording, sessionPause,
  } from "../controller";
  import DevicePicker from "./DevicePicker.svelte";
  import Meter from "./Meter.svelte";
  import { quietTracker } from "../quietMic";

  let devices = $state<Devices>({ cameras: [], mics: [], warnings: [] });

  onMount(async () => {
    const d = await attempt(api.devicesList());
    if (!d) return;
    devices = d;
    deviceSel.update((s) => ({ ...s, camera: s.camera ?? d.cameras[0]?.id ?? null }));
  });

  const st = $derived($recordStatus);
  const live = $derived($recording && CAPTURING.includes(st?.state ?? ""));
  const busy = $derived($recording);

  // a very quiet microphone (winarm-laptop peaked near -45 dB) records speech too quiet to use
  const quiet = quietTracker();
  let micQuiet = $state(false);
  $effect(() => {
    const s = $recordStatus;
    const inUse = (live || $previewing) && s !== null;
    if (!inUse) {
      quiet.reset();
      micQuiet = false;
      return;
    }
    micQuiet = quiet(s.mic_peak_db, Date.now());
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
</script>

<section class="record" aria-label={$t("record.label")}>
  <div class="devices">
    <DevicePicker id={CAMERA_PICKER_ID} labelKey="record.camera" options={devices.cameras} disabled={busy} bind:value={$deviceSel.camera} />
    <DevicePicker id={MIC_PICKER_ID} labelKey="record.mic" options={devices.mics} allowDefault disabled={busy} bind:value={$deviceSel.mic} />
    <label class="check"><input type="checkbox" bind:checked={$deviceSel.mirror} disabled={busy} /> {$t("record.mirror")}</label>
    {#if $settings.advanced}
      <label>
        {$t("record.gain")}
        <input type="range" min="-30" max="30" step="1" bind:value={$deviceSel.gain_db} disabled={busy} />
        <span>{$deviceSel.gain_db}</span>
      </label>
    {/if}
    <Meter db={st?.mic_peak_db ?? -60} />
  </div>
  {#if micQuiet}
    <p class="quiet-mic" data-testid="quiet-mic" role="status">{$t("record.quietMic")}</p>
  {/if}
  <div class="actions">
    {#if !busy}
      {#if $previewing}
        <button type="button" onclick={previewStop}>{$t("record.stopPreview")}</button>
      {:else}
        <button type="button" onclick={previewStart}>{$t("record.preview")}</button>
      {/if}
      <button type="button" class="rec-btn" disabled={!$playerInfo} onclick={recordStart}>{$t("record.start")}</button>
    {:else}
      {#if st?.state === "paused"}
        <button type="button" onclick={sessionPause}>{$t("record.resume")}</button>
      {:else}
        <button type="button" onclick={sessionPause} disabled={st?.state !== "recording"}>{$t("record.pause")}</button>
      {/if}
      <button type="button" onclick={recordStop}>{$t("record.stop")}</button>
      <button type="button" onclick={() => guarded("cancel", recordCancel)}>
        {confirming === "cancel" ? $t("record.confirmCancel") : $t("record.cancel")}
      </button>
      <button type="button" onclick={() => guarded("restart", recordRestart)}>
        {confirming === "restart" ? $t("record.confirmRestart") : $t("record.restart")}
      </button>
    {/if}
  </div>
  {#if live && st}
    <p class="rec" data-testid="rec" aria-live="polite">
      <span class="dot" aria-hidden="true">●</span>
      {st.state === "paused" ? $t("record.paused") : st.state === "starting" ? $t("record.starting") : $t("record.rec")}
      <span class="time" aria-label={$t("record.elapsed")}>{fmtTime(st.elapsed_ms)}</span>
    </p>
    <p class="stats">
      <span>{$t("record.dropped", { n: st.dropped_frames })}</span>
      <span>{$t("record.freeDisk", { size: fmtBytes(st.free_bytes) })}</span>
    </p>
  {/if}
</section>

<style>
  .quiet-mic {
    margin: 0.4rem 0;
    padding: 0.3rem 0.6rem;
    border-left: 4px solid var(--rec);
    background: var(--surface);
  }
  .record {
    display: grid;
    gap: 0.5rem;
  }
  .devices,
  .actions,
  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    margin: 0;
  }
  .rec {
    margin: 0;
    font-weight: 700;
    color: var(--rec);
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
</style>
