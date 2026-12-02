#!/bin/sh
# Generic launcher: works with Alfred, macOS Shortcuts, skhd, a terminal alias
# or anything else that can run a shell command.
#
#   quick-capture.sh note "Keys at reception"
#   echo "Renew passport" | quick-capture.sh task
#   quick-capture.sh note "Idea" --open   # also show it in Obsidian
#
# Several text arguments are joined with spaces. To capture the literal
# text "--open", pipe it in.
#
# Set BVAULT_VAULT to your vault folder. --open needs Obsidian to know the
# vault under the same folder name.

set -eu
VAULT="${BVAULT_VAULT:-$HOME/Notes}"
BVAULT="${BVAULT_BIN:-bvault}"
kind="${1:?usage: quick-capture.sh note|task [text] [--open]}"
shift

open_after=false
text=""
for arg in "$@"; do
  case "$arg" in
    --open) open_after=true ;;
    *) text="${text:+$text }$arg" ;;
  esac
done

if [ -n "$text" ]; then
  path=$("$BVAULT" capture "$kind" --vault "$VAULT" --text="$text")
else
  path=$("$BVAULT" capture "$kind" --vault "$VAULT" --stdin)
fi
echo "$path"

if $open_after; then
  # Percent-encode the vault name and path for the obsidian:// URI.
  encode() { printf '%s' "$1" | od -An -tx1 -v | tr -d ' \n' | sed 's/../%&/g'; }
  open -g "obsidian://open?vault=$(encode "$(basename "$VAULT")")&file=$(encode "$path")"
fi
