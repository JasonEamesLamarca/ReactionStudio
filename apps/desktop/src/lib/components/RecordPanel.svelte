<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../i18n";
  import { api, type Devices } from "../api";
  import { CAMERA_PICKER_ID, MIC_PICKER_ID, playerInfo, recordStatus, settings } from "../stores";
  import {
    attempt, deviceSel, fmtBytes, fmtTime, recordCancel, recordRestart, recordStart, recordStop, recording, sessionPause,
  } from "../controller";
  import DevicePicker from "./DevicePicker.svelte";
  import Meter from "./Meter.svelte";

  let devices = $state<Devices>({ cameras: [], mics: [], warnings: [] });

  onMount(async () => {
    const d = await attempt(api.devicesList());
    if (!d) return;
    devices = d;
    deviceSel.update((s) => ({ ...s, camera: s.camera ?? d.cameras[0]?.id ?? null }));
  });

  const st = $derived($recordStatus);
  const live = $derived($recording && (st?.state === "recording" || st?.state === "paused"));
  const busy = $derived($recording);

  function preview() {
    const s = $deviceSel;
    attempt(api.previewStart({ camera: s.camera, mic: s.mic, gain_db: s.gain_db }));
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
  <div class="actions">
    {#if !busy}
      <button type="button" onclick={preview}>{$t("record.preview")}</button>
      <button type="button" class="rec-btn" disabled={!$playerInfo} onclick={recordStart}>{$t("record.start")}</button>
    {:else}
      {#if st?.state === "paused"}
        <button type="button" onclick={sessionPause}>{$t("record.resume")}</button>
      {:else}
        <button type="button" onclick={sessionPause} disabled={st?.state !== "recording"}>{$t("record.pause")}</button>
      {/if}
      <button type="button" onclick={recordStop}>{$t("record.stop")}</button>
      <button type="button" onclick={recordCancel}>{$t("record.cancel")}</button>
      <button type="button" onclick={recordRestart}>{$t("record.restart")}</button>
    {/if}
  </div>
  {#if live && st}
    <p class="rec" data-testid="rec" aria-live="polite">
      <span class="dot" aria-hidden="true">●</span>
      {st.state === "paused" ? $t("record.paused") : $t("record.rec")}
      <span class="time" aria-label={$t("record.elapsed")}>{fmtTime(st.elapsed_ms)}</span>
    </p>
    <p class="stats">
      <span>{$t("record.dropped", { n: st.dropped_frames })}</span>
      <span>{$t("record.freeDisk", { size: fmtBytes(st.free_bytes) })}</span>
    </p>
  {/if}
</section>

<style>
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
