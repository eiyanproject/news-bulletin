#!/usr/bin/env bash
# Fails if .env.example has a value, or is missing a variable the code uses.
set -euo pipefail
cd "$(dirname "$0")/.."
bad=0
if grep -Ev '^\s*(#|$)|^[A-Z][A-Z0-9_]*=$' .env.example; then
  echo "FAIL: .env.example lines above are not NAME= with an empty value" >&2; bad=1
fi
names=$(grep -ohE '"[A-Z][A-Z0-9_]{3,}"' service/src/config.rs | tr -d '"' | sort -u)
for n in $names; do
  grep -q "^$n=$" .env.example || { echo "FAIL: $n missing from .env.example" >&2; bad=1; }
done
wnames=$(grep -ohE '"[A-Z][A-Z0-9_]{3,}"' worker/scraper/config.py | tr -d '"' | sort -u)
for n in $wnames; do
  grep -q "^$n=$" .env.example || { echo "FAIL: $n missing from .env.example (worker)" >&2; bad=1; }
done
git check-ignore -q .env || { echo "FAIL: .env is not git-ignored" >&2; bad=1; }
git check-ignore -q .env.example && { echo "FAIL: .env.example is ignored" >&2; bad=1; }
exit $bad
