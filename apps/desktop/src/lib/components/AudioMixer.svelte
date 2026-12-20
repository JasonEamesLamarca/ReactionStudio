<script lang="ts">
  // The audio mixer (spec §9 and §16): how loud the original and the voice are in the mixed track,
  // how far the original drops while you speak, how the voice is cleaned up, and Listen to hear it
  // before exporting. Easy by default (owner, 2026-12-17: the voice in front, the original in the
  // background), every value adjustable; fades, EQ and amounts in advanced mode.
  import { t } from "../i18n";
  import { api, toApiError, type MixPreview, type MixSettings, type PreviewPart, type VoiceSettings } from "../api";
  import { attempt, showError } from "../controller";
  import { project, settings } from "../stores";
  import Meter from "./Meter.svelte";

  // rs-export MixSettings::default() (owner's defaults, 2026-12-17; voice chain: Plan 5)
  const DEFAULTS: Omit<MixSettings, "vad"> = {
    original_gain_db: -6,
    commentary_gain_db: 0,
    duck: { attenuation_db: 18, attack_ms: 120, release_ms: 600 },
    loudness: { lufs: -16, true_peak_dbtp: -1 },
    voice: {
      enabled: true,
      highpass: true,
      echo_cancel: true,
      noise_reduction: true,
      noise_reduction_db: 12,
      eq: { low_db: 0, presence_db: 0, high_db: 0 },
      agc: true,
      agc_params: { target_db: -20, min_gain_db: -12, max_gain_db: 24, max_slew_db_per_s: 3 },
      compressor: true,
      compressor_params: { threshold_db: -12, ratio: 3, attack_ms: 10, release_ms: 150, knee_db: 6 },
    },
  };

  type Field = {
    id: string;
    key: string;
    min: number;
    max: number;
    step: number;
    unit: string;
    get: (m: MixSettings) => number;
    put: (m: MixSettings, v: number) => void;
    advanced?: boolean;
  };
  const FIELDS: Field[] = [
    { id: "mix-original", key: "mix.original", min: -30, max: 6, step: 1, unit: "dB", get: (m) => m.original_gain_db, put: (m, v) => (m.original_gain_db = v) },
    { id: "mix-voice", key: "mix.voice", min: -12, max: 12, step: 1, unit: "dB", get: (m) => m.commentary_gain_db, put: (m, v) => (m.commentary_gain_db = v) },
    { id: "mix-duck", key: "mix.duck", min: 0, max: 30, step: 1, unit: "dB", get: (m) => m.duck.attenuation_db, put: (m, v) => (m.duck.attenuation_db = v) },
    { id: "mix-lufs", key: "mix.lufs", min: -30, max: -8, step: 1, unit: "LUFS", get: (m) => m.loudness.lufs, put: (m, v) => (m.loudness.lufs = v) },
    { id: "mix-attack", key: "mix.attack", min: 10, max: 1000, step: 10, unit: "ms", get: (m) => m.duck.attack_ms, put: (m, v) => (m.duck.attack_ms = v), advanced: true },
    { id: "mix-release", key: "mix.release", min: 50, max: 3000, step: 50, unit: "ms", get: (m) => m.duck.release_ms, put: (m, v) => (m.duck.release_ms = v), advanced: true },
    { id: "mix-peak", key: "mix.peak", min: -6, max: 0, step: 0.5, unit: "dBTP", get: (m) => m.loudness.true_peak_dbtp, put: (m, v) => (m.loudness.true_peak_dbtp = v), advanced: true },
  ];
  const VOICE_FIELDS: Field[] = [
    { id: "voice-nr", key: "voice.nrAmount", min: 0, max: 30, step: 1, unit: "dB", get: (m) => m.voice.noise_reduction_db, put: (m, v) => (m.voice.noise_reduction_db = v), advanced: true },
    { id: "voice-low", key: "voice.bass", min: -12, max: 12, step: 1, unit: "dB", get: (m) => m.voice.eq.low_db, put: (m, v) => (m.voice.eq.low_db = v), advanced: true },
    { id: "voice-presence", key: "voice.presence", min: -12, max: 12, step: 1, unit: "dB", get: (m) => m.voice.eq.presence_db, put: (m, v) => (m.voice.eq.presence_db = v), advanced: true },
    { id: "voice-high", key: "voice.treble", min: -12, max: 12, step: 1, unit: "dB", get: (m) => m.voice.eq.high_db, put: (m, v) => (m.voice.eq.high_db = v), advanced: true },
  ];

  type Switch = { id: string; key: string; get: (v: VoiceSettings) => boolean; put: (v: VoiceSettings, on: boolean) => void; advanced?: boolean; master?: boolean };
  const SWITCHES: Switch[] = [
    { id: "voice-on", key: "voice.enabled", get: (v) => v.enabled, put: (v, on) => (v.enabled = on), master: true },
    { id: "voice-echo", key: "voice.echo", get: (v) => v.echo_cancel, put: (v, on) => (v.echo_cancel = on) },
    { id: "voice-noise", key: "voice.noise", get: (v) => v.noise_reduction, put: (v, on) => (v.noise_reduction = on) },
    { id: "voice-level", key: "voice.level", get: (v) => v.agc && v.compressor, put: (v, on) => ((v.agc = on), (v.compressor = on)) },
    { id: "voice-rumble", key: "voice.rumble", get: (v) => v.highpass, put: (v, on) => (v.highpass = on), advanced: true },
  ];

  const mix = $derived($project?.export.mix);
  const fields = $derived(FIELDS.filter((f) => !f.advanced || $settings.advanced));
  const voiceFields = $derived(VOICE_FIELDS.filter((f) => !f.advanced || $settings.advanced));
  const switches = $derived(SWITCHES.filter((s) => !s.advanced || $settings.advanced));
  // bumped after every save, so the controls show what is saved (also after a refusal)
  let version = $state(0);

  // Listen: the latest session, from a chosen second
  const session = $derived($project?.sessions.at(-1) ?? null);
  let fromS = $state(0);
  let listening = $state<PreviewPart | null>(null);
  let heard = $state<MixPreview | null>(null);

  // renders take seconds and can overlap: only the latest request counts, and Stop cancels it
  let request = 0;

  async function listen(part: PreviewPart) {
    if (!session) return;
    const mine = ++request;
    try {
      const r = await api.mixPreview(session, Math.max(0, fromS) * 1000, part);
      if (mine !== request) return;
      listening = part;
      heard = r;
    } catch (e) {
      if (mine !== request) return;
      listening = null;
      if (toApiError(e).code !== "cancelled") showError(e);
    }
  }

  async function stop() {
    request++;
    listening = null;
    await attempt(api.mixPreviewStop());
  }

  async function save(next: MixSettings) {
    const p = $project;
    if (!p) return;
    const r = await attempt(api.projectSettingsSet({ ...p.export, mix: next }));
    if (r) project.set(r);
    version++;
    // hear the change at once (spec §9: live preview)
    if (r && listening) await listen(listening);
  }

  const copy = (m: MixSettings) => JSON.parse(JSON.stringify(m)) as MixSettings;

  function change(f: Field, e: Event) {
    const v = Number((e.currentTarget as HTMLInputElement).value);
    if (!mix || !Number.isFinite(v)) return;
    const next = copy(mix);
    f.put(next, v);
    void save(next);
  }

  function toggle(s: Switch, e: Event) {
    if (!mix) return;
    const next = copy(mix);
    s.put(next.voice, (e.currentTarget as HTMLInputElement).checked);
    void save(next);
  }

  function reset() {
    if (mix) void save({ ...copy(mix), ...JSON.parse(JSON.stringify(DEFAULTS)) });
  }

  function shown(f: Field, v: number): string {
    if (f.id === "mix-duck" && v === 0) return $t("mix.off");
    return `${f.unit.startsWith("dB") && v > 0 ? "+" : ""}${v} ${f.unit}`;
  }
