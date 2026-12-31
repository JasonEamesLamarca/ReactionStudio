<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { api, on } from "./api";
  import { locale, t } from "./i18n";
  import { commandFor } from "./shortcuts";
  import { menuLabels, menuState } from "./menu";
  import { dialog, drawer, jobs, panel, playerInfo, playerState, project, recent, recordStatus, session, settings, updateJob, videoOnly } from "./stores";
  import {
    attempt, CAPTURING, fmtTime, onStatus, previewStop, previewing, recording, refreshRecent, reopenLast, runCommand, runMenu, fullscreen,
  } from "./controller";
  import ErrorBanner from "./components/ErrorBanner.svelte";
  import Dialog from "./components/Dialog.svelte";
  import Empty from "./views/Empty.svelte";
  import NewProjectWizard from "./components/NewProjectWizard.svelte";
  import Workspace from "./views/Workspace.svelte";
  import Projects from "./views/Projects.svelte";
  import SettingsView from "./views/Settings.svelte";

  const unlisten: (() => void)[] = [];
  let version = $state("");

  onMount(async () => {
    try {
      await start();
    } finally {
      // no start page (Plan 4e): the project open when the app last ran (always decided, so the
      // window and the menu never stay waiting)
      await reopenLast();
    }
    version = await getVersion().catch(() => "");
  });
  async function start() {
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
      await on("menu://command", runMenu),
    );
    api.uiReady().catch(() => {});
    // File › Open Recent
    await refreshRecent();
  }
  onDestroy(() => unlisten.forEach((u) => u()));

  // keep the document language and the theme in step with the state
  $effect(() => {
    document.documentElement.lang = $locale;
  });
  $effect(() => {
    document.documentElement.style.fontSize = `${$settings.ui_scale ?? 75}%`;
  });
  $effect(() => {
    document.documentElement.dataset.theme = $settings.theme;
  });
  // the native video stage shows with a project, and hides under a dialog (it would cover it)
  const stageShown = $derived($project !== null && $dialog === null);
  $effect(() => {
    api.stageShow(stageShown).catch(() => {});
  });
  // previewed devices (camera light on) close when the video is hidden; a recording goes on, and
  // the New project wizard checks the devices under its dialog
  $effect(() => {
    if (!stageShown && $dialog !== "new" && untrack(() => $previewing)) previewStop();
  });
  // the menu speaks the UI's language and follows the app's state (ADR-0010)
  $effect(() => {
    api.menuUpdate({ labels: menuLabels((k) => $t(k)) }).catch(() => {});
  });
  $effect(() => {
    const st = menuState({
      hasProject: $project !== null,
      hasVideo: $playerInfo !== null,
      hasSession: $session !== "",
      recording: $recording,
      previewing: $previewing,
      jobsRunning: $jobs.some((j) => j.state === "running"),
      panel: $panel,
      drawerOpen: $drawer.open,
      videoOnly: $videoOnly,
      recentCount: $recent.length,
      settings: $settings,
    });
    api.menuUpdate(st).catch(() => {});
  });

  // Layout A: Rust gives the stage what this page does not need. The page reports its height
  // whenever it changes (bar, drawer, banners); without a stage it fills the window anyway.
  let root: HTMLDivElement | undefined = $state();
  let reported = -1;
  function report() {
    if (!root || !stageShown) return;
    const h = Math.ceil(root.getBoundingClientRect().height);
    if (h === reported) return;
    reported = h;
    api.stagePanel(h).catch(() => {});
  }
  $effect(() => {
    if (!root) return;
    const ro = new ResizeObserver(report);
    ro.observe(root);
    return () => ro.disconnect();
  });
  $effect(() => {
    // shown again (dialog closed, project opened): Rust needs the height again
    if (stageShown) {
      reported = -1;
      report();
    }
  });
  // the header (brand, REC) shows under dialogs and in full screen; otherwise the control bar has
  // the REC indicator and the window title has the name
  const showHeader = $derived($dialog !== null || $fullscreen);

  // the REC indicator is visible whatever is on screen whenever capture runs (spec §6)
  const capture = $derived($recording && $recordStatus && CAPTURING.includes($recordStatus.state) ? $recordStatus : null);

  function key(e: KeyboardEvent) {
    // a dialog handles its own keys (Esc closes it)
    if ($dialog) return;
    const c = commandFor({ key: e.key, ctrlKey: e.ctrlKey, altKey: e.altKey, metaKey: e.metaKey, tag: (e.target as HTMLElement | null)?.tagName });
    // Space on a focused button or link activates it; shortcuts only act on the page itself
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (!c || ((tag === "BUTTON" || tag === "A") && e.key === " ")) return;
    // Esc is left alone unless it has a full screen to leave
    if (c === "exitFullscreen" && !$fullscreen) return;
    e.preventDefault();
    runCommand(c);
  }

  const SHORTCUTS: [string, string][] = [
    ["Space", "shortcuts.playPause"],
    ["← / →", "shortcuts.seek5"],
    [", / .", "shortcuts.step"],
    ["R", "shortcuts.record"],
    ["P", "shortcuts.pause"],
    ["F / F11", "shortcuts.fullscreen"],
    ["V", "shortcuts.videoOnly"],
    ["Esc", "shortcuts.exitFullscreen"],
    ["Ctrl+N", "menu.file.new"],
    ["Ctrl+O", "menu.file.open"],
    ["Ctrl+E", "menu.file.export"],
    ["Ctrl+J", "menu.jobs.show"],
    ["Ctrl+,", "menu.options.preferences"],
    ["Ctrl+Q", "menu.file.quit"],
  ];
