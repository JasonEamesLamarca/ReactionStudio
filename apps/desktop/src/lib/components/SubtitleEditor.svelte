<script lang="ts">
  import { t } from "../i18n";
  import { api, type CueDoc, type EditOp, type SubtitleStyle } from "../api";
  import { attempt } from "../controller";
  import { jobs } from "../stores";

  let { session }: { session: string } = $props();

  const NS = 1e9;
  let doc = $state<CueDoc | null>(null);
  let missing = $state(false);
  /** Bumped to redraw the inputs from `doc` (after a rejected edit they still show the typed value). */
  let version = $state(0);
  let find = $state("");
  let replace = $state("");
  let matchCase = $state(false);
  let selected = $state<Record<number, boolean>>({});
  let style = $state<SubtitleStyle | null>(null);
  let confirmAll = $state(false);

  // reload when the session changes and whenever a job finishes (a transcription may have run)
  const finished = $derived($jobs.filter((j) => j.state !== "running").length);
  $effect(() => {
    void finished;
    if (session) load(session);
  });

  function show(d: CueDoc) {
    doc = d;
    style = { ...d.style, rgb: [...d.style.rgb], background: d.style.background ? [...d.style.background] : null };
    selected = {};
    confirmAll = false;
    version++;
  }

  async function load(s: string) {
    try {
      show(await api.subtitlesGet(s));
      missing = false;
    } catch {
      doc = null;
      missing = true;
    }
  }

  async function edit(op: EditOp) {
    const d = await attempt(api.subtitlesEdit(session, op));
    if (d) show(d);
    else version++;
  }

  const matches = $derived.by(() => {
    if (!doc || find === "") return 0;
    const f = matchCase ? find : find.toLowerCase();
    return doc.cues.filter((c) => (matchCase ? c.text : c.text.toLowerCase()).includes(f)).length;
  });

  const chosen = $derived(doc ? doc.cues.filter((_, i) => selected[i]) : []);

  function regenerateSelection() {
    if (chosen.length === 0) return;
    const from = Math.min(...chosen.map((c) => c.start));
    const to = Math.max(...chosen.map((c) => c.end));
    edit({ op: "Regenerate", from, to });
  }

  function secs(ns: number): string {
    return (ns / NS).toFixed(3);
  }

  function setTime(i: number, which: "start" | "end", value: string) {
    const c = doc?.cues[i];
    const v = Number(value);
    if (!c || value.trim() === "" || !Number.isFinite(v)) {
      version++;
      return;
    }
    const ns = Math.round(v * NS);
    edit({ op: "SetTimes", index: i, start: which === "start" ? ns : c.start, end: which === "end" ? ns : c.end });
  }

  const hex = (rgb: [number, number, number]) => "#" + rgb.map((v) => v.toString(16).padStart(2, "0")).join("");
  const rgbOf = (h: string): [number, number, number] => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)) as [number, number, number];

  async function saveStyle() {
    if (!style) return;
    const d = await attempt(api.subtitlesStyleSet(session, { ...style, size: Number(style.size), outline: Number(style.outline), margin_v: Number(style.margin_v), opacity: Number(style.opacity) }));
    if (d) show(d);
  }

  const preview = $derived.by(() => {
    if (!style) return "";
    const [r, g, b] = style.rgb;
    const bg = style.background ? `background: rgba(${style.background.join(",")}, ${style.opacity});` : "";
    const outline = !style.background && style.outline > 0 ? `text-shadow: 0 0 ${style.outline}px #000, 0 0 ${style.outline}px #000;` : "";
    return `font-family: '${style.font.replace(/['"\\]/g, "")}', sans-serif; font-size: ${Number(style.size)}px; color: rgba(${r}, ${g}, ${b}, ${style.opacity}); ${bg} ${outline}`;
  });
  const justify = $derived(style?.align === "Top" ? "flex-start" : style?.align === "Middle" ? "center" : "flex-end");
</script>

