# Releasing

A release is built by GitHub Actions from a version tag on `main`. The same `scripts/check.sh` runs locally, in CI on every pull request (required to merge) and in the release workflow.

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

The first release is submitted once at [community.obsidian.md](https://community.obsidian.md), signed in with the maintainer's Obsidian account linked to GitHub. Before submitting: `./scripts/check.sh --release` is green for the version in the root `manifest.json` on `main`, and the id `bubble-vault` is not taken in `community-plugins.json` of `obsidianmd/obsidian-releases`. After submitting, the automated review shows its findings on the directory page; a fix gets a new version and release, never replaced assets. Later releases need no submission: Obsidian picks up a new release when the root `manifest.json` changes.

## The `bvault` binary

For tools that call `bvault`, a release can also ship the CLI as one binary with its sha256. Build it on `main` at the release commit, on a Mac with Apple silicon:

```bash
scripts/release-bvault.sh                 # dist/bvault-<version>-aarch64-apple-darwin and .sha256
```

The script refuses a working tree with uncommitted changes, builds with `--locked`, and checks that the binary reports the version and commit it was built from. It does not tag or upload anything: attach both files to the release yourself, for example with `gh release upload "$VERSION" dist/bvault-*`.

### Pinning a version

A tool that depends on `bvault` pins one version and its checksum:

```bash
shasum -a 256 -c bvault-2.0.0-aarch64-apple-darwin.sha256   # must print "OK"
./bvault-2.0.0-aarch64-apple-darwin version --require "=2.0.0"   # exits 2 for another version
./bvault-2.0.0-aarch64-apple-darwin version --json
```

`version --json` prints the `version`, the `commit` it was built from, the `profile_version` it reads and the JSON `schemas` it speaks. A vault can pin the engine as well with `engine = ">=2.0, <3"` in its profile; another version then refuses the vault instead of checking it with different rules. There is no auto-update: a new version is a new download and a new checksum.
