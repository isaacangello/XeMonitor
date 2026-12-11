#!/bin/sh
# XeMonitor — prep do boot da distro WSL Alpine no modo DIRETO.
#
# Instalado pelo MSI em /usr/local/bin/xemonitor-bridge-prep.sh e ligado
# no [boot] command do /etc/wsl.conf. No deploy direto NAO sobe daemon
# nenhum: quem lanca o bridge e a GUI (pipe
# `wsl.exe -d Alpine -- xemonitor-bridge --stdio --http`), e e essa
# sessao viva que ancora a VM (KNOWN_ISSUES #42). Um daemon de boot
# disputaria os bytes da serial com o bridge do pipe.
#
# Aqui so preparamos o kernel p/ o attach usbipd do CH340 (modulos),
# que e tudo que o bridge do pipe precisa encontrar pela frente.

/sbin/modprobe usbip-core 2>/dev/null
/sbin/modprobe vhci-hcd 2>/dev/null
/sbin/modprobe ch341 2>/dev/null

exit 0
