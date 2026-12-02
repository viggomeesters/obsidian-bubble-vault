#!/usr/bin/env bash
# Build a release binary of bvault with its sha256, for pinning.
#
#   scripts/release-bvault.sh [target]
#
# Writes dist/bvault-<version>-<target> and dist/bvault-<version>-<target>.sha256.
# The target defaults to aarch64-apple-darwin (macOS arm64). Run it from a
# clean checkout of the commit you release; it refuses uncommitted changes.
# It does not tag, upload or publish anything; see RELEASING.md.
set -euo pipefail

cd "$(dirname "$0")/.."
target="${1:-aarch64-apple-darwin}"

if [ -n "$(git status --porcelain)" ]; then
  echo "release-bvault: the working tree has uncommitted changes" >&2
  exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [ -z "$version" ]; then
  echo "release-bvault: no version in Cargo.toml" >&2
  exit 1
fi
commit="$(git rev-parse HEAD)"
target_dir="${CARGO_TARGET_DIR:-target}"

BVAULT_COMMIT="$commit" cargo build --release --locked -p bvault --target "$target"

name="bvault-$version-$target"
mkdir -p dist
cp "$target_dir/$target/release/bvault" "dist/$name"
(cd dist && shasum -a 256 "$name" > "$name.sha256")

# The binary must report the version and commit it was built from.
reported="$("dist/$name" version --json)"
case "$reported" in
  *"\"version\":\"$version\""*"\"commit\":\"$commit\""* | *"\"commit\":\"$commit\""*"\"version\":\"$version\""*) ;;
  *)
    echo "release-bvault: dist/$name reports $reported" >&2
    exit 1
    ;;
esac

cat "dist/$name.sha256"
