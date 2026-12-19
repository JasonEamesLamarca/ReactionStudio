<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../i18n";
  import { api, type Devices } from "../api";
  import { CAMERA_PICKER_ID, MIC_PICKER_ID, recordStatus, settings } from "../stores";
  import { attempt, CAPTURING, deviceSel, fmtBytes, recording } from "../controller";
  import DevicePicker from "./DevicePicker.svelte";
  import Transport from "./Transport.svelte";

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
  </div>
  {#if live && st}
    <p class="stats">
      <span>{$t("record.dropped", { n: st.dropped_frames })}</span>
      <span>{$t("record.freeDisk", { size: fmtBytes(st.free_bytes) })}</span>
    </p>
  {/if}
  <Transport />
</section>

<style>
  .record {
    display: grid;
    gap: 0.5rem;
  }
  .devices,
  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    margin: 0;
  }
</style>
