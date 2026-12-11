#!/usr/bin/env bash
# Fails if a dependency manifest has no matching Dependabot entry, or an entry
# points at a directory that does not exist. Dependabot itself ignores
# commented-out blocks, so a missing entry would silently mean no updates.
set -euo pipefail
cd "$(dirname "$0")/.."
cfg=.github/dependabot.yml
bad=0
[ -f "$cfg" ] || { echo "FAIL: $cfg missing" >&2; exit 1; }
# manifest file name -> ecosystem
check() { # file ecosystem
  while IFS= read -r f; do
    d="/${f%/*}"; [ "$d" = "/$f" ] && d=/
    # an entry is: package-ecosystem line followed by its directory line
    awk -v e="$2" -v d="$d" '
      /^[[:space:]]*-[[:space:]]*package-ecosystem:/ { cur=$NF; next }
      /^[[:space:]]*directory:/ && cur==e && $2==d { found=1 }
      END { exit !found }' "$cfg" \
      || { echo "FAIL: $f has no $2 entry for directory $d in $cfg" >&2; bad=1; }
  done < <(git ls-files -- "*$1" | grep -v '/node_modules/' || true)
}
check Cargo.toml cargo
check pyproject.toml uv
check package.json npm
# every active entry's directory must exist
while IFS= read -r d; do
  [ -d ".${d}" ] || { echo "FAIL: $cfg directory $d does not exist" >&2; bad=1; }
done < <(awk '/^[[:space:]]*directory:/ {print $2}' "$cfg")
# workflows present => github-actions entry
grep -q 'package-ecosystem: github-actions' "$cfg" || { echo "FAIL: no github-actions entry" >&2; bad=1; }
exit $bad
