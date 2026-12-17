<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { api, on } from "./api";
  import { locale, t } from "./i18n";
  import { commandFor } from "./shortcuts";
  import { jobs, playerState, project, recordStatus, settings, updateJob, view, type View } from "./stores";
  import { attempt, CAPTURING, fmtTime, onStatus, previewStop, previewing, recording, runCommand, fullscreen } from "./controller";
  import ErrorBanner from "./components/ErrorBanner.svelte";
  import Projects from "./views/Projects.svelte";
  import Studio from "./views/Studio.svelte";
  import Export from "./views/Export.svelte";
  import SettingsView from "./views/Settings.svelte";

  const VIEWS: [View, string][] = [
    ["projects", "nav.projects"],
    ["studio", "nav.studio"],
    ["export", "nav.export"],
    ["settings", "nav.settings"],
  ];
  const unlisten: (() => void)[] = [];

  function fromHash() {
    const h = location.hash.slice(1) as View;
    if (VIEWS.some(([v]) => v === h)) view.set(h);
  }

  onMount(async () => {
    fromHash();
    window.addEventListener("hashchange", fromHash);
    const s = await attempt(api.settingsGet());
    if (s) {
      settings.set(s);
      locale.set(s.language);
    }
    unlisten.push(
      await on("player://state", (p) => playerState.set(p)),
      await on("record://status", onStatus),
      await on("job://progress", updateJob),
      await on("job://done", (d) => jobs.update((js) => js.map((j) => (j.id === d.id ? { ...j, fraction: 1, state: "done", outputs: d.outputs } : j)))),
      await on("job://failed", (f) => jobs.update((js) => js.map((j) => (j.id === f.id ? { ...j, state: "failed", error: f.error } : j)))),
    );
    api.uiReady().catch(() => {});
  });
  onDestroy(() => {
    window.removeEventListener("hashchange", fromHash);
    unlisten.forEach((u) => u());
  });

  // keep the hash, the document language and the theme in step with the state
  $effect(() => {
    if (location.hash.slice(1) !== $view) history.replaceState(null, "", `#${$view}`);
  });
  $effect(() => {
    document.documentElement.lang = $locale;
  });
  $effect(() => {
    document.documentElement.dataset.theme = $settings.theme;
  });
  // the native video stage is only shown in the Studio
  $effect(() => {
    api.stageShow($view === "studio" && $project !== null).catch(() => {});
  });

  // previewed devices (camera light on) are closed when leaving the Studio
  $effect(() => {
    if ($view !== "studio" && $previewing) previewStop();
  });

  // the REC indicator is visible in every view whenever capture runs (spec §6)
  const capture = $derived($recording && $recordStatus && CAPTURING.includes($recordStatus.state) ? $recordStatus : null);

  function key(e: KeyboardEvent) {
    const c = commandFor({ key: e.key, ctrlKey: e.ctrlKey, altKey: e.altKey, metaKey: e.metaKey, tag: (e.target as HTMLElement | null)?.tagName });
    // Space on a focused button or link activates it; shortcuts only act on the page itself
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (!c || ((tag === "BUTTON" || tag === "A") && e.key === " ")) return;
    // Esc is left alone unless it has a full screen to leave
    if (c === "exitFullscreen" && !$fullscreen) return;
    e.preventDefault();
    runCommand(c);
  }
</script>

<svelte:window onkeydown={key} />

<header>
  <span class="brand">{$t("app.title")}</span>
  <nav aria-label={$t("nav.label")}>
    {#each VIEWS as [v, k] (v)}
      <a href={`#${v}`} aria-current={$view === v ? "page" : undefined} onclick={() => view.set(v)}>{$t(k)}</a>
    {/each}
  </nav>
  {#if $fullscreen}
    <p class="fs-hint" role="status">{$t("app.fullscreenHint")}</p>
  {/if}
  {#if capture}
    <p class="rec-global" data-testid="rec-global" role="status">
      <span class="dot" aria-hidden="true">●</span>
      {capture.state === "paused" ? $t("record.paused") : capture.state === "starting" ? $t("record.starting") : $t("record.rec")}
      <span aria-label={$t("record.elapsed")}>{fmtTime(capture.elapsed_ms)}</span>
    </p>
  {/if}
</header>
<ErrorBanner />
<main>
  {#if $view === "projects"}
    <Projects />
  {:else if $view === "studio"}
    <Studio />
  {:else if $view === "export"}
    <Export />
  {:else}
    <SettingsView />
  {/if}
</main>

<style>
  .fs-hint {
    margin: 0 0 0 auto;
    padding: 0.2rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .rec-global {
    margin: 0 0 0 auto;
    font-weight: 600;
    color: var(--rec);
  }
  .rec-global .dot {
    margin-right: 0.25em;
  }
  :global(:root) {
    --bg: #ffffff;
    --fg: #1a1a1a;
    --surface: #f1f3f5;
    --border: #6b7280;
    --accent: #0b57d0;
    --rec: #b3261e;
    --warn-bg: #fff4ce;
    --warn-fg: #3d2e00;
    color-scheme: light dark;
  }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) {
      --bg: #121212;
      --fg: #ececec;
      --surface: #1e1e1e;
      --border: #9aa0a6;
      --accent: #8ab4f8;
      --rec: #ff8a80;
      --warn-bg: #4a3b00;
      --warn-fg: #fff4ce;
    }
  }
  :global(:root[data-theme="dark"]) {
    --bg: #121212;
    --fg: #ececec;
    --surface: #1e1e1e;
    --border: #9aa0a6;
    --accent: #8ab4f8;
    --rec: #ff8a80;
    --warn-bg: #4a3b00;
    --warn-fg: #fff4ce;
  }
  :global(body) {
    margin: 0;
    font-family: system-ui, sans-serif;
    background: var(--bg);
    color: var(--fg);
  }
  :global(button),
  :global(select),
  :global(input) {
    font: inherit;
    color: inherit;
  }
  :global(button) {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 0.3rem;
    padding: 0.3rem 0.7rem;
    cursor: pointer;
  }
  :global(button:disabled) {
    cursor: default;
    opacity: 0.6;
  }
  :global(:focus-visible) {
    outline: 3px solid var(--accent);
    outline-offset: 2px;
  }
  header {
    display: flex;
    gap: 1.5rem;
    align-items: center;
    padding: 0.5rem 1rem;
    border-bottom: 1px solid var(--border);
  }
  .brand {
    font-weight: 700;
  }
  nav {
    display: flex;
    gap: 1rem;
  }
  nav a {
    color: var(--fg);
    text-decoration: none;
    padding: 0.2rem 0.4rem;
  }
  nav a[aria-current="page"] {
    border-bottom: 3px solid var(--accent);
  }
  main {
    padding: 0.5rem 1rem 1rem;
    display: grid;
    gap: 1rem;
  }
  main :global(h1) {
    font-size: 1.3rem;
    margin: 0.3rem 0;
  }
</style>
