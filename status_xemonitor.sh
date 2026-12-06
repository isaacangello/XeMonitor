#!/usr/bin/env bash
# Status operacional; retorna 1 quando o modo configurado não está saudável.
set -u
CFG_DIR="${XEMONITOR_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/xemonitor}"
CONF="$CFG_DIR/xemonitor-gui.conf"
UNIT_NAME="${XEMONITOR_UNIT_NAME:-xemonitor-bridge}"
PORT="${XEMONITOR_TCP_PORT:-9000}"
HTTP_PORT="${XEMONITOR_HTTP_PORT:-9001}"
MODE="systemd-user"
SOURCE="tcp"
DEVICE="/dev/ttyUSB0"
AUTO_ENABLE=1
FAILED=0

if [ -f "$CONF" ]; then
    while IFS='=' read -r key value; do
        case "$key" in
            server_mode) MODE="${value%$'\r'}" ;;
            source_mode) SOURCE="${value%$'\r'}" ;;
            serial_device) DEVICE="${value%$'\r'}" ;;
            tcp_port) PORT="${value%$'\r'}" ;;
            auto_enable) [ "${value%$'\r'}" = "false" ] && AUTO_ENABLE=0 ;;
        esac
    done < "$CONF"
fi

echo "XeMonitor: source=$SOURCE mode=$MODE device=$DEVICE"
if [ "$SOURCE" = "tcp" ] && [ "$MODE" != "external" ]; then
    if [ "$MODE" = "systemd-system" ]; then
        systemctl is-active --quiet xemonitor-bridge || FAILED=1
        if [ "$AUTO_ENABLE" = "1" ]; then systemctl is-enabled --quiet xemonitor-bridge || FAILED=1; fi
    else
        systemctl --user is-active --quiet "$UNIT_NAME" || FAILED=1
        if [ "$AUTO_ENABLE" = "1" ]; then systemctl --user is-enabled --quiet "$UNIT_NAME" || FAILED=1; fi
    fi
    python3 -c "import socket,urllib.request; s=socket.create_connection(('127.0.0.1',$PORT),1); s.close(); urllib.request.urlopen('http://127.0.0.1:$HTTP_PORT/health',timeout=1).read()" 2>/dev/null || FAILED=1
    # Divergência conf x bridge (KNOWN_ISSUES #37): a conf mudou de porta
    # depois do bridge subir (ex.: edição no GUI) -> cliente conecta no vazio.
    BRIDGE_PORTS="$(ss -tlnp 2>/dev/null | grep 'xemonitor-bridg' | grep -oE ':[0-9]+ ' | tr -d ': ' | sort -un | tr '\n' ' ')"
    if [ -n "${BRIDGE_PORTS// /}" ] && ! printf '%s\n' $BRIDGE_PORTS | grep -qx "$PORT"; then
        echo "[ERRO] Divergência de porta: bridge escuta em [$BRIDGE_PORTS], conf pede $PORT."
        echo "       Rode run_xemonitor.sh (ou reinicie a stack) para reconciliar."
        FAILED=1
    fi
fi

for process in xemonitor-gui xemonitor; do
    if pgrep -x "$process" >/dev/null 2>&1; then echo "[OK] $process rodando."; else echo "[OFF] $process parado."; fi
done
if [ "$SOURCE" = "serial" ]; then
    if [ -e "$DEVICE" ]; then echo "[OK] $DEVICE existe."; else echo "[ERRO] $DEVICE não existe."; FAILED=1; fi
fi
exit "$FAILED"
