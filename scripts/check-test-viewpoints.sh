#!/usr/bin/env bash
# Fails if docs/test-viewpoints.md misses a viewpoint, leaves a row without a
# status, or names an automated test/script that does not exist.
set -euo pipefail
cd "$(dirname "$0")/.."
doc=docs/test-viewpoints.md
bad=0
for i in $(seq -w 1 18) ; do
  grep -q "^| V-$i " "$doc" || { echo "FAIL: V-$i missing from $doc" >&2; bad=1; }
done
for k in "Hidden leak" "Translation fallback" "Dedup" "Mobile width" "Access fail-closed" "Empty states"; do
  grep -qi "^| $k " "$doc" || { echo "FAIL: system viewpoint '$k' missing" >&2; bad=1; }
done
if grep -E '^\| (V-[0-9]+|Hidden|Translation|Dedup|Mobile|Access|Empty)' "$doc" | grep -Ev '\| (tested|not yet|N/A)' ; then
  echo "FAIL: rows above have no status (tested / not yet / N/A)" >&2; bad=1
fi
# Every `tests::name` and `scripts/x.sh` reference must exist.
for t in $(grep -oE 'tests::[a-z_0-9]+' "$doc" | sort -u); do
  grep -q "fn ${t#tests::}" service/src/tests.rs || { echo "FAIL: test $t not found" >&2; bad=1; }
done
for f in $(grep -oE 'scripts/[a-z0-9-]+\.sh' "$doc" | sort -u); do
  [ -f "$f" ] || { echo "FAIL: $f not found" >&2; bad=1; }
done
exit $bad
