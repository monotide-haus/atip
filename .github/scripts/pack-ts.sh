#!/usr/bin/env bash
# Packs `@monotide/atip` into the tarball a release publishes. Usage: pack-ts.sh <tarball>.
# `bun pm pack` writes the root catalog's ranges where packages/atip/package.json says `catalog:`, which `npm publish`
# of the folder would ship unresolved; a tarball whose manifest still holds `catalog:` or `workspace:` fails here.
set -euo pipefail

tarball=$(realpath -m -- "$1")
cd "$(dirname "$0")/../../packages/atip"
bun pm pack --filename "$tarball"
if ! tar -xzOf "$tarball" package/package.json |
  jq -e '[.. | strings | select(startswith("catalog:") or startswith("workspace:"))] == []' >/dev/null; then
  echo "::error::the packed package.json of $tarball still holds catalog: or workspace:" >&2
  exit 1
fi
