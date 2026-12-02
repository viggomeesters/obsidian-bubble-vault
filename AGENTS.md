# Agent guide

Instructions for coding agents working in this repository.

- Read `docs/design.md` before changing behaviour. Action ids, the profile format and the `WriteSet` model are contracts.
- `crates/bubble-vault-core` stays free of I/O, clocks and randomness. Callers pass time and file contents in.
- Every write goes through a `WriteSet` and is applied with a drift check.
- Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` before committing.
- Keep the repository free of personal data: no real names, home-directory paths, employers or vault contents in code, tests, docs or commit messages.
- For plugin changes also run `npm run build` and `npm test` in `plugin/`.
- No GitHub Actions. Checks run locally.
