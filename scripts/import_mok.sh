#!/usr/bin/env bash
# Queue the project MOK certificate for enrollment in MokManager.
# Run as root (pkexec/sudo). Uses a one-time MOK password; override with
# MOK_PASSWORD=... environment variable if you want a different one.
set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DER="$PROJECT/mok/MOK.der"
MOK_PASSWORD="${MOK_PASSWORD:-hp14s-mok}"

[ -f "$DER" ] || { echo "missing $DER" >&2; exit 1; }

TEST_OUT="$(mokutil --test-key "$DER" 2>&1 || true)"
if printf '%s\n' "$TEST_OUT" | grep -q ' is enrolled'; then
  echo "MOK key is already enrolled."
  exit 0
fi

HASHFILE="$(mktemp)"
trap 'rm -f "$HASHFILE"' EXIT
mokutil --generate-hash="$MOK_PASSWORD" > "$HASHFILE"

echo "Importing $DER..."
mokutil --import "$DER" --hash-file "$HASHFILE"

echo
echo "Pending keys:"
mokutil --list-new 2>/dev/null || true
echo
echo "MOK enrollment password: $MOK_PASSWORD"
echo "Reboot, then on the blue 'Perform MOK management' screen:"
echo "  Enroll MOK -> Continue -> View key 0 (CN=hp14s-batcare MOK) -> Continue"
echo "  -> enter password '$MOK_PASSWORD' -> Reboot"
