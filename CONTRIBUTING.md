# Contributing

Thanks for your interest. Bubble Vault is early, so the most useful contributions right now are ideas, questions about the design and reports of vault conventions that the profile cannot express yet.

## Before you start

- Read [`docs/design.md`](docs/design.md). Changes that alter a concept, an action id or the profile format start as an issue.
- One change per pull request, with a short description of the problem and the result.

## Working on the code

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

All three must pass before a pull request is reviewed. There is no CI; please run them locally.

House rules:

- The core crate (`crates/bubble-vault-core`) does no I/O. It takes a snapshot and returns findings or a write set.
- Every write is planned as a `WriteSet` and applied with a drift check. No action writes outside that path.
- New rules come with tests for: a finding, a clean case, and each rule mode (`off`, `report`, `fix`).
- Keep examples generic. No real names, paths or organisations in code, tests or docs.

## Licence

By contributing you agree that your work is released under the [MIT licence](LICENSE).
