<script lang="ts">
  // File › Manage projects… (Plan 4e): the projects with open, duplicate, archive and restore.
  // New projects are made with the File › New… wizard.
  import { onMount } from "svelte";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { t } from "../i18n";
  import { api, type ProjectEntry } from "../api";
  import { attempt, openProject, refreshRecent } from "../controller";
  let entries = $state<ProjectEntry[]>([]);
  let includeSource = $state(false);
  let busy = $state(false);
  let notice = $state("");

  onMount(async () => {
    entries = (await attempt(api.projectList())) ?? [];
  });

  async function duplicate(e: ProjectEntry) {
    busy = true;
    const list = await attempt(api.projectDuplicate(e.path, $t("projects.copyName", { name: e.name })));
    busy = false;
    if (list) {
      entries = list;
      await refreshRecent();
    }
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
    if (list) {
      entries = list;
      await refreshRecent();
    }
  }
</script>

<div class="row">
  <button type="button" disabled={busy} onclick={restore}>{$t("projects.restore")}</button>
  <label><input type="checkbox" bind:checked={includeSource} /> {$t("projects.includeSource")}</label>
</div>
<p role="status">{notice}</p>
<h2>{$t("projects.list")}</h2>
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
  .path {
    font-size: 0.85em;
    word-break: break-all;
  }
</style>
