#!/usr/bin/env bash
# Install/update the native Rust GTK4 desktop app + privileged Unix-socket helper.
set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

[ "$(id -u)" -eq 0 ] || { echo "must run as root (sudo/pkexec)" >&2; exit 1; }

UI_BIN="$PROJECT/app/target/release/hp14s-batcare-ui"
AGENT_BIN="$PROJECT/app/target/release/hp14s-batcare-agent"
if [ ! -x "$UI_BIN" ] || [ ! -x "$AGENT_BIN" ]; then
  echo "Binari belum di-build. Jalankan dulu sebagai user biasa:" >&2
  echo "  cd \"$PROJECT/app\" && cargo build --release" >&2
  exit 1
fi

# Determine the desktop user that gets access to the helper socket.
TARGET_UID="${PKEXEC_UID:-${SUDO_UID:-$(stat -c %u "$PROJECT")}}"
TARGET_USER="$(getent passwd "$TARGET_UID" | cut -d: -f1 || true)"
if [ -z "$TARGET_USER" ]; then
  TARGET_USER="$(stat -c %U "$PROJECT")"
fi
echo "Desktop user for helper socket group: $TARGET_USER"

# Remove legacy web UI service/files if present.
systemctl disable --now hp14s-batcare-web.service 2>/dev/null || true
rm -f /etc/systemd/system/hp14s-batcare-web.service
rm -f /usr/local/libexec/hp14s-batcare-web.py
rm -f /usr/local/libexec/hp14s-batcare-web.html

install -Dm755 "$UI_BIN" /usr/local/bin/hp14s-batcare-ui
install -Dm755 "$AGENT_BIN" /usr/local/libexec/hp14s-batcare-agent
install -Dm644 "$PROJECT/assets/hp14s-batcare.svg" /usr/share/icons/hicolor/scalable/apps/hp14s-batcare.svg
install -Dm644 "$PROJECT/packaging/id.shidqifa.Hp14sBatteryCare.desktop" /usr/share/applications/id.shidqifa.Hp14sBatteryCare.desktop

sed "s/__USER__/${TARGET_USER}/g" "$PROJECT/systemd/hp14s-batcare-agent.service" \
  > /etc/systemd/system/hp14s-batcare-agent.service

systemctl daemon-reload
systemctl enable hp14s-batcare-agent.service
systemctl restart hp14s-batcare-agent.service
sleep 1
systemctl --no-pager --full status hp14s-batcare-agent.service || true

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi

echo
echo "Aplikasi terpasang. Cari 'Battery Care HP 14s' di aplikasi / dock."
echo "Jalankan dari terminal: hp14s-batcare-ui"
