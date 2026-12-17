#!/usr/bin/env bash
# Stop and remove the native desktop app + helper service.
set -euo pipefail

[ "$(id -u)" -eq 0 ] || { echo "must run as root (sudo/pkexec)" >&2; exit 1; }

systemctl disable --now hp14s-batcare-agent.service 2>/dev/null || true
rm -f /etc/systemd/system/hp14s-batcare-agent.service
rm -f /usr/local/bin/hp14s-batcare-ui
rm -f /usr/local/libexec/hp14s-batcare-agent
rm -f /usr/share/applications/id.shidqifa.Hp14sBatteryCare.desktop
rm -f /usr/share/icons/hicolor/scalable/apps/hp14s-batcare.svg
systemctl daemon-reload
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
echo "Removed HP 14s Battery Care desktop app."
