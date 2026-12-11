#!/bin/sh
# The one local check: everything a change must pass before it is pushed or released.
# Run from anywhere: ./scripts/check.sh. The pre-push hook in .githooks and CI run it too.
# After publishing a release: ./scripts/check.sh --release also checks the GitHub release.
set -eu
cd "$(dirname "$0")/.."

step() { printf '\n== %s\n' "$1"; }
fail() { printf 'check failed: %s\n' "$1" >&2; exit 1; }

command -v jq >/dev/null || fail "jq is required (brew install jq)"

step "Rust: format, clippy, tests"
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace

step "Rust and plugin share one version"
v=$(jq -r .version manifest.json)
cargo_v=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
[ "$cargo_v" = "$v" ] || fail "Cargo.toml has $cargo_v, manifest.json has $v"
echo "version $v in Cargo.toml and manifest.json"

step "No plugin settings anywhere in git"
# Obsidian keeps plugin settings in data.json, at any depth (a test vault too).
if git ls-files | grep -E '(^|/)data\.json$'; then
	fail "a plugin data.json is tracked"
fi
echo "none found"

# The shared Obsidian plugin check (obsidian-plugin skill): root files, manifest
# rules, versions.json, npm ci, build, tests, the official lint, a bundle scan for
# dynamic code and lookbehind regexes, and no home path or data.json in git.
exec ./scripts/check-obsidian.sh --dir plugin "$@"
