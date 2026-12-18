<script lang="ts">
  // Which recording session the Subtitles and Export panels work on (shared, latest by default).
  import { t } from "../i18n";
  import { project, session } from "../stores";

  const sessions = $derived($project?.sessions ?? []);
  $effect(() => {
    if (!sessions.includes($session)) session.set(sessions.at(-1) ?? "");
  });
</script>

<label>{$t("export.session")}
  <select bind:value={$session}>
    {#each sessions as s, i (s)}<option value={s}>{i + 1}. {s.slice(0, 8)}</option>{/each}
  </select>
</label>
