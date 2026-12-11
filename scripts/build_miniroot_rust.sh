#!/usr/bin/env bash
# build_miniroot_rust.sh — miniroot Alpine (minirootfs 3.25) com o bridge
# RUST musl estático (v0.8.17+). Substitui build_miniroot.sh/build_miniroot_ci.sh
# (que dependiam do bridge Zig, removido em v0.8.17).
#
# Nome do tarball (docs/bridge-versioning.md):
#   alpine-bridge-<VERSION>.<BRIDGE_BUILD>-x86_64.tar.gz
# lido do próprio binário via --print-version; rolling 10.
#
# Pré-requisitos:
#   - docker ativo (grupo docker) — roda no Linux ou WSL (distro Arch)
#   - alpine-minirootfs-*.tar.gz na raiz do repo (o usuário baixa a base nova)
#   - bridge musl: cargo build --release --target x86_64-unknown-linux-musl -p xemonitor-bridge
#     (crates sem código C → linker rust-lld; ver .cargo/config.toml)
#
# Uso:
#   bash scripts/build_miniroot_rust.sh                 # valida dentro do container
#   MINIROOTFS=... BRIDGE_BIN=... bash scripts/build_miniroot_rust.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VER="$(tr -d '[:space:]' < "$ROOT/VERSION")"
ARCH="x86_64"
OUT_DIR="${OUT_DIR:-$ROOT/packaging/windows/miniroots}"
MINIROOTFS="${MINIROOTFS:-$(ls -1t "$ROOT"/alpine-minirootfs-*.tar.gz 2>/dev/null | grep -v bridge | head -1)}"
BRIDGE_BIN="${BRIDGE_BIN:-$ROOT/target/x86_64-unknown-linux-musl/release/xemonitor-bridge}"
AUTOSTART_SRC="$ROOT/packaging/windows/wix/scripts/xemonitor-bridge-autostart.sh"
PREP_SRC="$ROOT/packaging/windows/wix/scripts/xemonitor-bridge-prep.sh"
CONTAINER="xem-miniroot-build"
IMG="xem-miniroot-rust:${VER}"
PROBE_PORT="19000"

[ -f "$MINIROOTFS" ] || { echo "[ERRO] minirootfs não encontrado: $MINIROOTFS" >&2; exit 1; }
[ -x "$BRIDGE_BIN" ] || { echo "[ERRO] bridge musl não encontrado: $BRIDGE_BIN" >&2; exit 1; }
[ -f "$AUTOSTART_SRC" ] || { echo "[ERRO] autostart não encontrado: $AUTOSTART_SRC" >&2; exit 1; }

# Identidade completa do bridge: <VERSION>.<BRIDGE_BUILD> (machine-readable).
FULLVER="$("$BRIDGE_BIN" --print-version 2>/dev/null | tr -d '[:space:]' || true)"
case "$FULLVER" in
    "${VER}".*) ;;
    *) echo "[ERRO] bridge --print-version '$FULLVER' não começa com VERSION '$VER' — recompile o bridge" >&2; exit 1 ;;
esac
NAME="alpine-bridge-${FULLVER}-${ARCH}.tar.gz"
echo "[miniroot-rust] base: $(basename "$MINIROOTFS")"
echo "[miniroot-rust] bridge: $BRIDGE_BIN ($(file -b "$BRIDGE_BIN" | cut -d, -f1-2))"
echo "[miniroot-rust] identidade: $FULLVER -> $NAME"

docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
docker import "$MINIROOTFS" "$IMG" >/dev/null

# Setup do rootfs: openrc + init script + autostart + wsl.conf + bridge +
# usuário uucp p/ o device.
docker run -d --name "$CONTAINER" "$IMG" sleep infinity >/dev/null
docker exec "$CONTAINER" /bin/sh -c '
    apk add --no-cache openrc busybox-openrc e2fsprogs iproute2 >/dev/null 2>&1 || true
    addgroup -S uucp 2>/dev/null || true
    adduser -S -H -G uucp xemonitor 2>/dev/null || true
    mkdir -p /usr/local/bin /etc/xemonitor
'
docker cp "$BRIDGE_BIN" "$CONTAINER":/usr/local/bin/xemonitor-bridge
docker cp "$ROOT/openrc/xemonitor-bridge" "$CONTAINER":/etc/init.d/xemonitor-bridge
docker cp "$AUTOSTART_SRC" "$CONTAINER":/usr/local/bin/xemonitor-bridge-autostart.sh
docker cp "$PREP_SRC" "$CONTAINER":/usr/local/bin/xemonitor-bridge-prep.sh
# Permissões + [boot] command do wsl.conf: no deploy DIRETO o boot só
# prepara o kernel (modprobes) — quem lança o bridge é a sessão-pipe da
# GUI (`bridge --stdio --http`), que ancora a VM (KNOWN_ISSUES #42);
# daemon de boot disputaria a serial. O autostart-daemon fica embutido
# para o fallback TCP manual.
docker exec "$CONTAINER" /bin/sh -c \
    "chmod +x /usr/local/bin/xemonitor-bridge /etc/init.d/xemonitor-bridge /usr/local/bin/xemonitor-bridge-autostart.sh /usr/local/bin/xemonitor-bridge-prep.sh && printf '[boot]\ncommand = /usr/local/bin/xemonitor-bridge-prep.sh\n' > /etc/wsl.conf && cat /etc/wsl.conf"
