#!/usr/bin/env bash
# Integração sem hardware: entrypoint -> systemd-user temporário -> TCP -> cliente.
# XEMONITOR_TEST_BIN_DIR permite testar binários alternativos (ex.: build Rust
# em target/release); default: zig-out/bin.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_ROOT="${XEMONITOR_TEST_BIN_DIR:-$ROOT/zig-out/bin}"
BRIDGE_SRC="$BIN_ROOT/bridge"
[ -x "$BRIDGE_SRC" ] || BRIDGE_SRC="$BIN_ROOT/xemonitor-bridge"
for b in "$BIN_ROOT/xemonitor" "$BRIDGE_SRC"; do
    [ -x "$b" ] || { echo "Compile antes: zig build && zig build bridge (ou cargo build --release)" >&2; exit 1; }
done
command -v python3 >/dev/null
systemctl --user show-environment >/dev/null 2>&1 || {
    echo "[SKIP] systemd --user indisponível."; exit 77;
}

mkdir -p /tmp/opencode
TMP="$(mktemp -d /tmp/opencode/xemonitor-entrypoint.XXXXXX)"
mkdir -p "$TMP/bin" "$TMP/config"
USER_UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$USER_UNIT_DIR"
ln -s "$BIN_ROOT/xemonitor" "$TMP/bin/xemonitor"
ln -s "$BRIDGE_SRC" "$TMP/bin/xemonitor-bridge"
UNIT="xemonitor-test-$$"
read -r TCP_PORT HTTP_PORT < <(python3 - <<'PY'
import socket
ports=[]
for _ in range(2):
    s=socket.socket(); s.bind(('127.0.0.1',0)); ports.append(s.getsockname()[1]); s.close()
print(*ports)
PY
)
export XEMONITOR_BIN_DIR="$TMP/bin"
export XEMONITOR_CONFIG_DIR="$TMP/config"
export XEMONITOR_USER_UNIT_DIR="$USER_UNIT_DIR"
export XEMONITOR_UNIT_NAME="$UNIT"
export XEMONITOR_TCP_PORT="$TCP_PORT"
export XEMONITOR_HTTP_PORT="$HTTP_PORT"
CLIENT_PID=""
cleanup() {
    [ -n "$CLIENT_PID" ] && kill "$CLIENT_PID" 2>/dev/null || true
    [ -n "$CLIENT_PID" ] && wait "$CLIENT_PID" 2>/dev/null || true
    systemctl --user disable --now "$UNIT" >/dev/null 2>&1 || true
    rm -f "$USER_UNIT_DIR/$UNIT.service"
    systemctl --user daemon-reload >/dev/null 2>&1 || true
    rm -rf "$TMP"
}
trap cleanup EXIT

wait_log() {
    local file="$1" pattern="$2"
    for _ in $(seq 1 100); do
        grep -q "$pattern" "$file" 2>/dev/null && return 0
        sleep 0.1
    done
    echo "Conteúdo de $file:" >&2; cat "$file" >&2 || true
    return 1
}

"$ROOT/run_xemonitor" start --source tcp --fake-scan 25 --bridge-only
systemctl --user is-enabled --quiet "$UNIT"
systemctl --user is-active --quiet "$UNIT"
grep -q '^source_mode=tcp$' "$TMP/config/xemonitor-gui.conf"
grep -q '^fake_scan_ms=25$' "$TMP/config/xemonitor-gui.conf"
python3 - "$TCP_PORT" <<'PY'
import socket,sys
s=socket.create_connection(('127.0.0.1',int(sys.argv[1])),2)
s.settimeout(4); data=b''
while b'TEST' not in data:
    data += s.recv(128)
assert b'TEST' in data
s.close()
PY
# Segundo start: mesma unit, sem processos concorrentes adicionais.
"$ROOT/run_xemonitor" start --bridge-only
systemctl --user is-active --quiet "$UNIT"
# --no-enable não pode derrubar o serviço atual nem gerar falso erro de status.
"$ROOT/run_xemonitor" start --no-enable --bridge-only
if systemctl --user is-enabled --quiet "$UNIT"; then
    echo "--no-enable deixou a unit habilitada" >&2; exit 1
fi
"$ROOT/run_xemonitor" status
# External é somente consumidor: não para nem desabilita o bridge local.
"$ROOT/run_xemonitor" start --external --bridge-only
systemctl --user is-active --quiet "$UNIT"
grep -q '^server_mode=external$' "$TMP/config/xemonitor-gui.conf"
# Retorna ao modo persistido user e reabilita antes do teste de boot/restart.
"$ROOT/run_xemonitor" start --user --enable --bridge-only
systemctl --user is-enabled --quiet "$UNIT"
# Dois starts simultârios são serializados pelo lock e convergem na mesma unit.
"$ROOT/run_xemonitor" start --bridge-only >"$TMP/concurrent-1.log" 2>&1 &
START_1=$!
"$ROOT/run_xemonitor" start --bridge-only >"$TMP/concurrent-2.log" 2>&1 &
START_2=$!
wait "$START_1"; wait "$START_2"
systemctl --user is-active --quiet "$UNIT"
# Restart=always: derrubar a unit temporária deve restabelecer o serviço.
OLD_PID="$(systemctl --user show -p MainPID --value "$UNIT")"
kill "$OLD_PID"
for _ in $(seq 1 50); do
    NEW_PID="$(systemctl --user show -p MainPID --value "$UNIT")"
    if systemctl --user is-active --quiet "$UNIT" && [ "$NEW_PID" != "0" ] && [ "$NEW_PID" != "$OLD_PID" ]; then break; fi
    sleep 0.2
done
systemctl --user is-active --quiet "$UNIT"
# Fluxo completo sem GUI e sem injeção física.
"$ROOT/run_xemonitor" start --no-gui --inject none >"$TMP/client.log" 2>&1 &
CLIENT_PID=$!
wait_log "$TMP/client.log" "injected 'TEST"
kill "$CLIENT_PID"; wait "$CLIENT_PID" 2>/dev/null || true; CLIENT_PID=""
"$ROOT/run_xemonitor" status
printf '[OK] entrypoint + systemd-user + TCP + fake scan + restart + cliente\n'
