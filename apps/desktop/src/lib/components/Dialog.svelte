<script lang="ts">
  // A modal dialog over the window (native <dialog>: focus stays inside, Esc closes it).
  import type { Snippet } from "svelte";
  import { t } from "../i18n";
  import { dialog } from "../stores";

  let { title, children }: { title: string; children: Snippet } = $props();
  let el: HTMLDialogElement;
  const id = `dlg-${Math.random().toString(36).slice(2)}`;

  $effect(() => {
    el.showModal();
    return () => el.close();
  });
</script>

<dialog bind:this={el} aria-labelledby={id} onclose={() => dialog.set(null)}>
  <header>
    <h2 {id}>{title}</h2>
    <button type="button" class="close" onclick={() => dialog.set(null)}>{$t("dialog.close")}</button>
  </header>
  <div class="body">{@render children()}</div>
</dialog>

<style>
  dialog {
    width: min(60rem, 92vw);
    max-height: 88vh;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 0.5rem;
    background: var(--bg);
    color: var(--fg);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.45);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.5rem 1rem;
    border-bottom: 1px solid var(--border);
    position: sticky;
    top: 0;
    background: var(--bg);
  }
  h2 {
    margin: 0;
    font-size: 1.2rem;
  }
  .body {
    padding: 0.75rem 1rem 1rem;
    display: grid;
    gap: 0.75rem;
  }
</style>