docker commit "$CONTAINER" "$IMG" >/dev/null
docker rm -f "$CONTAINER" >/dev/null

# ---- VALIDAÇÃO 1: o binário musl roda no Alpine (stdio com fake-scan)
echo "[miniroot-rust] validação 1: bridge --stdio --fake-scan dentro do Alpine"
FRAMES=$(docker run --rm "$IMG" /bin/sh -c \
    '/usr/local/bin/xemonitor-bridge --stdio --fake-scan 100 2>/dev/null | head -c 30 | tr -d "\r\n"' || true)
echo "[miniroot-rust] frames: ${FRAMES:0:30}"
case "$FRAMES" in
    TEST*) echo "[OK] bridge musl executa no Alpine" ;;
    *) echo "[ERRO] bridge não rodou no Alpine" >&2; exit 1 ;;
esac

# ---- VALIDAÇÃO 2: identidade embutida == nome do tarball
echo "[miniroot-rust] validação 2: --print-version dentro do Alpine == $FULLVER"
PV=$(docker run --rm "$IMG" /usr/local/bin/xemonitor-bridge --print-version 2>/dev/null | tr -d '[:space:]' || true)
if [ "$PV" != "$FULLVER" ]; then
    echo "[ERRO] --print-version '$PV' != esperado '$FULLVER'" >&2; exit 1
fi
echo "[OK] identidade confere: $PV"

# ---- VALIDAÇÃO 3: modo híbrido com rede (TCP publicado pelo docker)
echo "[miniroot-rust] validação 3: TCP+HTTP na rede do container"
docker rm -f xem-miniroot-probe >/dev/null 2>&1 || true
docker run -d --name xem-miniroot-probe -p "${PROBE_PORT}:9000" "$IMG" \
    /usr/local/bin/xemonitor-bridge --http --fake-scan 300 >/dev/null
sleep 2
GOT=$(timeout 8 python3 -c "
import socket
s = socket.create_connection(('127.0.0.1', $PROBE_PORT), 3)
s.settimeout(3)
a = s.recv(64).decode(errors='replace')
b = s.recv(64).decode(errors='replace')
print((a + b).strip())
s.close()" || true)
docker rm -f xem-miniroot-probe >/dev/null
case "$GOT" in
    TEST*) echo "[OK] TCP 9000 entrega fake-scans (${GOT})" ;;
    *) echo "[ERRO] TCP não entregou: '$GOT'" >&2; exit 1 ;;
esac

# ---- VALIDAÇÃO 4: modo direto (--stdio --http, mesma fonte p/ pipe e HTTP)
echo "[miniroot-rust] validação 4: --stdio --http (health + /stream + stdout)"
docker rm -f xem-miniroot-probe2 >/dev/null 2>&1 || true
docker run -d --name xem-miniroot-probe2 -p "${PROBE_PORT}:9001" "$IMG" \
    /usr/local/bin/xemonitor-bridge --stdio --http --fake-scan 200 >/dev/null
sleep 2
HEALTH=$(timeout 8 python3 -c "
import urllib.request
try:
    print(urllib.request.urlopen('http://127.0.0.1:$PROBE_PORT/health', timeout=3).status)
except Exception as e:
    print('ERR', e)" || true)
STREAM=$(timeout 8 python3 -c "
import urllib.request
buf = b''
try:
    r = urllib.request.urlopen('http://127.0.0.1:$PROBE_PORT/stream', timeout=5)
    while len(buf) < 128:
        c = r.read(64)
        if not c: break
        buf += c
except Exception:
    pass
print(buf.decode(errors='replace'))" || true)
PIPE=$(docker logs xem-miniroot-probe2 2>/dev/null | grep -c TEST || true)
docker rm -f xem-miniroot-probe2 >/dev/null
if [ "$HEALTH" != "200" ]; then
    echo "[ERRO] --stdio --http: /health '$HEALTH' != 200" >&2; exit 1
fi
case "$STREAM" in
    *TEST*) echo "[OK] --stdio --http: /stream entregou TEST da mesma fonte" ;;
    *) echo "[ERRO] --stdio --http: /stream sem TEST ('${STREAM:0:80}')" >&2; exit 1 ;;
esac
if [ "${PIPE:-0}" -lt 3 ]; then
    echo "[ERRO] --stdio --http: stdout do pipe com $PIPE frames (<3)" >&2; exit 1
fi
echo "[OK] --stdio --http: health 200 + stream TEST + pipe com $PIPE frames"

# ---- Export (docker export = rootfs tarball p/ wsl --import)
mkdir -p "$OUT_DIR"
echo "[miniroot-rust] exportando $OUT_DIR/$NAME"
# recria um container efêmero só para o export (o de cima já foi removido)
docker run --name "$CONTAINER" "$IMG" /bin/true >/dev/null 2>&1
docker export "$CONTAINER" | gzip > "$OUT_DIR/$NAME"
docker rm -f "$CONTAINER" >/dev/null

# Rolling: mantém o nome fixo p/ o MSI + os 10 mais recentes
cp -f "$OUT_DIR/$NAME" "$OUT_DIR/alpine-bridge-current.tar.gz"
ls -1t "$OUT_DIR"/alpine-bridge-*.tar.gz 2>/dev/null | grep -v current | tail -n +11 | xargs -r rm -f
ls -la "$OUT_DIR/$NAME" "$OUT_DIR/alpine-bridge-current.tar.gz"
echo "[OK] miniroot Rust gerado: $NAME"
