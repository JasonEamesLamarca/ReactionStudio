<script lang="ts">
  // The start page, without a project: what to do, in three steps, and the projects.
  import { t } from "../i18n";
  import { newProject } from "../controller";
  import Projects from "./Projects.svelte";
</script>

<h1>{$t("welcome.heading")}</h1>
<ol class="steps">
  <li>
    <span class="n" aria-hidden="true">1</span>
    <strong>{$t("welcome.step1")}</strong>
    <span>{$t("welcome.step1Detail")}</span>
    <button type="button" class="primary" onclick={newProject}>{$t("welcome.chooseVideo")}</button>
  </li>
  <li><span class="n" aria-hidden="true">2</span> <strong>{$t("welcome.step2")}</strong> <span>{$t("welcome.step2Detail")}</span></li>
  <li><span class="n" aria-hidden="true">3</span> <strong>{$t("welcome.step3")}</strong> <span>{$t("welcome.step3Detail")}</span></li>
</ol>
<p class="hint">{$t("welcome.menuHint")}</p>
<Projects />

<style>
  .steps {
    display: grid;
    gap: 0.6rem;
    list-style: none;
    padding: 0;
    margin: 0;
  }
  /* flex items lose the list numbers: drawn here (the list itself is still an <ol>) */
  .n {
    display: inline-grid;
    place-items: center;
    width: 1.6rem;
    height: 1.6rem;
    border-radius: 50%;
    background: var(--accent);
    color: var(--bg);
    font-weight: 700;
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
</style>
