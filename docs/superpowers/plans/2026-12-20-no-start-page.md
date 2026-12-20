# Plan 4e — No start page: reopen last project, File › New wizard, File › Open Recent

## Context

**Where the project stands (verified 2026-12-19):** Plans 1, 2, 3, 4/4b/4c and 4d are all merged to
`main` (PR #1–#6, last `28d68c5`, PR #6 merged 2026-12-19 02:42). `git diff origin/main plan4d-layout-export`
is empty. Local `main` is behind `origin/main` (needs a fast-forward). No open PRs. No CI workflows yet.

Open, not done (from `docs/plan/STATUS.md`):
- Hardware: desktop app never run by a person on linux-laptop/winarm-laptop (CLI only). Owner: **not now**.
- §9 audio processing: no AEC, noise suppression, HPF, EQ, compressor, clipping detection; no live mix preview.
- Burned-in subtitles, H.265/AV1, live transcription, floating toolbox, 4 minor Plan 4d review items.
- Plan 5: macOS (needs app menu + Edit items, review I-5), Android, iOS, CI, release, publication.
- Owner actions: lab quota raise (D3), scrub hostnames before public, delete deploy keys later.
- `docs/plan/EXECUTION_PLAN.md` §6 table is stale (Plan 4 "branch", Plan 4d row describes audio work).

**Owner's request (this session):** the start page ("Make a reaction video in three steps" + project
list, `apps/desktop/src/lib/views/Welcome.svelte`) goes. Decisions taken:
- At launch, **reopen the last project** (video stage and control bar, as in Layout A). If there is none
  (first run, it was closed with File › Close, or its folder is gone): the **empty video stage** with the
  greyed control bar and one quiet line "File › New… or File › Open…". Camera stays off until asked.
- **File › New…** opens a **wizard dialog**: 1) pick the video and name, 2) check camera and microphone
  (preview + meter, devices chosen), 3) ready: closes into the workspace with that project open.
- **File › Open…** is the **native folder picker** (pick a project folder).
- **File › Open Recent** submenu: last ~8 projects (from the SQLite index, newest first; opening a project
  already bumps `updated_utc` via `touch_index`), plus "Clear list" optional — keep it to the list.
- The project list with duplicate/archive/restore moves to **File › Manage projects…** (the existing
  `Projects.svelte` in a dialog, minus its "new project" form).

§9 audio processing is the next plan after this one (recommended), unless the owner reorders.

## Approach

Branch `plan4e-no-start-page` from up-to-date `main`. TDD per task (test RED first), all builds and
tests in the lab-host lab (`lab` skill, project `reactionstudio`), Linux first, then Windows.

### Task 0 — housekeeping
- Fast-forward local `main`; branch from it.
- Fix the stale `EXECUTION_PLAN.md` §6 table (Plans 4, 4d merged; add 4e; §9 audio becomes the next plan).

### Task 1 — remember and reopen the last project
- `apps/desktop/src-tauri/src/commands/settings.rs`: add `last_project: Option<PathBuf>` to `Settings`
  (struct is `#[serde(default)]`, so old settings files still load). Set on `project_open`/create
  (`commands/project.rs`, next to `touch_index`), cleared by File › Close.
- `App.svelte` `onMount`: after `settingsGet`, if `last_project` is set and its `project.json` exists,
  `openProject(path)` (controller.ts); if it fails, clear it and fall back to the empty stage, no banner
  for a missing folder (just the empty stage), a banner for a real error.
- Rust unit test for set/clear; Playwright test: launch with `last_project` → workspace "Demo" shown.

### Task 2 — empty stage instead of the start page
- `App.svelte`: replace `<Welcome />` with an empty-state view: Layout A frame (dark area where the
  stage goes, `ControlBar` with transport/record disabled) and the hint line. The native stage stays hidden
  without a project (`stageShown` unchanged), so the dark area is drawn by the page.
- Delete `views/Welcome.svelte` and the `welcome.*` keys in all four locales (en/es/ca/fr); add the hint key.
- `menu.ts`/`menuState`: items needing a project stay disabled (already driven by `hasProject`).
- Update Playwright tests that assert the old heading: `single-window.spec.ts` (lines 8, 81),
  `locale.spec.ts`, `a11y.spec.ts` (h1 expectation; keep an accessible heading or landmark for the
  empty state).

