<script lang="ts">
  import { t } from "../i18n";
  import { api, type Corner, type Crop, type Layout, type Pip, type PipShape } from "../api";
  import { project, settings } from "../stores";
  import { attempt } from "../controller";

  const DEFAULT_CROP: Crop = { zoom: 1, cx: 0.5, cy: 0.5 };
  const DEFAULT_PIP: Pip = {
    pos: { Corner: "BottomRight" }, width_frac: 0.25, margin_px: 24, opacity: 1,
    shape: "Rect", border: null, shadow: false, crop: DEFAULT_CROP,
  };
  const DEFAULT_BORDER = { width_px: 4, rgb: [255, 255, 255] as [number, number, number] };
  const DEFAULT_RADIUS = 0.15;
  const CORNERS: [Corner, string][] = [
    ["TopLeft", "pip.topLeft"],
    ["TopRight", "pip.topRight"],
    ["BottomLeft", "pip.bottomLeft"],
    ["BottomRight", "pip.bottomRight"],
  ];
  const W = 192;
  const H = 108;

  const layout = $derived<Layout | null>($project?.export.layout ?? null);
  const kind = $derived(layout === null ? "Pip" : typeof layout === "string" ? layout : "Pip");
  // Plan 3 projects have no style fields: fill in the defaults
  const pip = $derived<Pip>({ ...DEFAULT_PIP, ...(layout && typeof layout === "object" ? layout.Pip : {}) });
  const crop = $derived<Crop>({ ...DEFAULT_CROP, ...(pip.crop ?? {}) });
  const shapeName = $derived(typeof pip.shape === "object" ? "Rounded" : (pip.shape ?? "Rect"));
  const presets = $derived($settings.layout_presets ?? []);
  let presetName = $state("");
  let chosenPreset = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;

  function save(l: Layout) {
    const p = $project;
    if (!p) return;
    project.set({ ...p, export: { ...p.export, layout: l } });
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const cur = $project;
      if (!cur) return;
      const r = await attempt(api.projectSettingsSet(cur.export));
      if (r) project.set(r);
    }, 250);
  }
  const setPip = (over: Partial<Pip>) => save({ Pip: { ...pip, ...over } });
  const setCrop = (over: Partial<Crop>) => setPip({ crop: { ...crop, ...over } });
  function setShape(name: string) {
    const shape: PipShape = name === "Rounded" ? { Rounded: { radius_frac: DEFAULT_RADIUS } } : (name as PipShape);
    setPip({ shape });
  }
  const hex = (rgb: number[]) => "#" + rgb.map((v) => v.toString(16).padStart(2, "0")).join("");
  const rgbOf = (h: string): [number, number, number] => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)) as [number, number, number];

  async function savePresets(list: { name: string; layout: Layout }[]) {
    const next = { ...$settings, layout_presets: list };
    const r = await attempt(api.settingsSet(next));
    if (r === undefined) return false;
    settings.set(next);
    return true;
  }
  async function savePreset() {
    const name = presetName.trim();
    if (!name || !layout) return;
    const list = [...presets.filter((p) => p.name.toLowerCase() !== name.toLowerCase()), { name, layout }];
    if (await savePresets(list)) {
      chosenPreset = name;
      presetName = "";
    }
  }
  function applyPreset() {
    const p = presets.find((p) => p.name === chosenPreset);
    if (p) save(p.layout);
  }
  async function deletePreset() {
    if (!chosenPreset) return;
    if (await savePresets(presets.filter((p) => p.name !== chosenPreset))) chosenPreset = "";
  }
  $effect(() => {
    if (!presets.some((p) => p.name === chosenPreset)) chosenPreset = presets[0]?.name ?? "";
  });

  // schematic geometry (same rules as the export: fraction of the free space)
  const pw = $derived(Math.max(4, W * pip.width_frac));
  const ph = $derived(pw * 9 / 16);
  const rx = $derived(
    pip.shape === "Circle" ? Math.min(pw, ph) / 2 : typeof pip.shape === "object" ? pip.shape.Rounded.radius_frac * Math.min(pw, ph) : 0,
  );
  // a circle is drawn as the centred square of the shorter side
  const box = $derived.by(() => {
    if (pip.shape !== "Circle") return [xy[0], xy[1], pw, ph];
    const d = Math.min(pw, ph);
    return [xy[0] + (pw - d) / 2, xy[1] + (ph - d) / 2, d, d];
  });
  const m = $derived(Math.min(pip.margin_px / 10, (W - pw) / 2, (H - ph) / 2));
  const xy = $derived.by(() => {
    const fx = W - pw, fy = H - ph;
    const p = pip.pos;
    if ("Custom" in p) return [fx * p.Custom.x_frac, fy * p.Custom.y_frac];
    const c = p.Corner;
    return [c.endsWith("Left") ? m : fx - m, c.startsWith("Top") ? m : fy - m];
  });

  let drag = $state<{ dx: number; dy: number } | null>(null);
  let svg: SVGSVGElement | undefined = $state();
  function point(e: PointerEvent) {
    const r = svg!.getBoundingClientRect();
    return [((e.clientX - r.left) / r.width) * W, ((e.clientY - r.top) / r.height) * H];
  }
  function down(e: PointerEvent) {
    const [x, y] = point(e);
    drag = { dx: x - xy[0], dy: y - xy[1] };
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const [x, y] = point(e);
    const clamp = (v: number) => Math.min(1, Math.max(0, v));
    const fx = W - pw, fy = H - ph;
    setPip({ pos: { Custom: { x_frac: fx > 0 ? clamp((x - drag.dx) / fx) : 0, y_frac: fy > 0 ? clamp((y - drag.dy) / fy) : 0 } } });
  }
