# Agent guide

Instructions for coding agents working in this repository.

- Read `docs/design.md` before changing behaviour. Action ids, the profile format and the `WriteSet` model are contracts.
- `crates/bubble-vault-core` stays free of I/O, clocks and randomness. Callers pass time and file contents in.
- Every write goes through a `WriteSet` and is applied with a drift check.
- Run `cargo fmt --all` and then `./scripts/check.sh` before committing. It runs clippy, the Rust and plugin tests, the plugin build, the Obsidian lint, the version check, the bundle scan and the personal data scan (the plugin part is `scripts/check-obsidian.sh`, copied from the obsidian-plugin skill; update it by copying a newer version over it).
- Keep the repository free of personal data: no real names, home-directory paths, employers or vault contents in code, tests, docs or commit messages.
- Fix lint errors instead of suppressing them (no `eslint-disable`, no suppressions file).
- No GitHub Actions. Checks run locally through `scripts/check.sh`, also as the `pre-push` hook in `.githooks/` (`git config core.hooksPath .githooks`).
