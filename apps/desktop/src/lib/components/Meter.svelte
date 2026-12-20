<script lang="ts">
  import { t } from "../i18n";
  let { db, compact = false, label }: { db: number; compact?: boolean; label?: string } = $props();
  const shown = $derived(Math.max(-60, Math.min(0, Number.isFinite(db) ? db : -60)));
</script>

<div class="meter" class:compact>
  <meter min="-60" max="0" low="-18" high="-6" optimum="-30" value={shown} aria-label={label ?? $t("record.level")}></meter>
  <span aria-hidden="true">{shown.toFixed(0)} dB</span>
</div>

<style>
  .meter {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }
  meter {
    width: 10rem;
  }
  .compact meter {
    width: 5rem;
  }
  .compact span {
    font-size: 0.85em;
    min-width: 3.5em;
  }
</style>
