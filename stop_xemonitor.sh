#!/usr/bin/env bash
# Encerra GUI + cliente + bridge. Use --system para a unit de sistema.
set -euo pipefail

SYSTEM_MODE=0
[ "${1:-}" = "--system" ] && SYSTEM_MODE=1
UNIT_NAME="${XEMONITOR_UNIT_NAME:-xemonitor-bridge}"
CFG_DIR="${XEMONITOR_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/xemonitor}"

kill_from_pidfile() {
    local file="$1" expected="$2" pid comm
    [ -f "$file" ] || return 0
    pid="$(cat "$file" 2>/dev/null || true)"
    case "$pid" in ''|*[!0-9]*) return 0 ;; esac
    comm="$(ps -p "$pid" -o comm= 2>/dev/null | tr -d ' ' || true)"
    if [ "$comm" = "$expected" ]; then kill -TERM "$pid" 2>/dev/null || true; fi
}

echo "Encerrando XeMonitor..."
kill_from_pidfile "$CFG_DIR/xemonitor-gui.pid" xemonitor-gui
kill_from_pidfile "$CFG_DIR/xemonitor.pid" xemonitor

if [ "$SYSTEM_MODE" = "1" ]; then
    sudo systemctl stop xemonitor-bridge
else
    systemctl --user stop "$UNIT_NAME" 2>/dev/null || true
    if [ "$UNIT_NAME" = "xemonitor-bridge" ] && systemctl is-active --quiet xemonitor-bridge 2>/dev/null; then
        sudo -n systemctl stop xemonitor-bridge 2>/dev/null || true
    fi
fi
echo "XeMonitor encerrado."
