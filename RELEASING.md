# Releasing

Releases are made by hand from a clean `main`. There are no GitHub Actions; every check runs locally.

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
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd plugin && npm ci && npm run build && npm test && cd ..
cmp manifest.json plugin/manifest.json
```

Commit the version change through a pull request and merge it. Then, on `main`:

```bash
VERSION=1.0.0   # exactly the manifest version, without a "v"
git tag -a "$VERSION" -m "$VERSION"
git push origin "$VERSION"
gh release create "$VERSION" plugin/main.js plugin/manifest.json plugin/styles.css \
  --title "$VERSION" --notes-file <(awk -v v="## [$VERSION]" 'index($0, v) == 1 {f = 1; next} /^## \[|^\[/ {f = 0} f' CHANGELOG.md)
```

Obsidian downloads `main.js`, `manifest.json` and `styles.css` from the release whose tag equals the version in the root `manifest.json`. The tag has no `v` prefix.

## Community plugins

The first release is submitted once at [community.obsidian.md](https://community.obsidian.md), signed in with the maintainer's Obsidian account linked to GitHub. Later releases need no submission: Obsidian picks up a new release when the root `manifest.json` changes.
