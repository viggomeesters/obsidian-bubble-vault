# Contributing

Thanks for your interest. The most useful contributions are bug reports, ideas, questions about the design and reports of vault conventions that the profile cannot express yet. Use the issue templates; security issues go through [SECURITY.md](SECURITY.md).

## Before you start

- Read [`docs/design.md`](docs/design.md). Changes that alter a concept, an action id or the profile format start as an issue.
- One change per pull request, with a short description of the problem and the result.

## Working on the code

```bash
./scripts/check.sh
git config core.hooksPath .githooks   # once per clone: runs the check before every push
```

`scripts/check.sh` runs every check: Rust format, clippy and tests; a clean plugin install, build and tests; the official Obsidian lint rules (`eslint-plugin-obsidianmd`); matching versions in `Cargo.toml`, both manifests, `plugin/package.json` and `versions.json`; a scan of the built `main.js` for dynamic code and lookbehind regexes; and a scan for your home folder path and plugin settings. The plugin part is the shared `scripts/check-obsidian.sh`. All must pass before a pull request is reviewed; CI runs the same script on every pull request and a pull request merges only when it passes. While GitHub Actions is unavailable, the maintainer runs it as `./scripts/ci-local.sh` on a clean clone of your pushed branch and reports it as the status `ci/local` (see [RELEASING.md](RELEASING.md)). The check needs `jq` and network access for `npm ci`, and it checks your working tree, so commit or stash other edits before you push.

The Rust toolchain is pinned in `rust-toolchain.toml`; rustup installs that version the first time you run `cargo` here. To move to a newer one, raise the version in its own pull request and fix what the newer clippy reports.

Lint errors fail the check: fix them rather than suppress them. Warnings are printed but do not fail.

House rules:

- The core crate (`crates/bubble-vault-core`) does no I/O. It takes a snapshot and returns findings or a write set.
- Every write is planned as a `WriteSet` and applied with a drift check. No action writes outside that path.
- New rules come with tests for: a finding, a clean case, and each rule mode (`off`, `report`, `fix`).
- Keep examples generic. No real names, paths or organisations in code, tests or docs.

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).

## Licence

By contributing you agree that your work is released under the [MIT licence](LICENSE).
