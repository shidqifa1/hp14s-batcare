#!/usr/bin/env bash
# Install the signed patched hp-wmi module into /lib/modules/$(uname -r)/updates
# and load it, replacing the stock hp-wmi module until the next kernel update
# (or until scripts/uninstall_module.sh is run).
set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
KVER="$(uname -r)"
SRC="$PROJECT/dist/hp-wmi.ko"
DST_DIR="/lib/modules/${KVER}/updates"
DST="$DST_DIR/hp-wmi.ko"

[ "$(id -u)" -eq 0 ] || { echo "must run as root (sudo)" >&2; exit 1; }
[ -f "$SRC" ] || { echo "missing signed module $SRC (run scripts/sign_module.sh)" >&2; exit 1; }

echo "Installed module will be: $DST"
mkdir -p "$DST_DIR"
cp -f "$SRC" "$DST"
depmod -a "$KVER"

# Show whether the module loader will pick the updates copy
modinfo -n hp_wmi

echo "Reloading hp_wmi..."
modprobe -r hp_wmi 2>/dev/null || true
if ! modprobe hp_wmi; then
  echo "ERROR: failed to load patched hp-wmi; rolling back to stock module" >&2
  rm -f "$DST"
  depmod -a "$KVER"
  modprobe hp_wmi || true
  dmesg 2>/dev/null | tail -20 || true
  exit 1
fi

sleep 1
echo "Loaded module: $(cat /sys/module/hp_wmi/srcversion 2>/dev/null || true)"
echo "Signer: $(modinfo -F signer "$DST" 2>/dev/null || true)"
if [ -e /sys/class/power_supply/BAT0/charge_behaviour ]; then
  echo "OK: /sys/class/power_supply/BAT0/charge_behaviour exists:"
  cat /sys/class/power_supply/BAT0/charge_behaviour
else
  echo "ERROR: charge_behaviour sysfs not present after loading module" >&2
  dmesg 2>/dev/null | tail -30 || true
  exit 1
fi
