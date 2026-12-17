#!/usr/bin/env bash
# Stop and remove the hp14s-batcare daemon, CLI, config and systemd service.
set -euo pipefail

[ "$(id -u)" -eq 0 ] || { echo "must run as root (sudo)" >&2; exit 1; }

systemctl disable --now hp14s-batcare.service 2>/dev/null || true
rm -f /etc/systemd/system/hp14s-batcare.service
rm -f /usr/local/libexec/hp14s-batcare-daemon.py
rm -f /usr/local/bin/hp14s-batcare
systemctl daemon-reload
echo "Removed daemon and service. /etc/hp14s-batcare.conf was left in place."
