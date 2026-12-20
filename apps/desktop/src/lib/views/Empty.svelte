<script lang="ts">
  // The window without a project (Plan 4e, owner 2026-12-19: no start page). The dark area is where
  // the video goes, with one quiet line; the bar under it is the control bar, not usable yet. The
  // camera stays off. New and Open are also in the File menu.
  import { t } from "../i18n";
  import { newProject, openFolder, starting } from "../controller";
</script>

<!-- while the last project reopens at launch the area stays dark and quiet (no flash) -->
<section class="empty" aria-labelledby={$starting ? undefined : "empty-h"} aria-busy={$starting}>
  <div class="screen">
    {#if !$starting}
      <h1 id="empty-h">{$t("empty.heading")}</h1>
      <p>
        {$t("empty.start")}
        <button type="button" class="link" onclick={newProject}>{$t("menu.file.new")}</button>
        {$t("empty.or")}
        <button type="button" class="link" onclick={openFolder}>{$t("menu.file.open")}</button>
        {$t("empty.menu")}
      </p>
    {/if}
  </div>
  <div class="bar">
    <button type="button" class="rec-btn" disabled>{$t("record.start")}</button>
    <button type="button" disabled>{$t("transport.play")}</button>
    <input class="seek" type="range" min="0" max="0" value="0" disabled aria-label={$t("transport.seek")} />
    <span class="time">0:00 / 0:00</span>
  </div>
</section>

<style>
  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .screen {
    flex: 1;
    display: grid;
    place-content: center;
    gap: 0.4rem;
    padding: 1rem;
    text-align: center;
    background: #111;
    color: #d4d4d4;
  }
  h1 {
    margin: 0;
    font-size: 1.1rem;
    font-weight: 600;
  }
  p {
    margin: 0;
    font-size: 0.9rem;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: #8ab4f8;
    text-decoration: underline;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 0.4rem 1rem;
    padding: 0.3rem 0.6rem;
    border-top: 1px solid var(--border);
  }
  .bar button {
    padding: 0.2rem 0.6rem;
  }
  .rec-btn {
    font-weight: 700;
    color: var(--rec);
  }
  .seek {
    flex: 1 1 8rem;
    min-width: 6rem;
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
</style>
