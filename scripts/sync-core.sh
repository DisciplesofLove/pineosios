#!/bin/sh
# Brings the shared Rust core and Joy Space screens over from the pineos repo.
# The Android app and the PinePhone build live there; this repo carries a copy
# so the iPhone team can build without access to pineos.
#
#   scripts/sync-core.sh /path/to/pineos     (a checkout, on the branch you want)
#
# Copies crates/, vendor/, Cargo.toml, Cargo.lock and .cargo/, writes the
# pineos commit to CORE_VERSION. Swift code in ios/ is never touched.
# Review `git diff`, build, then commit.
set -e
src="${1:?usage: scripts/sync-core.sh /path/to/pineos}"
cd "$(dirname "$0")/.."
[ -f "$src/crates/pine-mobile/Cargo.toml" ] || { echo "$src is not a pineos checkout"; exit 1; }
rm -rf crates vendor .cargo
cp -R "$src/crates" "$src/vendor" "$src/.cargo" .
cp "$src/Cargo.toml" "$src/Cargo.lock" .
git -C "$src" rev-parse HEAD > CORE_VERSION
echo "Core now at pineos $(cut -c1-7 CORE_VERSION). Check git diff, build, commit."
