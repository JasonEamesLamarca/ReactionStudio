<script lang="ts">
  import { t } from "../i18n";
  import { banner } from "../stores";
</script>

{#if $banner}
  <div class="banner" role="alert">
    <strong>{$t($banner.titleKey)}</strong>
    {#if $banner.action}
      <button type="button" onclick={() => { const a = $banner?.action; banner.set(null); a?.run(); }}>
        {$t($banner.action.labelKey)}
      </button>
    {/if}
    <button type="button" class="dismiss" onclick={() => banner.set(null)}>{$t("error.dismiss")}</button>
    {#if $banner.detail}
      <details>
        <summary>{$t("error.details")}</summary>
        <pre>{$banner.detail}</pre>
      </details>
    {/if}
  </div>
{/if}

<style>
  .banner {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    padding: 0.6rem 1rem;
    background: var(--warn-bg);
    color: var(--warn-fg);
    border-bottom: 1px solid var(--border);
  }
  details {
    flex-basis: 100%;
  }
  pre {
    white-space: pre-wrap;
    margin: 0.3rem 0 0;
  }
</style>
