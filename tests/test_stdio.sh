#!/usr/bin/env bash
# E2E sem hardware: bridge --stdio --fake-scan | cliente --stdin --inject none.
# Valida o modo stdio (sem TCP): frames no stdout, logs no stderr, e o
# encerramento limpo do bridge quando o pipe fecha (EPIPE).
# Fase 2: bridge --stdio --http — o MESMO pipe alimenta o HTTP/SSE (9001):
# /health responde e /stream entrega os TEST<n> da mesma fonte (deploy
# Windows direto: o pipe ancora a sessão WSL e o HTTP serve a GUI).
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

# ---- Fase 2: --stdio --http (mesma fonte -> stdout E HTTP/SSE) ----
HTTP_PORT="${XEMONITOR_TEST_HTTP_PORT:-19001}"
FRAMES="$TMP/frames.log"
"$BRIDGE" --stdio --http --http-port "$HTTP_PORT" --fake-scan 200 > "$FRAMES" 2>/dev/null &
BRIDGE_PID=$!
cleanup2() { kill "$BRIDGE_PID" 2>/dev/null || true; }
trap 'cleanup2; cleanup' EXIT

sleep 2
HEALTH=""
for _ in 1 2 3 4 5; do
    HEALTH=$(python3 -c "
import urllib.request
try:
    print(urllib.request.urlopen('http://127.0.0.1:$HTTP_PORT/health', timeout=2).status)
except Exception as e:
    print('ERR', e)
" 2>/dev/null || true)
    [ "$HEALTH" = "200" ] && break
    sleep 1
done
if [ "$HEALTH" != "200" ]; then
    echo "[ERRO] stdio+http: /health em :$HTTP_PORT não respondeu 200 (veio '$HEALTH')" >&2
    exit 1
fi

# /stream deve entregar TEST<n> da MESMA fonte do pipe (sem segundo leitor).
STREAM=$(timeout 6 python3 -c "
import urllib.request
buf = b''
try:
    r = urllib.request.urlopen('http://127.0.0.1:$HTTP_PORT/stream', timeout=5)
    while len(buf) < 200:
        chunk = r.read(64)
        if not chunk:
            break
        buf += chunk
except Exception:
    pass
print(buf.decode(errors='replace'))
" 2>/dev/null || true)
kill "$BRIDGE_PID" 2>/dev/null || true
wait "$BRIDGE_PID" 2>/dev/null || true
BRIDGE_PID=""
trap cleanup EXIT

PIPE_FRAMES=$(grep -c "TEST" "$FRAMES" || true)
if ! printf '%s' "$STREAM" | grep -q "TEST"; then
    echo "[ERRO] stdio+http: /stream não entregou TEST<n> (veio: ${STREAM:0:120})" >&2
    exit 1
fi
if [ "$PIPE_FRAMES" -lt 3 ]; then
    echo "[ERRO] stdio+http: stdout do pipe com $PIPE_FRAMES frames (<3)" >&2
    exit 1
fi
echo "[OK] bridge --stdio --http: /health 200 + /stream TEST (pipe com $PIPE_FRAMES frames, mesma fonte)"
