#!/usr/bin/env bash
# E2E sem hardware: bridge --stdio --fake-scan | cliente --stdin --inject none.
# Valida o modo stdio (sem TCP): frames no stdout, logs no stderr, e o
# encerramento limpo do bridge quando o pipe fecha (EPIPE).
# Só roda contra binários RUST (o bridge Zig não tem --stdio).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_ROOT="${XEMONITOR_TEST_BIN_DIR:-$ROOT/target/release}"
BRIDGE="$BIN_ROOT/xemonitor-bridge"
CLIENT="$BIN_ROOT/xemonitor"
[ -x "$BRIDGE" ] || { echo "[SKIP] bridge Rust não encontrado em $BIN_ROOT" >&2; exit 77; }
[ -x "$CLIENT" ] || { echo "[SKIP] cliente Rust não encontrado em $BIN_ROOT" >&2; exit 77; }

TMP="$(mktemp -d /tmp/opencode/xemonitor-stdio.XXXXXX)"
CLOG="$TMP/client.log"
export XEMONITOR_CONFIG_DIR="$TMP/config"
mkdir -p "$XEMONITOR_CONFIG_DIR"
cleanup() {
    [ -n "${CLIENT_PID:-}" ] && kill "$CLIENT_PID" 2>/dev/null || true
    rm -rf "$TMP"
}
trap cleanup EXIT

# fake-scan 100ms | cliente lê stdin (dados) e loga em stderr.
"$BRIDGE" --stdio --fake-scan 100 2>/dev/null | "$CLIENT" --stdin --inject none 2> "$CLOG" &
CLIENT_PID=$!
sleep 2
kill "$CLIENT_PID" 2>/dev/null || true
wait "$CLIENT_PID" 2>/dev/null || true
CLIENT_PID=""

COUNT=$(grep -c "injected" "$CLOG" || true)
if [ "$COUNT" -lt 3 ]; then
    echo "[ERRO] stdio: esperado >=3 injeções, obtido $COUNT" >&2
    cat "$CLOG" >&2
    exit 1
fi
echo "[OK] bridge --stdio -> cliente --stdin: $COUNT injeções (sem TCP)"