</script>

<section class="pip" aria-label={$t("pip.label")}>
  <fieldset>
    <legend>{$t("pip.layout")}</legend>
    <label><input type="radio" name="layout" checked={kind === "Pip"} onchange={() => save({ Pip: pip })} /> {$t("pip.pip")}</label>
    <label><input type="radio" name="layout" checked={kind === "ReactionOnly"} onchange={() => save("ReactionOnly")} /> {$t("pip.reactionOnly")}</label>
    <label><input type="radio" name="layout" checked={kind === "OriginalOnly"} onchange={() => save("OriginalOnly")} /> {$t("pip.originalOnly")}</label>
    <label><input type="radio" name="layout" checked={kind === "SideBySide"} onchange={() => save("SideBySide")} /> {$t("pip.sideBySide")}</label>
    <label><input type="radio" name="layout" checked={kind === "Split"} onchange={() => save("Split")} /> {$t("pip.split")}</label>
  </fieldset>
  {#if kind === "Pip"}
    <fieldset>
      <legend>{$t("pip.corner")}</legend>
      {#each CORNERS as [c, key] (c)}
        <button type="button" aria-pressed={"Corner" in pip.pos && pip.pos.Corner === c} onclick={() => setPip({ pos: { Corner: c } })}>{$t(key)}</button>
      {/each}
    </fieldset>
    <label>{$t("pip.size")}
      <input type="range" min="5" max="100" step="1" value={Math.round(pip.width_frac * 100)}
        onchange={(e) => setPip({ width_frac: Number((e.currentTarget as HTMLInputElement).value) / 100 })} /></label>
    <label>{$t("pip.margin")}
      <input type="range" min="0" max="200" step="2" value={pip.margin_px}
        onchange={(e) => setPip({ margin_px: Number((e.currentTarget as HTMLInputElement).value) })} /></label>
    <label>{$t("pip.opacity")}
      <input type="range" min="0" max="100" step="5" value={Math.round(pip.opacity * 100)}
        onchange={(e) => setPip({ opacity: Number((e.currentTarget as HTMLInputElement).value) / 100 })} /></label>
    <fieldset>
      <legend>{$t("pip.style")}</legend>
      <label>{$t("pip.shape")}
        <select value={shapeName} onchange={(e) => setShape((e.currentTarget as HTMLSelectElement).value)}>
          <option value="Rect">{$t("pip.shapeRect")}</option>
          <option value="Rounded">{$t("pip.shapeRounded")}</option>
          <option value="Circle">{$t("pip.shapeCircle")}</option>
        </select>
      </label>
      {#if typeof pip.shape === "object"}
        <label>{$t("pip.radius")}
          <input type="range" min="0" max="50" step="1" value={Math.round(pip.shape.Rounded.radius_frac * 100)}
            onchange={(e) => setPip({ shape: { Rounded: { radius_frac: Number((e.currentTarget as HTMLInputElement).value) / 100 } } })} /></label>
      {/if}
      <label><input type="checkbox" checked={!!pip.border} onchange={(e) => setPip({ border: (e.currentTarget as HTMLInputElement).checked ? DEFAULT_BORDER : null })} /> {$t("pip.border")}</label>
      {#if pip.border}
        <label>{$t("pip.borderWidth")}
          <input type="range" min="1" max="40" step="1" value={pip.border.width_px}
            onchange={(e) => setPip({ border: { ...pip.border!, width_px: Number((e.currentTarget as HTMLInputElement).value) } })} /></label>
        <label>{$t("pip.borderColour")}
          <input type="color" value={hex(pip.border.rgb)}
            onchange={(e) => setPip({ border: { ...pip.border!, rgb: rgbOf((e.currentTarget as HTMLInputElement).value) } })} /></label>
      {/if}
      <label><input type="checkbox" checked={!!pip.shadow} onchange={(e) => setPip({ shadow: (e.currentTarget as HTMLInputElement).checked })} /> {$t("pip.shadow")}</label>
    </fieldset>
    <fieldset>
      <legend>{$t("pip.crop")}</legend>
      <label>{$t("pip.zoom")}
        <input type="range" min="100" max="400" step="10" value={Math.round(crop.zoom * 100)}
          onchange={(e) => setCrop({ zoom: Number((e.currentTarget as HTMLInputElement).value) / 100 })} /></label>
      <label>{$t("pip.panX")}
        <input type="range" min="0" max="100" step="1" value={Math.round(crop.cx * 100)}
          onchange={(e) => setCrop({ cx: Number((e.currentTarget as HTMLInputElement).value) / 100 })} /></label>
      <label>{$t("pip.panY")}
        <input type="range" min="0" max="100" step="1" value={Math.round(crop.cy * 100)}
          onchange={(e) => setCrop({ cy: Number((e.currentTarget as HTMLInputElement).value) / 100 })} /></label>
    </fieldset>
    <svg bind:this={svg} viewBox="0 0 {W} {H}" width={W * 1.5} height={H * 1.5} role="img" aria-label={$t("pip.schematic")}>
      <rect x="0" y="0" width={W} height={H} class="frame" />
      {#if pip.shadow}
        <rect x={box[0] + 1} y={box[1] + 1} width={box[2]} height={box[3]} {rx} class="shadow" />
      {/if}
      <rect x={box[0]} y={box[1]} width={box[2]} height={box[3]} {rx} class="cam" opacity={0.3 + 0.7 * pip.opacity}
        stroke={pip.border ? hex(pip.border.rgb) : "none"} stroke-width={pip.border ? Math.max(1, pip.border.width_px / 10) : 0}
        onpointerdown={down} onpointermove={move} onpointerup={() => (drag = null)} role="presentation" />
    </svg>
  {/if}
  <fieldset>
    <legend>{$t("pip.presets")}</legend>
    {#if presets.length > 0}
      <label>{$t("pip.presetList")}
        <select bind:value={chosenPreset}>
          {#each presets as p (p.name)}<option value={p.name}>{p.name}</option>{/each}
        </select>
      </label>
      <button type="button" onclick={applyPreset}>{$t("pip.presetApply")}</button>
      <button type="button" onclick={deletePreset}>{$t("pip.presetDelete")}</button>
    {/if}
    <label>{$t("pip.presetName")} <input bind:value={presetName} maxlength="64" /></label>
    <button type="button" onclick={savePreset} disabled={!presetName.trim()}>{$t("pip.presetSave")}</button>
  </fieldset>
</section>

<style>
  .pip {
    display: grid;
    gap: 0.5rem;
    justify-items: start;
  }
  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    border: 1px solid var(--border);
  }
  .frame {
    fill: var(--surface);
    stroke: var(--border);
  }
  .shadow {
    fill: #000;
    opacity: 0.35;
  }
  .cam {
    fill: var(--accent);
    cursor: move;
    touch-action: none;
  }
</style>
