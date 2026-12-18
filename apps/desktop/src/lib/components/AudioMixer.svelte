<script lang="ts">
  // The audio mixer (spec §9 and §16): how loud the original and the voice are in the mixed track,
  // and how far the original drops while you speak. Easy by default (owner, 2026-12-17: the voice in
  // front, the original in the background), every value adjustable; fades and loudness in advanced
  // mode. It sets the export mix; the player plays the original video only.
  import { t } from "../i18n";
  import { api, type MixSettings } from "../api";
  import { attempt } from "../controller";
  import { project, settings } from "../stores";

  // rs-export MixSettings::default() (owner's defaults, 2026-12-17)
  const DEFAULTS = {
    original_gain_db: -6,
    commentary_gain_db: 0,
    duck: { attenuation_db: 18, attack_ms: 120, release_ms: 600 },
    loudness: { lufs: -16, true_peak_dbtp: -1 },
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
    { id: "mix-attack", key: "mix.attack", min: 10, max: 1000, step: 10, unit: "ms", get: (m) => m.duck.attack_ms, put: (m, v) => (m.duck.attack_ms = v), advanced: true },
    { id: "mix-release", key: "mix.release", min: 50, max: 3000, step: 50, unit: "ms", get: (m) => m.duck.release_ms, put: (m, v) => (m.duck.release_ms = v), advanced: true },
    { id: "mix-lufs", key: "mix.lufs", min: -30, max: -8, step: 1, unit: "LUFS", get: (m) => m.loudness.lufs, put: (m, v) => (m.loudness.lufs = v), advanced: true },
    { id: "mix-peak", key: "mix.peak", min: -6, max: 0, step: 0.5, unit: "dBTP", get: (m) => m.loudness.true_peak_dbtp, put: (m, v) => (m.loudness.true_peak_dbtp = v), advanced: true },
  ];

  const mix = $derived($project?.export.mix);
  const fields = $derived(FIELDS.filter((f) => !f.advanced || $settings.advanced));
  // bumped after every save, so the sliders show what is saved (also after a refusal)
  let version = $state(0);

  async function save(next: MixSettings) {
    const p = $project;
    if (!p) return;
    const r = await attempt(api.projectSettingsSet({ ...p.export, mix: next }));
    if (r) project.set(r);
    version++;
  }

  function change(f: Field, e: Event) {
    const v = Number((e.currentTarget as HTMLInputElement).value);
    if (!mix || !Number.isFinite(v)) return;
    const next = JSON.parse(JSON.stringify(mix)) as MixSettings;
    f.put(next, v);
    void save(next);
  }

  function reset() {
    if (mix) void save({ ...JSON.parse(JSON.stringify(mix)), ...JSON.parse(JSON.stringify(DEFAULTS)) });
  }

  function shown(f: Field, v: number): string {
    if (f.id === "mix-duck" && v === 0) return $t("mix.off");
    return `${f.unit.startsWith("dB") && v > 0 ? "+" : ""}${v} ${f.unit}`;
  }
</script>

<section class="mixer" aria-label={$t("panel.audio")}>
  <p class="intro">{$t("mix.intro")}</p>
  {#if mix}
    {#key version}
      <div class="fields">
        {#each fields as f (f.id)}
          <label for={f.id}>{$t(f.key)}</label>
          <input id={f.id} type="range" min={f.min} max={f.max} step={f.step} value={f.get(mix)} onchange={(e) => change(f, e)}
            aria-valuetext={shown(f, f.get(mix))} />
          <output for={f.id}>{shown(f, f.get(mix))}</output>
        {/each}
      </div>
    {/key}
    <div class="row">
      <button type="button" onclick={reset}>{$t("mix.reset")}</button>
      {#if !$settings.advanced}<span class="hint">{$t("mix.advancedHint")}</span>{/if}
    </div>
    <p class="hint">{$t("mix.previewNote")}</p>
  {/if}
</section>

<style>
  .mixer {
    display: grid;
    gap: 0.6rem;
  }
  .intro,
  .hint {
    margin: 0;
  }
  .hint {
    font-size: 0.9em;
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
</style>
