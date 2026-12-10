## What and why

<!-- The problem and the result, in a few lines. Link the issue: Closes #… -->

## Checks

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass
- [ ] `cd plugin && npm run build && npm test` passes
- [ ] New or changed rules have tests for a finding, a clean case and each rule mode
- [ ] `CHANGELOG.md` has a line under `[Unreleased]`
- [ ] No real names, paths or vault contents in code, tests, docs or the commit message
