#!/usr/bin/env bash
# Kumpulkan info firmware-attributes, hp-wmi sysfs, MOK/Secure Boot.
set -uo pipefail
PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$PROJECT/analysis/fwattr_dump.txt"
{
  echo "=== firmware-attributes tree ==="
  ls -laR /sys/class/firmware-attributes/ 2>&1 | head -300
  echo
  echo "=== attribute text files ==="
  find /sys/class/firmware-attributes -maxdepth 5 -type f \( -name current_value -o -name possible_values -o -name display_name -o -name type -o -name display_name_language_code \) 2>/dev/null | while read -r f; do
    echo "-- $f"
    cat "$f" 2>&1 | head -50
    echo
  done
  echo
  echo "=== /sys/kernel/debug/acpi ==="
  ls -la /sys/kernel/debug/acpi 2>&1
  echo
  echo "=== hp-wmi sysfs ==="
  ls -la /sys/devices/platform/hp-wmi/ 2>&1
  echo
  echo "=== MOK / secure boot ==="
  mokutil --sb-state 2>&1
  mokutil --list-enrolled 2>&1 | head -40
} > "$OUT" 2>&1
if [ -n "${SUDO_UID:-}" ] && [ -n "${SUDO_GID:-}" ]; then
  chown "$SUDO_UID:$SUDO_GID" "$OUT"
fi
chmod 644 "$OUT"
echo "wrote $OUT"
