#!/bin/sh
# Add a bvault binary for this machine's platform to an existing release.
# scripts/release-local.sh publishes from the development machine, with a binary
# for that machine. Run this on another platform (a Mac with Apple silicon) to
# add its binary: from a clean clone of the release tag it builds bvault
# (scripts/release-bvault.sh, which runs the binary to check the version and
# commit it reports), uploads the binary and its .sha256 and reads both back.
#
#   ./scripts/release-add-binary.sh 0.1.0 --dry-run   # build and check, no upload
#   ./scripts/release-add-binary.sh 0.1.0
#
# It does not run scripts/check.sh: the tag was checked when it was released.
# It never replaces an asset; a binary that is already there stays. If an
# earlier run uploaded the binary but not its .sha256, run it again: it then
# only adds the checksum of the binary that is on the release.
# Only the maintainer, or an agent the maintainer asked to release (RELEASING.md).
set -eu

fail() { printf 'release-add-binary: %s\n' "$1" >&2; exit 1; }
usage="usage: scripts/release-add-binary.sh <version> [--dry-run]"
dry=0
case $# in
1) ;;
2) [ "$2" = "--dry-run" ] || fail "$usage"; dry=1 ;;
*) fail "$usage" ;;
esac
version=$1
printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "version must look like 1.2.3 (no v)"
for tool in gh git cargo rustc; do command -v "$tool" >/dev/null || fail "$tool is required"; done

sha256() {
	if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

root=$(git rev-parse --show-toplevel)
cd "$root"
repo=$(gh repo view --json nameWithOwner -q .nameWithOwner)
url="https://github.com/$repo.git"

assets=$(gh release view "$version" --repo "$repo" --json isDraft,assets -q '.isDraft, .assets[].name') ||
	fail "could not read release $version of $repo (see the message above); if it does not exist, publish it first with scripts/release-local.sh"
[ "$(printf '%s\n' "$assets" | sed -n 1p)" = "false" ] || fail "release $version is a draft"
has() { printf '%s\n' "$assets" | sed 1d | grep -Fqx "$1"; }

target=$(rustc -vV | sed -n 's/^host: //p')
[ -n "$target" ] || fail "could not read the host target from rustc"
name="bvault-$version-$target"
if has "$name" && has "$name.sha256"; then
	fail "release $version already has $name and its .sha256; an asset is never replaced"
fi
if has "$name.sha256"; then
	fail "release $version has $name.sha256 but not $name (an earlier upload stopped halfway); remove that checksum with: gh release delete-asset $version $name.sha256 --repo $repo, then run this again"
fi

cache="${XDG_CACHE_HOME:-$HOME/.cache}/obsidian-bubble-vault/release"
mkdir -p "$cache"
cache=$(cd "$cache" && pwd)
work=$(mktemp -d "$cache/add.XXXXXX")
trap 'cd /; rm -rf "$work"' EXIT
trap 'exit 130' INT TERM

if has "$name"; then
	# An earlier run uploaded the binary but not its checksum: add the checksum
	# of the binary that is there, after checking that it runs and reports this version.
	printf '== %s is on the release without its .sha256; adding the checksum\n' "$name"
	mkdir "$work/have"
	gh release download "$version" --repo "$repo" -p "$name" -D "$work/have"
	chmod +x "$work/have/$name"
	case "$("$work/have/$name" version --json)" in
	*"\"version\":\"$version\""*) ;;
	*) fail "the $name on the release does not report version $version" ;;
	esac
	(cd "$work/have" && sha256 "$name" >"$name.sha256" && cat "$name.sha256")
	if [ $dry -eq 1 ]; then
		printf 'release-add-binary: dry run; the checksum was not uploaded\n'
		exit 0
	fi
	gh release upload "$version" "$work/have/$name.sha256" --repo "$repo"
	printf 'release-add-binary: added %s.sha256 to release %s\n' "$name" "$version"
	exit 0
fi

printf '== Clean clone of %s at tag %s\n' "$repo" "$version"
git clone -q --branch "$version" "$url" "$work/repo" || fail "could not clone tag $version of $repo"
[ -x "$work/repo/scripts/release-bvault.sh" ] || fail "tag $version has no scripts/release-bvault.sh"
cd "$work/repo"
sha=$(git rev-parse HEAD)

printf '== bvault binary for %s\n' "$target"
./scripts/release-bvault.sh "$target"
[ -f "dist/$name" ] && [ -f "dist/$name.sha256" ] || fail "no dist/$name with its .sha256"

if [ $dry -eq 1 ]; then
	printf 'release-add-binary: dry run passed for %s (%s) at %s; nothing uploaded\n' "$name" "$target" "$sha"
	exit 0
fi

printf '== Upload\n'
gh release upload "$version" "dist/$name" "dist/$name.sha256" --repo "$repo"

printf '== Read back\n'
mkdir "$work/download"
gh release download "$version" --repo "$repo" -p "$name" -p "$name.sha256" -D "$work/download"
(cd "$work/download" && sha256 -c "$name.sha256")
printf 'release-add-binary: %s added to release %s, built from %s\n' "$name" "$version" "$sha"
