#!/usr/bin/env bash
# Dump ACPI tables (DSDT/SSDT) ke folder project agar bisa dianalisis sebagai user biasa.
# Jalankan dengan sudo: sudo scripts/dump_acpi.sh
set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$PROJECT/tables"
mkdir -p "$OUT"

for f in /sys/firmware/acpi/tables/*; do
  [ -f "$f" ] || continue
  cp -f "$f" "$OUT/"
done

if [ -d /sys/firmware/acpi/tables/dynamic ]; then
  for f in /sys/firmware/acpi/tables/dynamic/*; do
    [ -f "$f" ] || continue
    cp -f "$f" "$OUT/dynamic_$(basename "$f")"
  done
fi

cp -f /sys/firmware/acpi/tables/data/BGRT "$OUT/" 2>/dev/null || true

if [ -n "${SUDO_UID:-}" ] && [ -n "${SUDO_GID:-}" ]; then
  chown -R "$SUDO_UID:$SUDO_GID" "$OUT"
fi
chmod -R u+rwX,go+rX "$OUT"

echo "ACPI tables copied to $OUT:"
ls -l "$OUT" | sed -n '1,80p'
