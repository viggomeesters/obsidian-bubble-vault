#!/bin/sh
# The one local check: everything a change must pass before it is pushed or released.
# Run from anywhere: ./scripts/check.sh. The pre-push hook in .githooks runs it too.
set -eu
cd "$(dirname "$0")/.."

step() { printf '\n== %s\n' "$1"; }
fail() { printf 'check failed: %s\n' "$1" >&2; exit 1; }

command -v jq >/dev/null || fail "jq is required (brew install jq)"

step "Rust: format, clippy, tests"
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace

step "Plugin: clean install, build, tests, Obsidian lint"
(cd plugin && npm ci && npm run build && npm test && npm run lint)

step "Versions agree"
v=$(jq -r .version manifest.json)
cargo_v=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
[ "$cargo_v" = "$v" ] || fail "Cargo.toml has $cargo_v, manifest.json has $v"
[ "$(jq -r .version plugin/package.json)" = "$v" ] || fail "plugin/package.json is not $v"
cmp -s manifest.json plugin/manifest.json || fail "manifest.json and plugin/manifest.json differ"
jq -e --arg v "$v" 'has($v)' versions.json >/dev/null || fail "versions.json has no entry for $v"
[ "$(jq -r --arg v "$v" '.[$v]' versions.json)" = "$(jq -r .minAppVersion manifest.json)" ] ||
	fail "versions.json gives $v another minAppVersion than manifest.json"
echo "version $v everywhere"

step "No personal data in tracked files"
# Your own home folder must not leak into code, tests or docs. Made-up paths such as
# /Users/v/ in tests are fine; this looks for the real one of whoever runs the check.
status=0
git grep -nIF "$HOME/" -- || status=$?
[ "$status" -eq 1 ] || fail "tracked file contains your home folder path ($HOME), or git grep failed"
# Obsidian keeps plugin settings in data.json; it can hold vault paths and must stay local.
if git ls-files | grep -E '(^|/)data\.json$'; then
	fail "a plugin data.json is tracked"
fi
echo "none found"

printf '\nall checks passed\n'
