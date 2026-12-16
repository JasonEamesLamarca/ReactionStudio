# ADR-0002: Dependency licence allow-list (cargo-deny)

- Status: Accepted (2026-12-15)

## Context
ADR-0001 makes the project GPL-3.0-or-later. `deny.toml` enforces an allow-list of licences compatible with
GPL-3.0. `whisper-rs` and `whisper-rs-sys` (the whisper.cpp bindings) are licensed under the **Unlicense**,
which was not on the list. (whisper.cpp itself is MIT.)

## Decision
Add `Unlicense` to the allow-list. The FSF lists the Unlicense as a free licence compatible with the GNU GPL.

## Consequences
Any further addition to the allow-list needs its own ADR entry here, with the reason it is GPL-3.0-compatible.
