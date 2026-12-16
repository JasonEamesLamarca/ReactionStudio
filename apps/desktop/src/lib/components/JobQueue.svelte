<script lang="ts">
  import { t } from "../i18n";
  import { api, errorKey } from "../api";
  import { jobs } from "../stores";
  import { attempt } from "../controller";
</script>

<section class="jobs" aria-labelledby="jobs-h">
  <h2 id="jobs-h">{$t("jobs.heading")}</h2>
  {#if $jobs.length === 0}
    <p>{$t("jobs.empty")}</p>
  {:else}
    <ul>
      {#each $jobs as j (j.id)}
        {@const pct = Math.round(j.fraction * 100)}
        <li>
          <span class="name">{j.label}</span>
          <div class="bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={pct}
            aria-label={$t("jobs.progress", { name: j.label })}>
            <div class="fill" style:width="{pct}%"></div>
          </div>
          {#if j.state === "running"}
            <span>{$t("jobs.running")} {pct} %</span>
            <button type="button" onclick={() => attempt(api.jobCancel(j.id))}>{$t("jobs.cancel")}</button>
          {:else if j.state === "done"}
            <span>{$t("jobs.done")}</span>
            {#if j.outputs?.length}<span class="out">{j.outputs.join(", ")}</span>{/if}
          {:else}
            <span>{j.error?.code === "cancelled" ? $t("error.cancelled") : `${$t("jobs.failed")}: ${$t(errorKey(j.error))}`}</span>
            {#if j.error && j.error.code !== "cancelled"}<details><summary>{$t("error.details")}</summary><pre>{j.error.message}</pre></details>{/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  ul {
    list-style: none;
    padding: 0;
    display: grid;
    gap: 0.6rem;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
  .bar {
    width: 12rem;
    height: 0.6rem;
    border: 1px solid var(--border);
    border-radius: 0.3rem;
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--accent);
  }
  .out {
    font-size: 0.85em;
    word-break: break-all;
  }
</style>
