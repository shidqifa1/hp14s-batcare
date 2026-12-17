#!/usr/bin/env bash
# Install the hp14s-batcare daemon, CLI, config and systemd service.
set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

[ "$(id -u)" -eq 0 ] || { echo "must run as root (sudo)" >&2; exit 1; }

install -Dm755 "$PROJECT/daemon/hp14s-batcare-daemon.py" /usr/local/libexec/hp14s-batcare-daemon.py
install -Dm755 "$PROJECT/daemon/hp14s-batcare" /usr/local/bin/hp14s-batcare
if [ ! -e /etc/hp14s-batcare.conf ]; then
  install -Dm644 "$PROJECT/config/hp14s-batcare.conf" /etc/hp14s-batcare.conf
else
  echo "Keeping existing /etc/hp14s-batcare.conf"
fi
install -Dm644 "$PROJECT/systemd/hp14s-batcare.service" /etc/systemd/system/hp14s-batcare.service

systemctl daemon-reload
systemctl enable hp14s-batcare.service
systemctl restart hp14s-batcare.service
sleep 1
systemctl --no-pager --full status hp14s-batcare.service || true
