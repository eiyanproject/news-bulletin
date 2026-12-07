#!/usr/bin/env bash
# Proves the secret scan fails on a planted fake key. Usage: secret-scan-selftest.sh
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cd "$tmp"; git init -q
# Built at runtime so this script itself holds no key-shaped string.
printf 'aws_key = "%s%s"\n' "AKIA" "QYLPMN5HHHFPZAM3" > leaked.txt
git add leaked.txt
if gitleaks detect --no-banner --source . --no-git --config "$root/.gitleaks.toml" >/dev/null 2>&1; then
  echo "FAIL: scan passed on a planted key" >&2; exit 1
fi
echo "OK: scan fails on planted key"
