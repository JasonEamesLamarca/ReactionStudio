<script lang="ts">
  // File › New… (Plan 4e, owner 2026-12-19): a guided start in a dialog instead of a start page.
  // 1) the video and the name, 2) camera and microphone checked (the devices preview; the picture
  // itself is on the stage, hidden under a dialog, so this step shows whether frames and sound
  // arrive), 3) create and open. Cancel turns the devices off again.
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { get } from "svelte/store";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { t } from "../i18n";
  import { api, errorKey, toApiError, type Devices } from "../api";
  import { dialog, project, recordStatus, settings } from "../stores";
  import { clipTracker } from "../clipping";
  import { attempt, chooseVideo, createProject, deviceSel, nameFromPath, previewStop, previewing, showError, updateSettings } from "../controller";
  import CommentaryLanguage from "./CommentaryLanguage.svelte";
  import DevicePicker from "./DevicePicker.svelte";
  import Meter from "./Meter.svelte";

  let step = $state(1);
  let name = $state("");
  let source = $state<string | null>(null);
  let devices = $state<Devices | null>(null);
  let busy = $state(false);
  /** The project was created: its window keeps the devices on. */
  let created = false;
  /** The devices were previewed before the wizard opened: Cancel leaves them on. */
  const wasPreviewing = get(previewing);
  /** Why the devices did not start (step 2), or why the project was not created (step 1). */
  let deviceError = $state("");
  let createError = $state("");
  let heading = $state<HTMLHeadingElement | null>(null);
  let unlisten: (() => void) | undefined;

  onMount(async () => {
    try {
      unlisten = await getCurrentWebview().onDragDropEvent((e) => {
        if (step === 1 && e.payload.type === "drop" && e.payload.paths.length) pick(e.payload.paths[0]);
      });
    } catch {
      // no drag and drop outside the app window (e.g. browser tests)
    }
  });
  onDestroy(() => {
    unlisten?.();
    if (!created && !wasPreviewing && get(previewing)) void previewStop();
  });

  function pick(path: string) {
    source = path;
    createError = "";
    if (!name.trim()) name = nameFromPath(path);
  }

  async function choose() {
    const f = await chooseVideo();
    if (f) pick(f);
  }

  async function next() {
    if (step === 1) {
      if (!devices) {
        const d = await attempt(api.devicesList());
        devices = d ?? { cameras: [], mics: [], warnings: [] };
        deviceSel.update((s) => ({ ...s, camera: s.camera ?? devices?.cameras[0]?.id ?? null }));
      }
      step = 2;
    } else if (step === 2) {
      step = 3;
    }
  }

  // on the devices step the chosen devices are previewed (again when the choice changes); an
  // error is shown here, not in the window's banner under this dialog (review I-2)
  async function preview() {
    const s = get(deviceSel);
    deviceError = "";
    try {
      await api.previewStart({ camera: s.camera, mic: s.mic, gain_db: s.gain_db });
      previewing.set(true);
    } catch (e) {
      deviceError = toApiError(e).message || $t(errorKey(e));
    }
  }
  $effect(() => {
    if (step !== 2) return;
    void $deviceSel.camera;
    void $deviceSel.mic;
    untrack(() => void preview());
  });

  // each step's heading takes the focus, so the keyboard and a screen reader follow (review M-1)
  let firstStep = true;
  $effect(() => {
    void step;
    if (firstStep) {
      firstStep = false;
      return;
    }
    void tick().then(() => heading?.focus());
  });

  async function create() {
    if (!source || busy) return;
    busy = true;
    created = true;
    let failed: unknown = undefined;
    await createProject(source, name, (e) => (failed = e ?? new Error("create failed")));
    busy = false;
    if (get(project) && failed === undefined) return;
    created = false;
    if (toApiError(failed).code === "folder_blocked") {
      // the fix is in the window (another projects folder): close and show the banner's button
      showError(failed);
      dialog.set(null);
      return;
    }
    // most often the video cannot be used: back to the video step with the reason (review I-3)
    createError = toApiError(failed).message || $t(errorKey(failed));
    step = 1;
  }

  const pv = $derived($recordStatus?.state === "previewing" ? $recordStatus : null);
  // spec §9 clipping detection: the meter's microphone overloads
  const clips = clipTracker();
  const clipping = $derived(clips(pv?.mic_clipped, Date.now()));
  const cameraKey = $derived(
    (devices && devices.cameras.length === 0) || deviceError ? "wizard.cameraFail"
      : pv?.camera_ok ? "wizard.cameraOk" : pv?.error ? "wizard.cameraFail" : "wizard.cameraWait",
  );
  const micKey = $derived(deviceError ? "wizard.micFail" : pv?.mic_ok ? "wizard.micOk" : pv?.error ? "wizard.micFail" : "wizard.micWait");
  const deviceName = (list: { id: string; name: string }[] | undefined, id: string | null) =>
    (id && list?.find((d) => d.id === id)?.name) || $t("record.defaultDevice");
  const canNext = $derived(step !== 1 || (!!source && name.trim() !== ""));