<section class="subs" aria-label={$t("subs.heading")}>
  <h2>{$t("subs.heading")}</h2>
  {#if missing || !doc}
    <p>{$t("subs.none")}</p>
  {:else}
    {#if doc.edited}<p class="note">{$t("subs.edited")}</p>{/if}
    {#key version}
      <div class="row">
        <label>{$t("subs.language")}
          <input size="3" maxlength="2" value={doc.language ?? ""}
            onchange={(e) => edit({ op: "SetLanguage", language: e.currentTarget.value.trim() || null })} />
        </label>
      </div>
    {/key}
    <div class="row">
      <label>{$t("subs.find")} <input bind:value={find} /></label>
      <label><input type="checkbox" bind:checked={matchCase} /> {$t("subs.matchCase")}</label>
      <span aria-live="polite">{$t("subs.matches", { n: matches })}</span>
      <label>{$t("subs.replace")} <input bind:value={replace} /></label>
      <button type="button" disabled={find === ""}
        onclick={() => edit({ op: "ReplaceAll", find, replace, case_sensitive: matchCase })}>{$t("subs.replaceAll")}</button>
    </div>
    <div class="row">
      <button type="button" disabled={chosen.length === 0} onclick={regenerateSelection}>{$t("subs.regenerate")}</button>
      {#if confirmAll}
        <button type="button" onclick={() => edit({ op: "RegenerateAll" })}>{$t("subs.regenerateAllConfirm")}</button>
      {:else}
        <button type="button" onclick={() => (confirmAll = true)}>{$t("subs.regenerateAll")}</button>
      {/if}
    </div>
    {#key version}
      <ol class="cues" aria-label={$t("subs.cues")}>
        {#each doc.cues as c, i (i)}
          {@const n = i + 1}
          <li class:hit={find !== "" && (matchCase ? c.text : c.text.toLowerCase()).includes(matchCase ? find : find.toLowerCase())}>
            <input type="checkbox" aria-label={$t("subs.select", { n })} bind:checked={selected[i]} />
            <input class="time" type="number" step="0.001" min="0" aria-label={$t("subs.start", { n })} value={secs(c.start)}
              onchange={(e) => setTime(i, "start", e.currentTarget.value)} />
            <input class="time" type="number" step="0.001" min="0" aria-label={$t("subs.end", { n })} value={secs(c.end)}
              onchange={(e) => setTime(i, "end", e.currentTarget.value)} />
            <textarea rows="2" aria-label={$t("subs.text", { n })} value={c.text}
              onchange={(e) => edit({ op: "SetText", index: i, text: e.currentTarget.value })}></textarea>
            <button type="button" aria-label={$t("subs.split", { n })} title={$t("subs.split", { n })}
              onclick={() => edit({ op: "Split", index: i, at: Math.round((c.start + c.end) / 2) })}>✂</button>
            {#if i < doc.cues.length - 1}
              <button type="button" aria-label={$t("subs.merge", { n })} title={$t("subs.merge", { n })}
                onclick={() => edit({ op: "Merge", index: i })}>⤓</button>
            {/if}
            <button type="button" aria-label={$t("subs.delete", { n })} title={$t("subs.delete", { n })}
              onclick={() => edit({ op: "Delete", index: i })}>✕</button>
          </li>
        {/each}
      </ol>
    {/key}
    {#if style}
      <fieldset>
        <legend>{$t("subs.style")}</legend>
        <label>{$t("subs.font")} <input bind:value={style.font} maxlength="64" /></label>
        <label>{$t("subs.size")} <input type="number" min="1" max="200" bind:value={style.size} /></label>
        <label>{$t("subs.colour")}
          <input type="color" value={hex(style.rgb)} oninput={(e) => style && (style.rgb = rgbOf(e.currentTarget.value))} />
        </label>
        <label><input type="checkbox" checked={style.background !== null}
          onchange={(e) => style && (style.background = e.currentTarget.checked ? [0, 0, 0] : null)} /> {$t("subs.background")}</label>
        {#if style.background}
          <label>{$t("subs.backgroundColour")}
            <input type="color" value={hex(style.background)} oninput={(e) => style && (style.background = rgbOf(e.currentTarget.value))} />
          </label>
        {/if}
        <label>{$t("subs.opacity")} <input type="range" min="0" max="1" step="0.05" bind:value={style.opacity} /></label>
        <label>{$t("subs.position")}
          <select bind:value={style.align}>
            <option value="Bottom">{$t("subs.bottom")}</option>
            <option value="Middle">{$t("subs.middle")}</option>
            <option value="Top">{$t("subs.top")}</option>
          </select>
        </label>
        <label>{$t("subs.outline")} <input type="number" min="0" max="20" bind:value={style.outline} /></label>
        <label>{$t("subs.margin")} <input type="number" min="0" max="288" bind:value={style.margin_v} /></label>
        <div class="frame" role="img" aria-label={$t("subs.preview")} style:justify-content={justify}>
          <span data-testid="subtitle-preview" style={preview}>{doc.cues[0]?.text ?? $t("subs.heading")}</span>
        </div>
        <button type="button" onclick={saveStyle}>{$t("subs.saveStyle")}</button>
      </fieldset>
    {/if}
  {/if}
</section>

<style>
  .subs {
    display: grid;
    gap: 0.5rem;
    margin-top: 1rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
  .note {
    font-size: 0.9em;
    opacity: 0.8;
  }
  .cues {
    display: grid;
    gap: 0.3rem;
    max-height: 22rem;
    overflow: auto;
    padding-left: 2rem;
  }
  .cues li {
    display: flex;
    gap: 0.3rem;
    align-items: center;
  }
  .cues li.hit textarea {
    outline: 2px solid var(--accent, #e0a000);
  }
  .time {
    width: 7rem;
  }
  textarea {
    flex: 1;
    min-width: 12rem;
  }
  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    border: 1px solid var(--border);
  }
  .frame {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 384px;
    height: 216px;
    padding: 8px;
    box-sizing: border-box;
    background: #333;
  }
  .frame span {
    text-align: center;
    white-space: pre-line;
    padding: 0 4px;
  }
</style>