</script>

{#snippet sliders(list: Field[], m: MixSettings, disabled: boolean)}
  <div class="fields">
    {#each list as f (f.id)}
      <label for={f.id}>{$t(f.key)}</label>
      <input id={f.id} type="range" min={f.min} max={f.max} step={f.step} value={f.get(m)} {disabled} onchange={(e) => change(f, e)}
        aria-valuetext={shown(f, f.get(m))} />
      <output for={f.id}>{shown(f, f.get(m))}</output>
    {/each}
  </div>
{/snippet}

<section class="mixer" aria-label={$t("panel.audio")}>
  <p class="intro">{$t("mix.intro")}</p>
  {#if mix}
    {#key version}
      {@render sliders(fields, mix, false)}
      <fieldset class="voice">
        <legend>{$t("voice.heading")}</legend>
        {#each switches as s (s.id)}
          <label class="switch">
            <input id={s.id} type="checkbox" checked={s.get(mix.voice)} disabled={!s.master && !mix.voice.enabled} onchange={(e) => toggle(s, e)} />
            {$t(s.key)}
          </label>
        {/each}
        {#if voiceFields.length}{@render sliders(voiceFields, mix, !mix.voice.enabled)}{/if}
      </fieldset>
    {/key}
    <div class="row">
      <button type="button" onclick={reset}>{$t("mix.reset")}</button>
      {#if !$settings.advanced}<span class="hint">{$t("mix.advancedHint")}</span>{/if}
    </div>

    <fieldset class="listen">
      <legend>{$t("listen.heading")}</legend>
      {#if !session}<p class="hint">{$t("listen.noSession")}</p>{/if}
      <div class="row">
        <label for="listen-from">{$t("listen.from")}</label>
        <input id="listen-from" type="number" min="0" step="1" bind:value={fromS} disabled={!session} />
        <span>s</span>
        <button type="button" disabled={!session} aria-pressed={listening === "Mixed"} onclick={() => listen("Mixed")}>{$t("listen.mix")}</button>
        <button type="button" disabled={!session} aria-pressed={listening === "Commentary"} onclick={() => listen("Commentary")}>{$t("listen.voice")}</button>
        <button type="button" disabled={!session} aria-pressed={listening === "Original"} onclick={() => listen("Original")}>{$t("listen.original")}</button>
        <button type="button" disabled={!session} onclick={stop}>{$t("listen.stop")}</button>
      </div>
      {#if heard}
        <div class="meters">
          <span>{$t("listen.original")}</span><Meter db={heard.levels[0]} label={$t("listen.original")} compact />
          <span>{$t("listen.voice")}</span><Meter db={heard.levels[1]} label={$t("listen.voice")} compact />
          <span>{$t("listen.mix")}</span><Meter db={heard.levels[2]} label={$t("listen.mix")} compact />
        </div>
        {#if heard.needs_headphones}<p class="advice" role="status">{$t("listen.headphones")}</p>{/if}
      {/if}
    </fieldset>
  {/if}
</section>

<style>
  .mixer {
    display: grid;
    gap: 0.6rem;
  }
  .intro,
  .hint,
  .advice {
    margin: 0;
  }
  .hint {
    font-size: 0.9em;
  }
  .advice {
    padding: 0.2rem 0.6rem;
    border-left: 4px solid var(--rec);
    background: var(--surface);
  }
  fieldset {
    display: grid;
    gap: 0.4rem;
    border: 1px solid var(--border, currentColor);
    border-radius: 0.4rem;
    padding: 0.5rem 0.8rem;
  }
  .fields {
    display: grid;
    grid-template-columns: max-content minmax(10rem, 24rem) max-content;
    gap: 0.4rem 0.8rem;
    align-items: center;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
  .row input[type="number"] {
    width: 5rem;
  }
  .meters {
    display: grid;
    grid-template-columns: max-content max-content;
    gap: 0.2rem 0.6rem;
    align-items: center;
  }
  .switch {
    display: flex;
    gap: 0.4rem;
    align-items: center;
  }
</style>