</script>

<div class="wizard">
  <p class="step" aria-live="polite">{$t("wizard.step", { n: step })}</p>
  {#if step === 1}
    <h3 tabindex="-1" bind:this={heading}>{$t("wizard.videoHeading")}</h3>
    <p class="detail">{$t("wizard.videoDetail")}</p>
    {#if createError}<p class="error" role="alert">{createError}</p>{/if}
    <div class="row">
      <button type="button" onclick={choose}>{$t("projects.chooseVideo")}</button>
      <span class="hint">{$t("projects.dropHint")}</span>
    </div>
    <div class="field">
      <label for="psource">{$t("projects.videoFile")}</label>
      <input id="psource" class="path" value={source ?? ""}
        onchange={(e) => { const v = (e.currentTarget as HTMLInputElement).value.trim(); if (v) pick(v); else source = null; }} />
    </div>
    <div class="field">
      <label for="pname">{$t("projects.name")}</label>
      <input id="pname" bind:value={name} />
    </div>
    <div class="field">
      <CommentaryLanguage id="wizard-language" value={$settings.transcribe_language ?? "auto"} onchange={(v) => updateSettings({ transcribe_language: v })} />
      <span class="hint">{$t("wizard.languageHint")}</span>
    </div>
  {:else if step === 2}
    <h3 tabindex="-1" bind:this={heading}>{$t("wizard.devicesHeading")}</h3>
    <p class="detail">{$t("wizard.devicesDetail")}</p>
    <div class="row">
      <DevicePicker id="wizard-camera" labelKey="record.camera" options={devices?.cameras ?? []} bind:value={$deviceSel.camera} />
      <DevicePicker id="wizard-mic" labelKey="record.mic" options={devices?.mics ?? []} allowDefault bind:value={$deviceSel.mic} />
    </div>
    <ul class="checks" aria-live="polite">
      <li class:ok={cameraKey === "wizard.cameraOk"}>{$t(cameraKey)}</li>
      <li class:ok={micKey === "wizard.micOk"}>{$t(micKey)}</li>
    </ul>
    {#if deviceError}<p class="error" role="alert">{deviceError}</p>{/if}
    <Meter db={pv?.mic_peak_db ?? -60} />
    {#if clipping}<p class="error" data-testid="mic-clipping" role="status">{$t("record.clipping")}</p>{/if}
  {:else}
    <h3 tabindex="-1" bind:this={heading}>{$t("wizard.readyHeading")}</h3>
    <dl>
      <dt>{$t("projects.name")}</dt><dd>{name.trim()}</dd>
      <dt>{$t("projects.videoFile")}</dt><dd class="path">{source}</dd>
      <dt>{$t("record.camera")}</dt><dd>{deviceName(devices?.cameras, $deviceSel.camera)}</dd>
      <dt>{$t("record.mic")}</dt><dd>{deviceName(devices?.mics, $deviceSel.mic)}</dd>
    </dl>
    <p class="detail">{$t("wizard.readyDetail")}</p>
  {/if}
  <div class="buttons">
    <button type="button" onclick={() => dialog.set(null)}>{$t("wizard.cancel")}</button>
    <span class="spacer"></span>
    {#if step > 1}
      <button type="button" onclick={() => (step -= 1)} disabled={busy}>{$t("wizard.back")}</button>
    {/if}
    {#if step < 3}
      <button type="button" class="primary" disabled={!canNext} onclick={next}>{$t("wizard.next")}</button>
    {:else}
      <button type="button" class="primary" disabled={busy} onclick={create}>{$t("wizard.create")}</button>
    {/if}
  </div>
</div>

<style>
  .wizard {
    display: grid;
    gap: 0.6rem;
  }
  .step {
    margin: 0;
    font-size: 0.85em;
  }
  h3 {
    margin: 0;
    font-size: 1.05rem;
  }
  .detail {
    margin: 0;
  }
  .error {
    margin: 0;
    padding: 0.4rem 0.6rem;
    background: var(--warn-bg);
    color: var(--warn-fg);
    border-left: 3px solid var(--rec);
    word-break: break-word;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
  .field {
    display: grid;
    gap: 0.2rem;
  }
  .hint {
    font-size: 0.9em;
  }
  .path {
    word-break: break-all;
  }
  input.path {
    min-width: 20rem;
  }
  .checks {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.2rem;
  }
  .checks li::before {
    content: "○ ";
  }
  .checks li.ok::before {
    content: "✓ ";
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.3rem 1rem;
    margin: 0;
  }
  dt {
    font-weight: 600;
  }
  dd {
    margin: 0;
  }
  .buttons {
    display: flex;
    gap: 0.5rem;
    border-top: 1px solid var(--border);
    padding-top: 0.6rem;
  }
  .spacer {
    flex: 1;
  }
  .primary {
    background: var(--accent);
    color: var(--bg);
    border-color: var(--accent);
    font-weight: 600;
  }
</style>
