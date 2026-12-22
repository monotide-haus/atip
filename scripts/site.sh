#!/usr/bin/env bash
# Builds the static site of https://atip.chorok.dev into the directory given as $1: the published JSON Schemas under
# /2/ (the path their $id names), and the specification under /spec/ (the documents, INDEX.md, CHANGES.md, MINORS.md,
# LEVELS.md, PARAMETERS.md, STATUS.md, the schemas, and the registries under
# /spec/registries/), with an index.
# Deployed with `cf deploy` (site/README.md).
# The output directory must be new or empty: the script deletes nothing, so a wrong argument cannot remove a source tree.
set -euo pipefail
out="${1:?usage: scripts/site.sh <output directory>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
if [ -e "$out" ] && { [ ! -d "$out" ] || [ -n "$(ls -A "$out")" ]; }; then
  echo "scripts/site.sh: $out exists and is not an empty directory; give a new or empty one" >&2
  exit 2
fi
if [ ! -f "$root/spec/STATUS.md" ]; then
  echo "scripts/site.sh: spec/STATUS.md is missing and README.md links to it; run bun scripts/status.ts --run" >&2
  exit 2
fi
mkdir -p "$out/2" "$out/spec/registries"
cp "$root"/schema/*.schema.json "$out/2/"
cp "$root"/spec/*.md "$root"/spec/*.schema.json "$out/spec/"
cp "$root"/spec/registries/*.json "$out/spec/registries/"
cp "$root/site/_headers" "$out/_headers"
{
  cat "$root/site/index.head.html"
  echo '<h2>Schemas</h2><ul>'
  for f in "$out"/2/*.schema.json; do n="$(basename "$f")"; echo "<li><a href=\"/2/$n\">/2/$n</a></li>"; done
  echo '</ul><h2>Specification</h2><ul>'
  for f in "$out"/spec/*.*; do n="$(basename "$f")"; echo "<li><a href=\"/spec/$n\">/spec/$n</a></li>"; done
  for f in "$out"/spec/registries/*.json; do n="$(basename "$f")"; echo "<li><a href=\"/spec/registries/$n\">/spec/registries/$n</a></li>"; done
  echo '</ul></body></html>'
} > "$out/index.html"