</script>

<svelte:window onkeydown={key} />

<div class="root" class:fill={!stageShown} class:no-project={!$project} bind:this={root}>
  {#if showHeader}
    <header>
      <span class="brand">{$t("app.title")}</span>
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
  {/if}
  <ErrorBanner />
  {#if $project && $videoOnly && !$dialog}
    <div class="video-only">
      {#if capture}
        <span class="rec-global" data-testid="rec-global" role="status">
          <span class="dot" aria-hidden="true">●</span>
          {capture.state === "paused" ? $t("record.paused") : capture.state === "starting" ? $t("record.starting") : $t("record.rec")}
          {fmtTime(capture.elapsed_ms)}
        </span>
      {/if}
      <button type="button" onclick={() => videoOnly.set(false)}>{$t("bar.showControls")}</button>
    </div>
  {:else}
    <main class:workspace={$project !== null} class:empty={!$project}>
      {#if $project}
        <Workspace />
      {:else}
        <Empty />
      {/if}
    </main>
  {/if}
</div>

{#if $dialog === "new"}
  <Dialog title={$t("projects.new")}><NewProjectWizard /></Dialog>
{:else if $dialog === "projects"}
  <Dialog title={$t("projects.heading")}><Projects /></Dialog>
{:else if $dialog === "settings"}
  <Dialog title={$t("settings.heading")}><SettingsView /></Dialog>
{:else if $dialog === "shortcuts"}
  <Dialog title={$t("menu.help.shortcuts")}>
    <table class="keys">
      <tbody>
        {#each SHORTCUTS as [k, label] (k)}<tr><th scope="row"><kbd>{k}</kbd></th><td>{$t(label)}</td></tr>{/each}
      </tbody>
    </table>
  </Dialog>
{:else if $dialog === "about"}
  <Dialog title={$t("menu.help.about")}>
    <p><strong>{$t("app.title")}</strong> {version}</p>
    <p>{$t("about.licence")}</p>
  </Dialog>
{/if}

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
  /* everything is sized in rem/em, so the root size scales the whole interface (Settings › Text size) */
  :global(html) {
    font-size: 75%;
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
  .keys th {
    text-align: left;
    padding-right: 1.5rem;
    font-weight: normal;
  }
  main {
    padding: 0.5rem 1rem 1rem;
    display: grid;
    gap: 1rem;
  }
  main.workspace {
    padding: 0;
    gap: 0;
  }
  .video-only {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 1rem;
    height: 22px;
    overflow: hidden;
    padding: 0 0.6rem;
    font-size: 0.8rem;
  }
  .video-only button {
    padding: 0 0.5rem;
    line-height: 1.2;
    font-size: 0.8rem;
  }
  .root.fill {
    min-height: 100vh;
  }
  .root.no-project {
    display: flex;
    flex-direction: column;
    height: 100vh;
    min-height: 0;
  }
  main.empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    padding: 0;
    gap: 0;
    min-height: 0;
  }
  main :global(h1) {
    font-size: 1.3rem;
    margin: 0.3rem 0;
  }
  main :global(h2) {
    font-size: 1.1rem;
    margin: 0.4rem 0 0.2rem;
  }
</style>
