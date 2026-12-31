# Contributing

ReactionStudio is at Beta 1 and maintained by one person. Bug reports from real machines are the
most useful contribution right now.

## Reporting a bug

Open an [issue](https://github.com/JasonEamesLamarca/ReactionStudio/issues) with:

- what you did, what you expected, what happened;
- your system (distribution or Windows version, processor, graphics card);
- the output of `reactionstudio diagnostics`;
- the log file (its path is in **Options › Settings…**).

Do not attach recordings or videos you would not publish: issues are public.

## Code

- Build instructions: [docs/building.md](docs/building.md).
- Before a pull request: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `cargo deny check`, and in `apps/desktop`: `npm run check`, `npm test`,
  `npx playwright test`.
- A fix comes with a test that fails without it.
- Dependencies must be compatible with GPL-3.0-or-later; `deny.toml` is the allow-list, and
  widening it needs a decision record in `docs/adr/`.
- No media recordings, model files or secrets in the repository.
- Two rules of the design: raw video frames never pass through the web view's message channel, and
  original media files are never modified.

Contributions are accepted under the project's licence, GPL-3.0-or-later.

## Security

See [SECURITY.md](SECURITY.md).
