<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { t } from "../i18n";
  import { api, type ProjectEntry } from "../api";
  import { attempt, openProject } from "../controller";
  import { project, playerInfo, view } from "../stores";

  const VIDEO = ["mp4", "mkv", "mov", "webm", "avi", "m4v"];
  let entries = $state<ProjectEntry[]>([]);
  let name = $state("");
  let source = $state<string | null>(null);
  let unlisten: (() => void) | undefined;
  let includeSource = $state(false);
  let busy = $state(false);
  let notice = $state("");

  onMount(async () => {
    entries = (await attempt(api.projectList())) ?? [];
    try {
      unlisten = await getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type === "drop" && e.payload.paths.length) pick(e.payload.paths[0]);
      });
    } catch {
      // no drag and drop outside the app window (e.g. browser tests)
    }
  });
  onDestroy(() => unlisten?.());

  function pick(path: string) {
    source = path;
    if (!name.trim()) name = path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? "";
  }

  async function choose() {
    const f = await attempt(open({ multiple: false, directory: false, filters: [{ name: $t("projects.video"), extensions: VIDEO }] }));
    if (typeof f === "string") pick(f);
  }

  async function duplicate(e: ProjectEntry) {
    busy = true;
    const list = await attempt(api.projectDuplicate(e.path, $t("projects.copyName", { name: e.name })));
    busy = false;
    if (list) entries = list;
  }

  async function archive(e: ProjectEntry) {
    const out = await attempt(save({ defaultPath: `${e.name}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] }));
    if (typeof out !== "string") return;
    busy = true;
    notice = $t("projects.archiving");
    const r = await attempt(api.projectArchive(e.path, out, includeSource));
    busy = false;
    notice = r ? $t("projects.archived", { files: r.files, mb: (r.bytes / 1e6).toFixed(1), path: out }) : "";
  }

  async function restore() {
    const zip = await attempt(open({ multiple: false, directory: false, filters: [{ name: "Zip", extensions: ["zip"] }] }));
    if (typeof zip !== "string") return;
    busy = true;
    const list = await attempt(api.projectRestore(zip));
    busy = false;
    if (list) entries = list;
  }

  async function create() {
    if (!source) return;
    const p = await attempt(api.projectCreate(source, name.trim() || "Project"));
    if (!p) return;
    project.set(p);
    view.set("studio");
    const info = await attempt(api.playerOpen(p.path));
    if (info) playerInfo.set(info);
  }
</script>

<h1>{$t("projects.heading")}</h1>
<section aria-labelledby="new-h" class="card">
  <h2 id="new-h">{$t("projects.new")}</h2>
  <div class="row">
    <label for="pname">{$t("projects.name")}</label>
    <input id="pname" bind:value={name} />
    <label for="psource">{$t("projects.videoFile")}</label>
    <input id="psource" class="path-input" value={source ?? ""} placeholder={$t("projects.dropHint")}
      onchange={(e) => { const v = (e.currentTarget as HTMLInputElement).value.trim(); if (v) pick(v); else source = null; }} />
    <button type="button" onclick={choose}>{$t("projects.chooseVideo")}</button>
    <button type="button" disabled={!source} onclick={create}>{$t("projects.create")}</button>
  </div>
</section>
<div class="row">
  <button type="button" disabled={busy} onclick={restore}>{$t("projects.restore")}</button>
  <label><input type="checkbox" bind:checked={includeSource} /> {$t("projects.includeSource")}</label>
</div>
<p role="status">{notice}</p>
{#if entries.length === 0}
  <p>{$t("projects.empty")}</p>
{:else}
  <ul class="list">
    {#each entries as e (e.id)}
      <li>
        <span class="pname">{e.name}</span>
        <span class="path">{e.path}</span>
        {#if e.exists}
          <button type="button" aria-label={`${$t("projects.open")} ${e.name}`} onclick={() => openProject(e.path)}>{$t("projects.open")}</button>
          <button type="button" disabled={busy} aria-label={`${$t("projects.duplicate")} ${e.name}`} onclick={() => duplicate(e)}>{$t("projects.duplicate")}</button>
          <button type="button" disabled={busy} aria-label={`${$t("projects.archive")} ${e.name}…`} onclick={() => archive(e)}>{$t("projects.archive")}…</button>
        {:else}
          <span>{$t("projects.missing")}</span>
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .row,
  li {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
  .list {
    list-style: none;
    padding: 0;
    display: grid;
    gap: 0.5rem;
  }
  .pname {
    font-weight: 600;
  }
  .path-input {
    min-width: 20rem;
  }
  .path {
    font-size: 0.85em;
    word-break: break-all;
  }
</style>
