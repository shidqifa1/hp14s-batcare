#!/usr/bin/env bash
# Sign the patched hp-wmi module (and optional acpi_call) with the project MOK key.
set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
KVER="$(uname -r)"
SIGN_FILE="/usr/src/linux-headers-${KVER}/scripts/sign-file"
KEY="$PROJECT/mok/MOK.key"
CRT="$PROJECT/mok/MOK.crt"

[ -x "$SIGN_FILE" ] || { echo "sign-file not found: $SIGN_FILE" >&2; exit 1; }
[ -f "$KEY" ] && [ -f "$CRT" ] || { echo "MOK key/cert missing in $PROJECT/mok" >&2; exit 1; }
[ -f "$PROJECT/kernel/hp-wmi/hp-wmi.ko" ] || { echo "kernel/hp-wmi/hp-wmi.ko not built" >&2; exit 1; }

mkdir -p "$PROJECT/dist"

sign_one() {
  local src="$1" dst="$2"
  cp -f "$src" "$dst"
  "$SIGN_FILE" sha256 "$KEY" "$CRT" "$dst"
  echo "signed: $dst"
  modinfo -F signer "$dst" 2>/dev/null | sed 's/^/  signer: /' || true
  modinfo -F sig_key "$dst" 2>/dev/null | sed 's/^/  sig_key: /' || true
}

sign_one "$PROJECT/kernel/hp-wmi/hp-wmi.ko" "$PROJECT/dist/hp-wmi.ko"

if [ -f "$PROJECT/kernel/acpi-call/acpi_call.ko" ]; then
  sign_one "$PROJECT/kernel/acpi-call/acpi_call.ko" "$PROJECT/dist/acpi_call.ko"
fi

echo "Done. dist/:"
ls -l "$PROJECT/dist"
