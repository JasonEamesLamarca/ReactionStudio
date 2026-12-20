# ADR-0010: One window with a native menu bar; the audio mixer

- Status: Accepted (2026-12-18, Plan 4c; owner request, design by Claude, for owner review)

## Context
After the first hardware sessions (2026-12-17) the owner asked for "a single interface with all
options instead of different screens (project/studio/export/settings). Perhaps a drop down menu from
the top using the traditional File/edit/view/jobs/options menu structure", found the interface "not
user friendly", and asked for a reaction video that is "easy by default but allowing to finetune with
full control of all parameters and options". On 2026-12-18 the owner asked to go ahead without the
planned design session. Spec §16 lists what the main application contains (project browser, video,
recording controls, audio mixer, subtitle editor, PiP editor, export wizard, processing queue,
settings) and asks for a simple and an advanced mode. The app had no audio mixer controls at all: the
mix was sent back to Rust unchanged.

The video is drawn by Rust on a native surface at the top of the window (ADR-0005), with the webview
below it. A menu drawn by the web page would start under the video.

## Decision
- **Native menu bar** (Tauri menu, muda 0.19.3): File, Edit, View, Record, Jobs, Options, Help. It is
  above the video on Linux (GTK `MenuBar`, packed at index 0 of the window box; the stage is packed
  after it) and on Windows (HMENU, outside the client area). Record and Help were added to the owner's
  five: recording and playback need a home, and Help lists the keyboard shortcuts.
- **One table** (`apps/desktop/src/lib/menu-table.json`) for Rust and the UI. Rust builds the menu
  with the English labels; the UI sends translated labels and the enabled / checked state with
  `menu_update` (unknown ids refused); clicks reach the UI as `menu://command`. File › Quit closes
  the window in Rust, so a running recording is saved as on any close.
- Accelerators only with Ctrl (Cmd) or a function key; the single-key shortcuts (Space, R, P, F…)
  stay in the page, where they are ignored while typing.
- **One workspace**: without a project, a start page with three steps and the projects; with one,
  the transport, tabs (Recording, Layout, Audio mix, Subtitles, Export, Jobs) that View and Edit also
  drive, and a status line for jobs. Settings, Open project, Keyboard shortcuts and About are modal
  dialogs; the stage is hidden while one is open, and a camera preview closes with it (a recording
  continues). The camera preview stays on across tabs (useful while arranging the layout).
- **Audio mixer** tab: original level, voice level, ducking amount (0 = off) always; fades, loudness
  target and peak ceiling in advanced mode; Reset to defaults. Rust refuses non-finite and
  out-of-range values (gains −60…+12 dB, ducking 0…40 dB, fades 1…2000 / 10…5000 ms, −40…−5 LUFS,
  −9…0 dBTP).

- **Layout A (Plan 4d, owner decision 2026-12-19)**: with a project open, the video takes the
  window between the menu bar and one slim control bar (record / play / position, a compact mic
  meter with the quiet-mic warning, a quick picture-in-picture picker, full screen, Panels). The
  tabs live in a drawer under the bar, closed by default, resizable, its state (open, height, tab)
  kept in the page's local storage. View → Panels toggles it; View → Video only (V) hides bar and
  drawer behind a thin strip. The page reports its own height with `stage_panel(height)` (CSS px,
  multiplied by the window's scale factor in Rust); `geometry::split` gives the stage the rest of
  the client area, never less than `min(180, client / 2)`, and half the window until the page has
  reported. Windows lays the stage child and the webview out with that split. Linux does it in the
  window box's `size-allocate` handler, after GtkBox's own layout: WebKitGTK reports the page's
  content height as its natural height, which GtkBox serves before stretching, so size requests
  alone left the stage at its minimum (seen in the self-test).

- **No start page (Plan 4e, owner decision 2026-12-19):** "I would like that when you open the tool
  the main screen is on preview mode … no point in having this main screen populated with 'make a
  reaction video in 3 steps'". At launch the app reopens the last project (`project_last`: the
  project opened or created last, kept in `last-project.json` in the config folder, and only if its
  `project.json` is still there); File › Close forgets it (`project_close`). Without a project the
  window shows the dark video area with one line ("No project open — Start with New project… or
  Open project…") and the control bar greyed out; the camera stays off. File › New… opens a wizard
  dialog: video and name; camera and microphone (the devices preview runs under the dialog, which
  shows whether frames and sound arrive and the mic level, not the picture: the stage is hidden
  under dialogs); create and open. Cancel stops the preview; after Create the preview stays on, as
  the user is about to record. File › Open… is the system folder picker; File › Open recent is a
  native submenu with up to 8 projects (folders still there, newest first) that the UI fills through
  `menu_update { recent: [names] }` (items `file.recent.<n>`, `&` doubled); File › Manage projects…
  is the projects list with duplicate, archive and restore.

## Consequences
- Every option is reachable from the menu bar and from the page; no page changes hide the video.
- The stage self-test (Linux under Xvfb, Windows in the lab VM's desktop session) checks that the
  stage grows past half the window when the page asks for a 120 px bar, and that the webview starts
  below it.
- Not done: a live preview of the mix while playing (spec §9 "with live preview"). The player plays the
  source only; the mix is heard in the export. Open item for a later plan.
- Native menus cannot be driven by the browser tests: Playwright sends `menu://command` and checks
  `menu_update`; the menu table is checked in Rust (ids, labels, accelerators). The menu itself is
  checked by hand on the laptops (checklists 4e / 5d) and the stage self-test runs with the menu in
  place.
- macOS (not built yet) needs an application submenu first; to be handled when macOS is built.