### Task 3 — File › Open… (folder picker), File › Manage projects…
- `controller.ts` `runMenu`: `file.open` → `open({ directory: true })` from `@tauri-apps/plugin-dialog`
  (already used in `newProject`/`restoreProject`) → `openProject(path)`; a non-project folder gives the
  existing "is not a ReactionStudio project" error banner.
- New menu item `file.manage` → `dialog.set("projects")`; `Projects.svelte` loses the "new project" card
  (creation is the wizard's job), keeps list/duplicate/archive/restore.

### Task 4 — File › Open Recent submenu (native menu)
- `menu-table.json`: a new item kind for a dynamic submenu (`{ "id": "file.recent", "label": ..., "submenu": "dynamic" }`).
- `src-tauri/src/menu.rs`: build it as an empty `Submenu`; new `AppMenu::set_recent(entries)` that removes
  and re-adds items with ids `file.recent.<n>` (labels = project names, disabled/hidden if missing); new
  command `menu_recent` in `lib.rs`, or Rust fills it itself after each open/create/close from
  `project_list()` (preferred: no extra IPC, Rust owns both). Menu click `file.recent.<n>` → Rust resolves
  the path and emits `menu://command` with a payload, or the UI asks `projectList()` and opens entry n.
- Keep `validate_update`/`item_ids` consistent with dynamic ids (extend the existing menu unit tests,
  "menu 8/8").
- Rust unit tests for the recent list (order, max 8, missing folders skipped); Playwright via the mock
  menu event.

### Task 5 — File › New… wizard
- New `components/NewProjectWizard.svelte` in the existing `Dialog.svelte`, `dialog` store value `"new"`.
  Steps: 1) video (choose button + drag and drop, reusing `Projects.svelte`'s `pick`/`choose` logic and
  `VIDEO_EXTENSIONS`) and name; 2) devices: reuse `DevicePicker.svelte`, `Meter.svelte` and
  `previewStart`/`previewStop` (controller.ts) — note the native stage is hidden under a dialog, so the
  step shows device names, mic meter and a "camera OK" check rather than the picture (or the wizard is a
  side panel, decide while building; prefer the simple check); 3) summary + "Create and open" →
  `createProject(source, name)` (controller.ts). Back/Next/Cancel, Esc cancels, keyboard and screen-reader
  accessible (role, focus order, step announced), all strings in en/es/ca/fr.
- `file.new` and Ctrl+N open the wizard instead of the bare file picker.
- Playwright: full wizard path with the mock (creates "Demo", workspace shown), cancel path, a11y check.

### Task 6 — docs and gates
- ADR-0010 addendum (start page removed, reopen-last, Open/Recent/Manage, wizard); `docs/plan/STATUS.md`
  row for Plan 4e; README/user docs if they mention the start page (grep "three steps").
- Final fresh-reviewer pass (requesting-code-review), fix findings RED→GREEN, PR to `main`, merge when
  lab gates are green (owner rule).

## Verification (all in the lab)
- Linux LXC: `cargo fmt --check`, clippy ×2, `cargo deny check`, workspace tests, svelte-check 0/0,
  vitest, Playwright full suite (67 + new) — quote counts; WebDriver run under Xvfb (adjust specs if they
  click the old start page), stage self-test; screenshots of: first launch (empty stage), relaunch
  (last project reopened), File menu with Open Recent, each wizard step — checked by eye.
- Windows VM (desktop session `gpx-ui`): clippy, workspace, WebDriver 3/3, stage self-test, native menu
  with Open Recent screenshot.
- Not tested on hardware (owner: hardware session not now) — reported as such.

## After this plan (recommended order)
1. Plan 5: §9 audio processing (AEC with the playback reference, noise suppression, HPF, compressor,
   clipping detection, headphone advice, live mix preview).
2. Owner hardware session (app on linux-laptop/winarm-laptop, clap test) when available.
3. Plan 6: CI + macOS (app menu, I-5), Android/iOS; then release readiness and publication.
