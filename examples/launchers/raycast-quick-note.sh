#!/bin/bash
# Raycast script command: Quick Note into the Bubble Vault inbox.
# Works while Obsidian is in the background or closed.
#
# Install: put this file in a Raycast script-commands folder and set
# BVAULT_VAULT below (or export it in your shell profile).
#
# @raycast.schemaVersion 1
# @raycast.title Quick Note
# @raycast.mode silent
# @raycast.packageName Bubble Vault
# @raycast.icon 💬
# @raycast.argument1 { "type": "text", "placeholder": "Quick Note" }

set -euo pipefail
VAULT="${BVAULT_VAULT:-$HOME/Notes}"
BVAULT="${BVAULT_BIN:-bvault}"

path=$("$BVAULT" capture note --vault "$VAULT" --text="$1")
echo "Saved $path"
