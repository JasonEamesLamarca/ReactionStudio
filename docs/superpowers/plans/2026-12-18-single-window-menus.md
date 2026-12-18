# Plan 4c — One window with menus, and an audio mixer

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Replace the four screens (Projects / Studio / Export / Settings) with one window that has a
native File / Edit / View / Record / Jobs / Options / Help menu bar, and add the audio mixer that spec §9
and §16 require ("interactive audio mixer … separate original, commentary and mixed audio level controls").

**Why:** owner feedback on linux-laptop (2026-12-17): "I would like a single interface with all options instead
of different screens (project/studio/export/settings). Perhaps a drop down menu from the top using the
traditional File/edit/view/jobs/options menu structure." On winarm-laptop: "the user interface is not user
friendly", and "making a reaction video easy by default but allowing to finetune with full control of all
parameters and options". On 2026-12-18 the owner asked to go ahead without the planned design session
("proceed with all the list of changes … update the application end to end to cover all new requirements").
The design decisions below were therefore made by Claude and are recorded as rulings for the owner to review.

**Spec:** `docs/MASTER_PROMPT.md` §9 (audio), §16 (user interface). ADR-0005 (native stage).

## Design (decisions)

1. **Native menu bar, not a web drop-down.** The video stage is a native surface at the top of the window
   (ADR-0005); a menu drawn in the webview would sit under the video. Tauri's menu (muda 0.19.3) gives a real
   OS menu bar above the stage on Linux (GTK `MenuBar`, verified: muda packs it at index 0 of the window vbox)
   and Windows (HMENU, outside the client area). Keyboard access (Alt / F10, accelerators) comes with it.
2. **One menu table** `apps/desktop/src/lib/menu-table.json` read by Rust (`include_str!`, builds the menu with
   English labels from `en.json`) and by the UI (translated labels, enabled/checked state, dispatch). Clicks
   reach the UI as the event `menu://command` with the item id. The UI pushes labels and state with the
   command `menu_update`; unknown ids are refused.
3. **Menus** (owner's five plus Record and Help; ruling: recording and playback need a home, and Help holds
   the shortcut list):
   - File: New project… (Ctrl+N), Open project… (Ctrl+O), Close project, Duplicate project,
     Archive project…, Restore from archive…, Export… (Ctrl+E), Quit (Ctrl+Q).
   - Edit: Picture-in-picture layout, Audio mix, Subtitles.
   - View: Record, Layout, Audio mix, Subtitles, Export, Jobs (one panel at a time), Full screen (F11).
   - Record: Camera preview, Start / stop recording, Pause / resume, Play / pause video.
   - Jobs: Show jobs (Ctrl+J), Transcribe latest recording, Cancel all jobs.
   - Options: Settings… (Ctrl+,; first named Preferences, renamed to match the dialog), Advanced mode (check), Transcribe after recording (check),
     Theme: system / light / dark (checks).
   - Help: Keyboard shortcuts, About ReactionStudio.
4. **One workspace.** No project: a welcome page (three numbered steps, new project form, recent projects).
   With a project: transport bar, a tab strip (Recording · Layout · Audio mix · Subtitles · Export · Jobs) and one
   panel, and a job status line at the bottom. Settings, Open project and Keyboard shortcuts are modal
   `<dialog>`s; the stage is hidden while a dialog is open (the webview then gets the whole window).
5. **Audio mixer panel.** Original level, commentary level, ducking amount (0 = off) always; attack, release,
   loudness target and true-peak ceiling in advanced mode; "Reset to defaults" (−6 dB, 0 dB, 18 dB, 120 ms,
   600 ms, −16 LUFS, −1 dBTP). Saved in the project's export settings. Rust refuses values outside:
   gains −60…+12 dB, attenuation 0…40 dB, attack 1…2000 ms, release 10…5000 ms, LUFS −40…−5,
   true peak −9…0 dBTP, non-finite values.
   Live preview of the mix while playing is **not** in this plan (the player plays the source only); the
   mix is heard in the export. Reported to the owner as open.

## Tasks

### Task 1: menu table, Rust menu and `menu_update`
- Test (Rust, `src-tauri/src/menu.rs` unit tests): `table_ids_are_unique`, `every_label_key_is_in_en_json`,
  `update_rejects_unknown_ids`, `accelerators_parse`.
- Code: `menu.rs` (`MenuTable` from `menu-table.json`, `build(app)`, `validate_update`), `menu_update` command,
  `menu://command` emit, stage attach below the menu bar on Linux (index = leading `MenuBar` children).
- Verify: `cargo test -p rs-app menu`; stage selftest still paints.

### Task 2: single window
- Tests first (Playwright): welcome page shown without a project; `menu://command` `file.open` opens the
  projects dialog; `view.export` shows the Export panel; tabs switch panels; `options.preferences` opens the
  settings dialog and `stage_show(false)` is sent while it is open; `menu_update` receives translated labels
  after a language change. Existing specs move from nav links to tabs / menu events. vitest: `menuState()`.
- Code: `stores.ts` (`panel`, `dialog`), `menu.ts`, `App.svelte`, `Workspace.svelte`, `Welcome.svelte`,
  `Dialog.svelte`, panel split of `Export.svelte` (subtitles move to their own panel), `JobBar.svelte`.

### Task 3: audio mixer
- Test (Rust): `mix_out_of_range_is_refused`; (Playwright) mixer saves the levels, reset restores defaults,
  advanced fields only in advanced mode.
- Code: `MixSettings` type in `api.ts`, `AudioMixer.svelte`, validation in `project_settings_set`.

### Task 4: WebDriver, docs, gates
- WebDriver session uses the tab instead of the "Export" link. User-facing docs and both hardware checklists
  get the new layout. ADR-0010. Full Linux and Windows gates, packages to the laptops.

## Review Focus
- Menu accelerators must not fire while typing in a text field (only modifier / F-key accelerators are used).
- A dialog opened during a recording must not stop the recording (only the stage is hidden).
- Closing the project while recording: refused with a banner, not a silent stop.
- Language change rewrites every menu label.
- Esc closes a dialog first, then leaves full screen.
