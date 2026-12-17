#!/usr/bin/env bash
# Probe firmware-attributes dan acpidbg untuk melihat perilaku GBCO.
set -uo pipefail
PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$PROJECT/analysis/state_probe.txt"
DBG="/sys/kernel/debug/acpi/acpidbg"
{
  echo "=== firmware attributes (follow symlink) ==="
  find -L /sys/class/firmware-attributes -maxdepth 5 -type d 2>/dev/null | head -100
  echo "--- files ---"
  find -L /sys/class/firmware-attributes/hp-bioscfg/attributes -maxdepth 3 -type f 2>/dev/null | while read -r f; do
    echo "-- $f"
    cat "$f" 2>&1 | head -30
    echo
  done
  echo
  echo "=== acpidbg probe ==="
  if [ -e "$DBG" ]; then
    # try namespace listing first
    printf 'Namespace\n' > "$DBG" 2>&1
    sleep 0.3
    echo "--- response Namespace ---"
    timeout 3 cat "$DBG" 2>&1 | head -80
    echo
    echo "--- Execute GBCO ---"
    printf 'Execute \\_SB.WMID.GBCO\n' > "$DBG" 2>&1
    sleep 0.5
    timeout 3 cat "$DBG" 2>&1 | head -80
    echo
    echo "--- dmesg tail ---"
    dmesg 2>&1 | tail -40
  else
    echo "no $DBG"
  fi
} > "$OUT" 2>&1
if [ -n "${SUDO_UID:-}" ] && [ -n "${SUDO_GID:-}" ]; then
  chown "$SUDO_UID:$SUDO_GID" "$OUT"
fi
chmod 644 "$OUT"
echo "wrote $OUT"
