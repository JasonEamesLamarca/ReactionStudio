<script lang="ts">
  // The language spoken in the commentary: "auto" (Whisper detects it) or a language code.
  import { t } from "../i18n";
  import { AUTO_LANGUAGE, COMMENTARY_LANGUAGES } from "../api";

  let { id, value, onchange }: { id: string; value: string; onchange: (v: string) => void } = $props();
</script>

<label for={id}>{$t("settings.transcribeLanguage")}</label>
<select {id} {value} onchange={(e) => onchange((e.currentTarget as HTMLSelectElement).value)}>
  <option value={AUTO_LANGUAGE}>{$t("settings.languageAuto")}</option>
  {#each COMMENTARY_LANGUAGES as [code, name] (code)}<option value={code} lang={code}>{name}</option>{/each}
</select>
