<script lang="ts">
  // The status line under the workspace: running jobs at a glance, and the last notice.
  import { t } from "../i18n";
  import { jobs, notice, panel } from "../stores";

  const running = $derived($jobs.filter((j) => j.state === "running"));
  const pct = $derived(running.length ? Math.round((running.reduce((a, j) => a + j.fraction, 0) / running.length) * 100) : 0);
</script>

<footer class="status">
  <p role="status" data-testid="job-bar">
    {#if running.length}
      {$t("jobs.runningCount", { n: running.length, pct })}
    {:else if $jobs.length}
      {$t("jobs.allDone")}
    {/if}
    {#if $notice}<span class="notice">{$notice}</span>{/if}
  </p>
  {#if $jobs.length}
    <button type="button" onclick={() => panel.set("jobs")}>{$t("menu.jobs.show")}</button>
  {/if}
</footer>

<style>
  .status {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    border-top: 1px solid var(--border);
    padding-top: 0.4rem;
    min-height: 2rem;
  }
  p {
    margin: 0;
  }
  .notice {
    margin-left: 1rem;
  }
</style>
