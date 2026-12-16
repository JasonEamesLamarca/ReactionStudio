<script lang="ts">
  import { t } from "../i18n";
  import { project } from "../stores";
  import Transport from "../components/Transport.svelte";
  import RecordPanel from "../components/RecordPanel.svelte";
  import PipEditor from "../components/PipEditor.svelte";
</script>

<h1>{$t("nav.studio")}{#if $project}: {$project.name}{/if}</h1>
{#if !$project}
  <p>{$t("studio.noProject")}</p>
{:else}
  <!-- the video itself is the native stage above this page (spec §3) -->
  <Transport />
  <RecordPanel />
  <PipEditor />
{/if}
