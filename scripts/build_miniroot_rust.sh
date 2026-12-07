#!/usr/bin/env bash
# build_miniroot_rust.sh — miniroot Alpine (minirootfs 3.25) com o bridge
# RUST musl estático (v0.8.17+). Substitui build_miniroot.sh/build_miniroot_ci.sh
# (que dependiam do bridge Zig, removido em v0.8.17).
#
# Pré-requisitos:
#   - docker ativo (grupo docker)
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
NAME="alpine-bridge-${VER}-${ARCH}.tar.gz"
OUT_DIR="${OUT_DIR:-$ROOT/packaging/windows/miniroots}"
MINIROOTFS="${MINIROOTFS:-$(ls -1t "$ROOT"/alpine-minirootfs-*.tar.gz 2>/dev/null | grep -v bridge | head -1)}"
BRIDGE_BIN="${BRIDGE_BIN:-$ROOT/target/x86_64-unknown-linux-musl/release/xemonitor-bridge}"
CONTAINER="xem-miniroot-build"
IMG="xem-miniroot-rust:${VER}"
PROBE_PORT="19000"

[ -f "$MINIROOTFS" ] || { echo "[ERRO] minirootfs não encontrado: $MINIROOTFS" >&2; exit 1; }
[ -x "$BRIDGE_BIN" ] || { echo "[ERRO] bridge musl não encontrado: $BRIDGE_BIN" >&2; exit 1; }
echo "[miniroot-rust] base: $(basename "$MINIROOTFS")"
echo "[miniroot-rust] bridge: $BRIDGE_BIN ($(file -b "$BRIDGE_BIN" | cut -d, -f1-2))"

docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
docker import "$MINIROOTFS" "$IMG" >/dev/null

# Setup do rootfs: openrc + init script + bridge + usuário uucp p/ o device.
docker run --name "$CONTAINER" "$IMG" /bin/sh -c '
    apk add --no-cache openrc busybox-openrc e2fsprogs >/dev/null 2>&1 || true
    addgroup -S uucp 2>/dev/null || true
    adduser -S -H -G uucp xemonitor 2>/dev/null || true
    mkdir -p /usr/local/bin /etc/xemonitor
'
docker cp "$BRIDGE_BIN" "$CONTAINER":/usr/local/bin/xemonitor-bridge
docker cp "$ROOT/openrc/xemonitor-bridge" "$CONTAINER":/etc/init.d/xemonitor-bridge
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

# ---- VALIDAÇÃO 2: modo híbrido com rede (TCP publicado pelo docker)
echo "[miniroot-rust] validação 2: TCP+HTTP na rede do container"
docker rm -f xem-miniroot-probe >/dev/null 2>&1 || true
docker run -d --name xem-miniroot-probe -p "${PROBE_PORT}:9000" "$IMG" \
    /usr/local/bin/xemonitor-bridge --http --fake-scan 300 >/dev/null
sleep 2
GOT=$(timeout 3 python3 -c "
import socket
s = socket.create_connection(('127.0.0.1', $PROBE_PORT), 2)
print(s.recv(64).decode(errors='replace').strip())
s.close()" || true)
docker rm -f xem-miniroot-probe >/dev/null
case "$GOT" in
    TEST*) echo "[OK] TCP 9000 entrega fake-scans (${GOT})" ;;
    *) echo "[ERRO] TCP não entregou: '$GOT'" >&2; exit 1 ;;
esac

# ---- Export (docker export = rootfs tarball p/ wsl --import)
mkdir -p "$OUT_DIR"
echo "[miniroot-rust] exportando $OUT_DIR/$NAME"
docker export "$CONTAINER" 2>/dev/null || true
# recria um container efêmero só para o export (o de cima já foi removido)
docker run --name "$CONTAINER" "$IMG" /bin/true >/dev/null 2>&1
docker export "$CONTAINER" | gzip > "$OUT_DIR/$NAME"
docker rm -f "$CONTAINER" >/dev/null

# Rolling: mantém o nome fixo p/ o Inno Setup + os 4 mais recentes
cp -f "$OUT_DIR/$NAME" "$OUT_DIR/alpine-bridge-current.tar.gz"
ls -1t "$OUT_DIR"/alpine-bridge-*.tar.gz 2>/dev/null | grep -v current | tail -n +5 | xargs -r rm -f
ls -la "$OUT_DIR/$NAME" "$OUT_DIR/alpine-bridge-current.tar.gz"
echo "[OK] miniroot Rust gerado: $NAME"
