#!/usr/bin/env bash
# SEC-12: every third-party `uses:` in workflows must be pinned to a 40-hex commit SHA.
set -euo pipefail
dir="${1:-.github/workflows}"
bad=$(grep -rnE '^\s*-?\s*uses:' "$dir" | grep -vE 'uses:\s*\./' | grep -vE 'uses:\s*[^ ]+@[0-9a-f]{40}(\s|$)' || true)
if [ -n "$bad" ]; then
  echo "Actions not pinned by commit SHA:" >&2; echo "$bad" >&2; exit 1
fi
echo "all actions pinned by SHA"
