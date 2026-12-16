<script lang="ts">
  import { t } from "../i18n";
  import { api, type Corner, type Layout } from "../api";
  import { project } from "../stores";
  import { attempt } from "../controller";

  type Pip = { pos: { Corner: Corner } | { Custom: { x_frac: number; y_frac: number } }; width_frac: number; margin_px: number; opacity: number };
  const DEFAULT_PIP: Pip = { pos: { Corner: "BottomRight" }, width_frac: 0.25, margin_px: 24, opacity: 1 };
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
  const pip = $derived<Pip>(layout && typeof layout === "object" ? layout.Pip : DEFAULT_PIP);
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

  // schematic geometry (same rules as the export: fraction of the free space)
  const pw = $derived(Math.max(4, W * pip.width_frac));
  const ph = $derived(pw * 9 / 16);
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
    <label title={$t("pip.sideBySideLater")}>
      <input type="radio" name="layout" disabled aria-describedby="sbs-later" /> {$t("pip.sideBySide")}
      <span id="sbs-later" class="hint">({$t("pip.sideBySideLater")})</span>
    </label>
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
    <svg bind:this={svg} viewBox="0 0 {W} {H}" width={W * 1.5} height={H * 1.5} role="img" aria-label={$t("pip.schematic")}>
      <rect x="0" y="0" width={W} height={H} class="frame" />
      <rect x={xy[0]} y={xy[1]} width={pw} height={ph} class="cam" opacity={0.3 + 0.7 * pip.opacity}
        onpointerdown={down} onpointermove={move} onpointerup={() => (drag = null)} role="presentation" />
    </svg>
  {/if}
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
  .hint {
    font-size: 0.85em;
  }
  .frame {
    fill: var(--surface);
    stroke: var(--border);
  }
  .cam {
    fill: var(--accent);
    cursor: move;
    touch-action: none;
  }
</style>
