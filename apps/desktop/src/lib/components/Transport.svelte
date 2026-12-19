<script lang="ts">
  import { t } from "../i18n";
  import { playerInfo, playerState, settings } from "../stores";
  import { player } from "../controller";

  const RATES = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2];
  // play / pause, position and full screen are in the control bar (Layout A)
  const s = $derived($playerState);
  const disabled = $derived(!$playerInfo);
</script>

<section class="transport" aria-label={$t("transport.label")}>
  {#if $settings.advanced}
    <button type="button" {disabled} onclick={() => player({ type: "Step", n: -1 })} aria-label={$t("transport.stepBack")}>⏮</button>
    <button type="button" {disabled} onclick={() => player({ type: "Step", n: 1 })} aria-label={$t("transport.stepForward")}>⏭</button>
  {/if}
  <label>
    {$t("transport.speed")}
    <select {disabled} value={String(s?.rate ?? 1)} onchange={(e) => player({ type: "Rate", r: Number((e.currentTarget as HTMLSelectElement).value) })}>
      {#each RATES as r (r)}
        <option value={String(r)}>{r}×</option>
      {/each}
    </select>
  </label>
  <label>
    {$t("transport.volume")}
    <input type="range" min="0" max="2" step="0.05" {disabled} value={s?.volume ?? 1}
      onchange={(e) => player({ type: "Volume", v: Number((e.currentTarget as HTMLInputElement).value) })} />
  </label>
  {#if $settings.advanced && $playerInfo}
    <label>
      {$t("transport.audioTrack")}
      <select value={s?.audio_track == null ? "" : String(s.audio_track)}
        onchange={(e) => { const v = (e.currentTarget as HTMLSelectElement).value; player({ type: "Audio", idx: v === "" ? null : Number(v) }); }}>
        <option value="">{$t("transport.off")}</option>
        {#each $playerInfo.audio_tracks as a, i (a)}
          <option value={String(a)}>{$t("transport.track", { n: i + 1 })}</option>
        {/each}
      </select>
    </label>
    {#if $playerInfo.subtitle_tracks.length}
      <label>
        {$t("transport.subtitles")}
        <select value={s?.subtitle_track == null ? "" : String(s.subtitle_track)}
          onchange={(e) => { const v = (e.currentTarget as HTMLSelectElement).value; player({ type: "Subtitle", idx: v === "" ? null : Number(v) }); }}>
          <option value="">{$t("transport.off")}</option>
          {#each $playerInfo.subtitle_tracks as st, i (st)}
            <option value={String(st)}>{$t("transport.track", { n: i + 1 })}</option>
          {/each}
        </select>
      </label>
    {/if}
  {/if}
</section>

<style>
  .transport {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
</style>
