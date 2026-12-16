<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  onMount(() => {
    invoke("ui_ready").catch(() => {});
  });
</script>

<main>
  <h1>ReactionStudio</h1>
</main>
