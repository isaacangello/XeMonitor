#!/bin/sh
# XeMonitor bridge — autostart DAEMON na distro WSL Alpine (fallback TCP).
#
# NAO e mais o boot padrao do deploy Windows: o modo direto lanca o
# bridge pelo pipe da GUI (`--stdio --http`) e o [boot] command do
# wsl.conf aponta p/ xemonitor-bridge-prep.sh (so modprobes). Este script
# fica p/ quem voltar a transport=tcp na conf: ai e o boot command que
# garante o daemon a cada start da distro (o OpenRC no WSL para no
# runlevel "sysinit" e o servico habilitado NAO sobe sozinho) — basta
# religar o [boot] command p/ este script e rodar transport=tcp.
#
# 1) modulos do CH340 via usbip (mesmos do wsl.conf original do miniroot)
# 2) softlevel libera o rc-service no WSL/container (padrao do bridge_ctl)
# 3) servico OpenRC; fallback setsid se o rc-service nao subir o daemon

/sbin/modprobe usbip-core 2>/dev/null
/sbin/modprobe vhci-hcd 2>/dev/null
/sbin/modprobe ch341 2>/dev/null

mkdir -p /run/openrc
touch /run/openrc/softlevel
rc-service xemonitor-bridge start >/tmp/xemonitor-bridge-autostart.log 2>&1

if ! pidof xemonitor-bridge >/dev/null 2>&1; then
    setsid /usr/local/bin/xemonitor-bridge --http >/tmp/xemonitor-bridge.log 2>&1 &
fi

exit 0
