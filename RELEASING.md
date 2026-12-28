# Releasing

A release is built by GitHub Actions from a version tag on `main`. The same `scripts/check.sh` runs locally, in CI on every pull request (required to merge) and in the release workflow.

## While GitHub Actions is unavailable

GitHub Actions is switched off on this account for now. Until it is back, CI and releases run locally with the same `scripts/check.sh`, and the workflows in `.github/workflows` stay as they are:

- **CI:** after pushing a branch, run `./scripts/ci-local.sh`. It runs `scripts/check.sh` on a clean clone of the pushed branch head and reports the result as the commit status `ci/local`, which `main` requires before a pull request can merge. Logs go to `~/.cache/obsidian-bubble-vault/ci/`.
- **Release:** instead of pushing a tag, run `./scripts/release-local.sh <version> --dry-run` and then `./scripts/release-local.sh <version>` on the development machine. The `bvault` binary it ships is built for that machine; the binary for Apple silicon is added afterwards on a Mac with `./scripts/release-add-binary.sh <version>` (see below). From a clean clone of `origin/main` it checks the version and the `CHANGELOG.md` section, runs `scripts/check.sh`, builds the `bvault` binary (`scripts/release-bvault.sh`), tags, creates the release with `main.js`, `manifest.json`, `styles.css`, the binary, its `.sha256` and `SHA256SUMS.txt`, and reads it back (`check-obsidian.sh --release` and the checksums). If publishing fails after the tag was pushed, it removes the tag and any draft, so the same command can run again. It never removes a release that is already public, or one whose state it cannot read. Once the release exists, a failed read-back leaves it as it is (see below).

A local release has no build provenance attestation; `SHA256SUMS.txt` and the commit in the release notes say what was built. When Actions is back, the steps below apply again and `ci/local` can give way to the CI check in branch protection.

## Who may release

The maintainer, or an agent the maintainer has asked to release. A release is part of a milestone that says so (for example M5); other changes wait in `CHANGELOG.md` under `[Unreleased]`.

## Version

Bubble Vault uses [Semantic Versioning](https://semver.org/). The plugin, the Rust crates and the CLI share one version. Set it in four places:

- `Cargo.toml` (`[workspace.package] version`)
- `plugin/manifest.json` and `plugin/package.json`
- `manifest.json` in the repository root (a copy of `plugin/manifest.json`; Obsidian reads this one)

Add the version to `versions.json` with the lowest Obsidian version it needs (`minAppVersion`), and move the `[Unreleased]` notes in `CHANGELOG.md` under the new version and date.

## Steps

```bash
./scripts/check.sh
```

It runs the Rust and plugin checks, the Obsidian lint and checks that the version is the same in every file listed above.

Commit the version change through a pull request; CI must pass before it can merge. Then tag the merge commit on `main`:

```bash
VERSION=1.0.0   # exactly the manifest version, without a "v"
git tag -a "$VERSION" -m "$VERSION"
git push origin "$VERSION"
```

The tag starts `.github/workflows/release.yml`. From a clean checkout of the tag it checks that the tag equals the version in `manifest.json`, runs `scripts/check.sh`, attests `main.js`, `manifest.json` and `styles.css` (build provenance), creates the release with the `CHANGELOG.md` section of that version as notes, and reads it back with `check-obsidian.sh --release`. Follow it with `gh run watch`.

Obsidian downloads `main.js`, `manifest.json` and `styles.css` from the release whose tag equals the version in the root `manifest.json`. The tag has no `v` prefix. Anyone can check that an asset was built from this repository:

```bash
gh release download "$VERSION" -p main.js -D /tmp/bv && gh attestation verify /tmp/bv/main.js --repo viggomeesters/obsidian-bubble-vault
```

When a step before "Create the release" fails, there is no release yet: fix the cause on `main` through a pull request, delete the tag (`git push origin :refs/tags/$VERSION` and `git tag -d $VERSION`) and tag again. Once the release exists (the read-back step failed, or a problem shows later), it stays as it is: a fix gets a new version.

## Community plugins

The plugin is in the community directory as [Bubble Vault](https://community.obsidian.md/plugins/bubble-vault). It has been listed since 14 December 2026; the first release was submitted once at [community.obsidian.md](https://community.obsidian.md), signed in with the maintainer's Obsidian account linked to GitHub. After a release, the automated review shows its findings on the directory page; a fix gets a new version and release, never replaced assets. Later releases need no submission: Obsidian picks up a new release when the root `manifest.json` changes.

## The `bvault` binary

For tools that call `bvault`, a release can also ship the CLI as one binary with its sha256. Build it on `main` at the release commit:

```bash
scripts/release-bvault.sh                 # dist/bvault-<version>-<this machine's target> and .sha256
```

The target is the machine the script runs on, for example `x86_64-unknown-linux-gnu`, or `aarch64-apple-darwin` on a Mac with Apple silicon, because the script runs the binary to check it.

The script refuses a working tree with uncommitted changes, builds with `--locked`, and checks that the binary reports the version and commit it was built from. It does not tag or upload anything: attach both files to the release yourself, for example with `gh release upload "$VERSION" dist/bvault-*`. `scripts/release-local.sh` does this for you, for the machine that makes the release.

A binary for another platform is added after the release, on a machine of that platform:

```bash
./scripts/release-add-binary.sh "$VERSION" --dry-run   # build and check, no upload
./scripts/release-add-binary.sh "$VERSION"
```

From a clean clone of the release tag it builds `bvault`, checks the version and commit the binary reports, uploads the binary with its `.sha256` and reads both back. It does not run `scripts/check.sh` (the tag was checked when it was released), so it also runs on a Mac that is not the development machine. It needs a checkout of current `main`, `gh` signed in, and Rust through rustup. It adds files and never replaces one; if an upload stops after the binary but before its `.sha256`, run it again and it adds the checksum of the binary that is there. Between the release and this step the release has no Apple silicon binary, so a tool that pins it waits for this step. The binary from the development machine is linked against that machine's C library and may not run on an older Linux. `SHA256SUMS.txt` keeps listing what the release was published with, and the added binary carries its own `.sha256`.

### Pinning a version

A tool that depends on `bvault` pins one version and its checksum:

```bash
shasum -a 256 -c bvault-2.0.0-aarch64-apple-darwin.sha256   # must print "OK"
./bvault-2.0.0-aarch64-apple-darwin version --require "=2.0.0"   # exits 2 for another version
./bvault-2.0.0-aarch64-apple-darwin version --json
```

`version --json` prints the `version`, the `commit` it was built from, the `profile_version` it reads and the JSON `schemas` it speaks. A vault can pin the engine as well with `engine = ">=2.0, <3"` in its profile; another version then refuses the vault instead of checking it with different rules. There is no auto-update: a new version is a new download and a new checksum.
