<script lang="ts">
  import { t } from "../i18n";
  import { playerInfo, playerState, settings } from "../stores";
  import { fmtTime, playPause, player, toggleFullscreen } from "../controller";

  const RATES = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2];
  let dragging = $state<number | null>(null);
  const s = $derived($playerState);
  const pos = $derived(dragging ?? s?.position_ms ?? 0);
  const dur = $derived(s?.duration_ms ?? $playerInfo?.duration_ms ?? 0);
  const disabled = $derived(!$playerInfo);
</script>

<section class="transport" aria-label={$t("transport.label")}>
  <button type="button" {disabled} onclick={playPause}>{s?.playing ? $t("transport.pause") : $t("transport.play")}</button>
  {#if $settings.advanced}
    <button type="button" {disabled} onclick={() => player({ type: "Step", n: -1 })} aria-label={$t("transport.stepBack")}>⏮</button>
    <button type="button" {disabled} onclick={() => player({ type: "Step", n: 1 })} aria-label={$t("transport.stepForward")}>⏭</button>
  {/if}
  <input
    class="seek"
    type="range"
    min="0"
    max={dur}
    step="40"
    value={pos}
    {disabled}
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
  <button type="button" onclick={toggleFullscreen}>{$t("transport.fullscreen")}</button>
  {#if s?.subtitle_text}
    <p class="subtitle" aria-live="polite">{s.subtitle_text}</p>
  {/if}
</section>

<style>
  .transport {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
  .seek {
    flex: 1 1 16rem;
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
  .subtitle {
    flex-basis: 100%;
    margin: 0;
  }
</style>
