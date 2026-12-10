# Contributing

Thanks for your interest. The most useful contributions are bug reports, ideas, questions about the design and reports of vault conventions that the profile cannot express yet. Use the issue templates; security issues go through [SECURITY.md](SECURITY.md).

## Before you start

- Read [`docs/design.md`](docs/design.md). Changes that alter a concept, an action id or the profile format start as an issue.
- One change per pull request, with a short description of the problem and the result.

## Working on the code

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd plugin && npm ci && npm run build && npm test && cd ..
```

These are the checks from [RELEASING.md](RELEASING.md); all must pass before a pull request is reviewed. There is no CI; please run them locally.

House rules:

- The core crate (`crates/bubble-vault-core`) does no I/O. It takes a snapshot and returns findings or a write set.
- Every write is planned as a `WriteSet` and applied with a drift check. No action writes outside that path.
- New rules come with tests for: a finding, a clean case, and each rule mode (`off`, `report`, `fix`).
- Keep examples generic. No real names, paths or organisations in code, tests or docs.

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).

## Licence

By contributing you agree that your work is released under the [MIT licence](LICENSE).
