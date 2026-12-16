<script lang="ts">
  import { t } from "../i18n";
  type Opt = { id: string; name: string };
  let {
    id,
    labelKey,
    options,
    value = $bindable(),
    allowDefault = false,
    disabled = false,
  }: { id: string; labelKey: string; options: Opt[]; value: string | null; allowDefault?: boolean; disabled?: boolean } = $props();
</script>

<div class="field">
  <label for={id}>{$t(labelKey)}</label>
  <select
    {id}
    {disabled}
    value={value ?? ""}
    onchange={(e) => (value = (e.currentTarget as HTMLSelectElement).value || null)}
  >
    {#if allowDefault}
      <option value="">{$t("record.defaultDevice")}</option>
    {/if}
    {#each options as o (o.id)}
      <option value={o.id}>{o.name}</option>
    {/each}
  </select>
</div>
