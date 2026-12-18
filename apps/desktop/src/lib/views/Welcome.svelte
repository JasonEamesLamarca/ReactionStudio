<script lang="ts">
  // The start page, without a project: what to do, in three steps, and the projects.
  import { t } from "../i18n";
  import { newProject } from "../controller";
  import Projects from "./Projects.svelte";
</script>

<h1>{$t("welcome.heading")}</h1>
<ol class="steps">
  <li>
    <strong>{$t("welcome.step1")}</strong>
    <span>{$t("welcome.step1Detail")}</span>
    <button type="button" class="primary" onclick={newProject}>{$t("welcome.chooseVideo")}</button>
  </li>
  <li><strong>{$t("welcome.step2")}</strong> <span>{$t("welcome.step2Detail")}</span></li>
  <li><strong>{$t("welcome.step3")}</strong> <span>{$t("welcome.step3Detail")}</span></li>
</ol>
<p class="hint">{$t("welcome.menuHint")}</p>
<h2>{$t("projects.heading")}</h2>
<Projects />

<style>
  .steps {
    display: grid;
    gap: 0.6rem;
    padding-left: 1.4rem;
    margin: 0;
  }
  .steps li {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 0.8rem;
    align-items: center;
  }
  .primary {
    background: var(--accent);
    color: var(--bg);
    border-color: var(--accent);
    font-weight: 600;
  }
  .hint {
    margin: 0;
    font-size: 0.9em;
  }
  h2 {
    font-size: 1.1rem;
    margin: 0.5rem 0 0;
  }
</style>
