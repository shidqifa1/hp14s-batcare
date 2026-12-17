#!/usr/bin/env bash
# Remove the patched hp-wmi module and reload the stock kernel module.
set -euo pipefail

KVER="$(uname -r)"
DST="/lib/modules/${KVER}/updates/hp-wmi.ko"

[ "$(id -u)" -eq 0 ] || { echo "must run as root (sudo)" >&2; exit 1; }

if [ -e /sys/class/power_supply/BAT0/charge_behaviour ]; then
  # Leave the battery in normal charging mode before removing control.
  echo auto > /sys/class/power_supply/BAT0/charge_behaviour 2>/dev/null || true
fi

rm -f "$DST"
depmod -a "$KVER"
modprobe -r hp_wmi 2>/dev/null || true
modprobe hp_wmi || true
echo "Stock hp-wmi restored: $(modinfo -n hp_wmi)"
