#!/usr/bin/env bash
# Build the demo vault used for the README screenshots.
# Every note is made with bvault itself, so the demo always shows the current format.
# All names and content are invented.
#
#   scripts/demo-vault.sh <empty folder>
#
# Uses ./target/release/bvault when present (cargo build --release), else bvault on PATH.
# Afterwards: cd plugin && npm run build && npm run install:vault -- <folder>
set -euo pipefail

dest=${1:?usage: scripts/demo-vault.sh <empty folder>}
root=$(cd "$(dirname "$0")/.." && pwd)
bv=${BVAULT:-}
if [[ -z $bv ]]; then
  if [[ -x $root/target/release/bvault ]]; then bv=$root/target/release/bvault; else bv=bvault; fi
fi

if [[ -e $dest && -n $(ls -A "$dest" 2>/dev/null) ]]; then
  echo "refusing: $dest is not empty" >&2
  exit 2
fi
mkdir -p "$dest/.bubble-vault" "$dest/.obsidian" "$dest/inbox" "$dest/dossiers"
v=(--vault "$dest")

cat >"$dest/.bubble-vault/profile.toml" <<'EOF'
version = 1
locale = "en"
author = "Alex"

[naming]
keep = ["HOME.md"]

[layout]
finder = "off"
EOF

# Obsidian: dark theme, Bubble Vault enabled.
echo '["bubble-vault"]' >"$dest/.obsidian/community-plugins.json"
echo '{"theme":"obsidian"}' >"$dest/.obsidian/appearance.json"
echo '{"showInlineTitle":false,"readableLineLength":true,"propertiesInDocument":"hidden","defaultViewMode":"preview"}' >"$dest/.obsidian/app.json"

printf '# Home\n\n- [[inbox]]\n- [[dossiers]]\n' >"$dest/HOME.md"
printf '# Inbox\n' >"$dest/inbox/inbox.md"
printf '# Dossiers\n' >"$dest/dossiers/dossiers.md"

"$bv" wiki new "New office" "${v[@]}" --in dossiers --at 2026-11-27T10:00 >/dev/null
wiki=dossiers/new-office/new-office.md
"$bv" bubble "${v[@]}" --note "$wiki" --at 2026-11-27T10:05 --source "Add Bubble" \
  --text "Signed the lease for the second floor. Move-in planned for January." >/dev/null
"$bv" bubble "${v[@]}" --note "$wiki" --at 2026-11-30T16:40 --source "Add Bubble" \
  --text "Three suppliers asked for a quote on desks and chairs." >/dev/null

call=$("$bv" capture note "${v[@]}" --at 2026-12-02T09:12 \
  --text $'Call with supplier\nDelivery moves to Friday.\nKeys at reception.')
"$bv" assign "$call" dossiers/new-office "${v[@]}" --at 2026-12-02T09:13 >/dev/null
call=$(find "$dest/dossiers/new-office" -name '*call-with-supplier.md' | sed "s#^$dest/##")
"$bv" bubble "${v[@]}" --note "$call" --at 2026-12-02T09:14 --author Assistant --source "Task from Note" \
  --text "Task created: confirm the floor plan." >/dev/null

task=$("$bv" capture task "${v[@]}" --at 2026-12-02T09:14 --text "Confirm the floor plan")
"$bv" assign "$task" dossiers/new-office "${v[@]}" --at 2026-12-02T09:15 >/dev/null
task=$(find "$dest/dossiers/new-office" -name '*confirm-the-floor-plan.md' | sed "s#^$dest/##")
"$bv" task status in-progress "${v[@]}" --note "$task" --at 2026-12-02T11:30 >/dev/null
"$bv" task wait "${v[@]}" --note "$task" --today 2026-12-03 --at 2026-12-03T14:02 \
  --reason "Asked the landlord for the final drawing" >/dev/null

"$bv" capture note "${v[@]}" --at 2026-12-04T08:47 \
  --text $'Ask about parking spots\nThe landlord mentioned four spots in the garage.' >/dev/null
"$bv" capture task "${v[@]}" --at 2026-12-04T08:50 --text "Order a coffee machine" >/dev/null

"$bv" fix --all "${v[@]}" --today 2026-12-04 >/dev/null || true
for id in shortcuts:dossiers/dossiers.md:2 shortcuts:inbox/inbox.md:2; do
  "$bv" fix "$id" "${v[@]}" --today 2026-12-04 >/dev/null || true
done
echo "demo vault ready: $dest"
