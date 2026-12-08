#!/usr/bin/env bash
# XeMonitor — host Linux diagnostics / self-recovery (EN/PT).
#
# Uso / Usage:
#   ./diagnose_xemonitor.sh                 # --check (padrão/default)
#   ./diagnose_xemonitor.sh --check
#   ./diagnose_xemonitor.sh --fix           # para instâncias velhas e reinicia o bridge
#   ./diagnose_xemonitor.sh --test-serial   # teste live da serial (para o bridge)
#   ./diagnose_xemonitor.sh --lang us|pt_br # força o idioma (override)
#   ./diagnose_xemonitor.sh --help
#
# Cada camada é verificada e reportada com níveis OK/OFF/WARN/ERROR/INFO.
# Exit code: 0 = tudo OK; 1 = algum problema encontrado.
#
# Idioma/Language: `lang=` da conf vence; sem ele, locale do ambiente
# (LC_ALL > LC_MESSAGES > LANG); pt* => pt_br; resto => us (inglês padrão).
# Override: --lang us|pt_br ou XEMONITOR_LANG=us|pt_br.

set -u

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$REPO_DIR/zig-out/bin"
SERIAL="/dev/ttyUSB0"
PORT=9000
CFG_DIR="${XEMONITOR_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/xemonitor}"
SOURCE_MODE="tcp"
CFG_LANG=""
if [ -f "$CFG_DIR/xemonitor-gui.conf" ]; then
    while IFS='=' read -r key value; do
        value="${value%$'\r'}"
        case "$key" in
            source_mode) SOURCE_MODE="$value" ;;
            serial_device) SERIAL="$value" ;;
            tcp_port) PORT="$value" ;;
            lang) CFG_LANG="$value" ;;
        esac
    done < "$CFG_DIR/xemonitor-gui.conf"
fi
# Log rotativo por data (xemonitor-YYYY-MM-DD.log); fallback p/ legado.
LOG="$CFG_DIR/xemonitor-$(date +%Y-%m-%d).log"
[ -f "$LOG" ] || LOG="$CFG_DIR/xemonitor.log"
MODE="check"
FAIL=0

# ------------------------------------------------------------------ idioma
detect_lang() {
    local loc="${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}"
    case "$loc" in
        ""|C|POSIX|posix|C.UTF-8|C.utf8) printf 'us\n' ;;
        pt*|PT*)                         printf 'pt_br\n' ;;
        *)                               printf 'us\n' ;;
    esac
}

lang_valid() { [ "$1" = "us" ] || [ "$1" = "pt_br" ]; }

# Precedência: --lang > XEMONITOR_LANG > lang= da conf > locale do ambiente.
resolve_lang() {
    local l="${1:-}"
    if [ -z "$l" ] && [ -n "${XEMONITOR_LANG:-}" ]; then l="$XEMONITOR_LANG"; fi
    if ! lang_valid "$l"; then
        if lang_valid "$CFG_LANG"; then l="$CFG_LANG"; else l="$(detect_lang)"; fi
    fi
    printf '%s' "$l"
}

LANG_SEL="$(resolve_lang "")"

set_messages() {
    case "$LANG_SEL" in
        pt_br)
            P_OK='[OK]    '; P_OFF='[OFF]   '; P_WARN='[AVISO] '; P_ERR='[ERRO]  '; P_INFO='[INFO]  '
            M_USAGE=$(cat <<'EOF'
Uso:
  xemonitor-diagnose                # --check (padrão)
  xemonitor-diagnose --check
  xemonitor-diagnose --fix          # encerra instâncias velhas e reinicia o bridge
  xemonitor-diagnose --test-serial  # teste live da serial (para o bridge)
  xemonitor-diagnose --lang us|pt_br
  xemonitor-diagnose --help

Idioma: lang= da conf tem precedência; sem ele, o locale do ambiente
(LC_ALL > LC_MESSAGES > LANG). pt* => pt_br; qualquer outro => us.
Override manual: --lang us|pt_br ou XEMONITOR_LANG=us|pt_br.
EOF
)
            M_DEV_MISSING='%s não existe. Conecte o scanner (CH340) e confira: lsusb | grep -i ch340'
            M_DEV_CHAR='%s é device char, presente.'
            M_DEV_NOT_CHAR='%s não é device char (estranho).'
            M_DEV_WRITABLE='gravável pelo usuário (permissões ok).'
            M_DEV_RO='sem permissão de escrita (veja grupos abaixo / regra udev 99-ch340.rules).'
            M_GRP_HDR='grupos de acesso serial'
            M_GRP_OK='usuário em uucp/dialout.'
            M_GRP_MISSING='usuário não está em uucp/dialout (relogin ou: sg uucp -c ...).'
            M_BRG_SERIAL='modo serial direta: bridge/TCP intencionalmente desabilitado.'
            M_BRG_HDR='serviço systemd xemonitor-bridge (%s)'
            M_BRG_USER_ON='unit de usuário ativa.'
            M_BRG_USER_OFF='unit de usuário NÃO está ativa.'
            M_BRG_SYS_ON='unit de sistema ativa.'
            M_BRG_SYS_OFF='unit de sistema NÃO está ativa.'
            M_BRG_FIX_USER='Correção: systemctl --user restart xemonitor-bridge'
            M_BRG_FIX_SYS='Correção: pkexec systemctl restart xemonitor-bridge'
            M_BRG_NO_UNIT='unit não existe nos escopos user/system. Rode run_xemonitor start.'
            M_BRG_PID_BAD='MainPID=%s inválido.'
            M_BRG_PID_OK='MainPID=%s.'
            M_BRG_PROC_OK='processo é o bridge.'
            M_BRG_PROC_NO='PID %s não é o bridge (cmdline: %s).'
            M_PORT_HDR='porta TCP %s'
            M_PORT_DOWN='porta %s não está escutando.'
            M_PORT_FIX='Correção: systemctl --user restart xemonitor-bridge'
            M_PORT_UP='porta %s escutando.'
            M_PORT_OWNER='dono da porta é o nosso bridge (PID %s).'
            M_PORT_BUSY='porta %s ocupada por outro processo (PID %s).'
            M_PORT_BUSY_FIX='Correção: sudo kill %s (se for um xemonitor-bridge antigo/root)'
            M_PORT_SG_WRAP="porta ativa; dono não exibido pelo ss (wrapper 'sg uucp'), bridge MainPID=%s."
            M_PORT_ORPHAN='porta %s escutando, mas sem bridge ativo e dono não identificado.'
            M_PORT_IDENT='Identifique: sudo ss -tlnp | grep :%s'
            M_CLI_STOP='cliente não está rodando. Correção: ./run_xemonitor.sh'
            M_CLI_MULTI='%s instâncias de xemonitor rodando (esperado 1): %s'
            M_CLI_MULTI_FIX='Correção: pkill -x xemonitor e reinicie via GUI/run_xemonitor.sh'
            M_CLI_ONE='1 instância rodando (PID %s).'
            M_CLI_ESTAB='há conexão ESTAB em :%s.'
            M_CLI_NO_ESTAB='cliente rodando, mas sem conexão ESTAB em :%s (reconecta a cada 2s).'
            M_GUI_STOP='xemonitor-gui não está rodando.'
            M_GUI_ONE='1 instância rodando.'
            M_GUI_MULTI='%s instâncias de xemonitor-gui (esperado 1).'
            M_GUI_MULTI_FIX='Correção: pkill -x xemonitor-gui e reinicie.'
            M_INJ_HDR='injetor de teclado (uinput / ydotool / xdotool)'
            M_INJ_MODE='injetor do cliente: %s (sessão: %s).'
            M_INJ_UINPUT_OK='/dev/uinput presente e gravável (injetor principal).'
            M_INJ_UINPUT_RO='/dev/uinput presente mas SEM permissão de escrita — o cliente cai para o fallback (%s).'
            M_INJ_UINPUT_MISSING='/dev/uinput ausente — o cliente depende do fallback (%s).'
            M_INJ_FB_OK='%s instalado (fallback %s; só usado se o uinput falhar).'
            M_INJ_FB_OPTIONAL='%s não instalado (fallback %s opcional; só é necessário se o uinput falhar).'
            M_INJ_FB_NEEDED='%s não instalado e uinput indisponível — a injeção de teclado VAI FALHAR. Instale o pacote %s.'
            M_INJ_DIRECT_OK='injetor selecionado: %s instalado.'
            M_INJ_DIRECT_NO='injetor selecionado (%s) não instalado — a injeção de teclado VAI FALHAR.'
            M_INJ_YD_SVC_ON='serviço ydotool ativo.'
            M_INJ_YD_SVC_OFF='serviço ydotool não está ativo. Correção: systemctl --user enable --now ydotool'
            M_INJ_YD_SOCK_ON='socket .ydotool_socket escutando.'
            M_INJ_YD_SOCK_OFF='socket .ydotool_socket não encontrado (daemon pode estar com outro caminho).'
            M_INJ_NONE='--inject none: injeção de teclado desativada de propósito.'
            M_INJ_UNKNOWN='injetor desconhecido: %s'
            M_DRV_SKIP='%s não existe; pulando.'
            M_DRV_ACTIVE='driver ativo: %s'
            M_DRV_CH341='driver ch341: suporta ioctl de modem lines (DTR/RTS via TIOCMBIS/TIOCMGET).'
            M_DRV_CDC='driver cdc_acm NÃO suporta DTR/RTS (o Honeywell 1900 fica mudo).'
            M_DRV_CDC_FIX='Correção: sudo modprobe ch341 (kernel padrão do Arch/CachyOS/Debian já tem o módulo)'
            M_DRV_UNKNOWN="driver '%s': sem informação de suporte a DTR/RTS. Confirme: sudo modprobe ch341"
            M_DRV_NONE='driver do device não detectado (sem udev/sysfs).'
            M_DRV_MOD_ON='módulo ch341 carregado no kernel.'
            M_DRV_MOD_OFF='módulo ch341 NÃO carregado. Tente: sudo modprobe ch341'
            M_DRV_MODINFO='modinfo ch341: %s'
            M_DRV_MODINFO_OFF='modinfo ch341: módulo não encontrado no kernel atual.'
            M_DRV_KERNEL='kernel: %s'
            M_DRV_DMESG='dmesg (ch341/usbserial, últimas 3):'
            M_LOG_HDR='log (%s, último scan)'
            M_LOG_NONE='log não existe ainda (%s).'
            M_LOG_LAST='último scan: %s'
            M_LOG_MTIME='log modificado em: %s'
            M_LOG_NOSCAN='nenhum [scan] registrado ainda.'
            M_FIX_TITLE='Aplicando correções (--fix)'
            M_TS_TITLE='Teste live da serial (--test-serial)'
            M_FIX_KILLED='[INFO] instâncias antigas de xemonitor-gui/xemonitor encerradas.'
            M_FIX_RESTART='[INFO] reiniciando xemonitor-bridge...'
            M_FIX_WAIT='[INFO] aguardando porta %s...'
            M_FIX_PORT_OFF='porta %s não subiu após 30s.'
            M_FIX_POST='[INFO] Diagnóstico pós-fix:'
            M_FIX_HINT='Para subir GUI + cliente: ./run_xemonitor.sh'
            M_TS_STOP='[INFO] parando o bridge temporariamente para liberar %s...'
            M_TS_MISSING='%s não existe.'
            M_TS_READ='[INFO] lendo %s por 8s. DISPARE O SCANNER AGORA (ou digite no terminal).'
            M_TS_BYTES='[OK] bytes recebidos:'
            M_TS_OK='hardware + serial OK (bytes chegaram).'
            M_TS_EMPTY='nenhum byte em 8s. Verifique: scanner ligado? gatilho dispara laser? CH340 recém-reconectado?'
            M_TS_REPLUG='Tente desconectar/reconectar o cabo USB do scanner (CH340) e repetir o teste.'
            M_CHK_TITLE='Diagnóstico do XeMonitor'
            M_CHK_OK='TUDO OK. (Escaneie e confira o editor focado.)'
            M_CHK_FAIL='PROBLEMAS/CAMADAS FORA. Corrija ou rode: ./diagnose_xemonitor.sh --fix e depois ./run_xemonitor.sh'
            ;;
        *)
            P_OK='[OK]    '; P_OFF='[OFF]   '; P_WARN='[WARN]  '; P_ERR='[ERROR] '; P_INFO='[INFO]  '
            M_USAGE=$(cat <<'EOF'
Usage:
  xemonitor-diagnose                # --check (default)
  xemonitor-diagnose --check
  xemonitor-diagnose --fix          # kill stale instances and restart the bridge
  xemonitor-diagnose --test-serial  # live serial test (stops the bridge first)
  xemonitor-diagnose --lang us|pt_br
  xemonitor-diagnose --help

Language: the conf `lang=` wins; otherwise the environment locale
(LC_ALL > LC_MESSAGES > LANG). pt* => pt_br; everything else => us.
Manual override: --lang us|pt_br or XEMONITOR_LANG=us|pt_br.
EOF
)
            M_DEV_MISSING='%s does not exist. Connect the scanner (CH340) and check: lsusb | grep -i ch340'
            M_DEV_CHAR='%s is a char device, present.'
            M_DEV_NOT_CHAR='%s is not a char device (unexpected).'
            M_DEV_WRITABLE='writable by the user (permissions ok).'
            M_DEV_RO='not writable (see groups below / udev rule 99-ch340.rules).'
            M_GRP_HDR='serial access groups'
            M_GRP_OK='user is in uucp/dialout.'
            M_GRP_MISSING='user is NOT in uucp/dialout (re-login or: sg uucp -c ...).'
            M_BRG_SERIAL='direct serial mode: bridge/TCP intentionally disabled.'
            M_BRG_HDR='xemonitor-bridge systemd service (%s)'
            M_BRG_USER_ON='user unit is active.'
            M_BRG_USER_OFF='user unit is NOT active.'
            M_BRG_SYS_ON='system unit is active.'
            M_BRG_SYS_OFF='system unit is NOT active.'
            M_BRG_FIX_USER='Fix: systemctl --user restart xemonitor-bridge'
            M_BRG_FIX_SYS='Fix: pkexec systemctl restart xemonitor-bridge'
            M_BRG_NO_UNIT='unit does not exist in the user/system scopes. Run run_xemonitor start.'
            M_BRG_PID_BAD='MainPID=%s is invalid.'
            M_BRG_PID_OK='MainPID=%s.'
            M_BRG_PROC_OK='process is the bridge.'
            M_BRG_PROC_NO='PID %s is not the bridge (cmdline: %s).'
            M_PORT_HDR='TCP port %s'
            M_PORT_DOWN='port %s is not listening.'
            M_PORT_FIX='Fix: systemctl --user restart xemonitor-bridge'
            M_PORT_UP='port %s is listening.'
            M_PORT_OWNER='port owner is our bridge (PID %s).'
            M_PORT_BUSY='port %s is held by another process (PID %s).'
            M_PORT_BUSY_FIX='Fix: sudo kill %s (if it is an old/root xemonitor-bridge)'
            M_PORT_SG_WRAP="port active; owner hidden by ss (the 'sg uucp' wrapper), bridge MainPID=%s."
            M_PORT_ORPHAN='port %s is listening but no active bridge and no owner identified.'
            M_PORT_IDENT='Identify: sudo ss -tlnp | grep :%s'
            M_CLI_STOP='client is not running. Fix: ./run_xemonitor.sh'
            M_CLI_MULTI='%s xemonitor instances running (expected 1): %s'
            M_CLI_MULTI_FIX='Fix: pkill -x xemonitor and restart via GUI/run_xemonitor.sh'
            M_CLI_ONE='1 instance running (PID %s).'
            M_CLI_ESTAB='ESTAB connection on :%s.'
            M_CLI_NO_ESTAB='client running but no ESTAB connection on :%s (reconnects every 2s).'
            M_GUI_STOP='xemonitor-gui is not running.'
            M_GUI_ONE='1 instance running.'
            M_GUI_MULTI='%s xemonitor-gui instances (expected 1).'
            M_GUI_MULTI_FIX='Fix: pkill -x xemonitor-gui and restart.'
            M_INJ_HDR='keyboard injector (uinput / ydotool / xdotool)'
            M_INJ_MODE='client injector: %s (session: %s).'
            M_INJ_UINPUT_OK='/dev/uinput present and writable (primary injector).'
            M_INJ_UINPUT_RO='/dev/uinput present but NOT writable — the client falls back to the session fallback (%s).'
            M_INJ_UINPUT_MISSING='/dev/uinput missing — the client depends on the session fallback (%s).'
            M_INJ_FB_OK='%s installed (%s fallback; only used if uinput fails).'
            M_INJ_FB_OPTIONAL='%s not installed (optional %s fallback; only needed if uinput fails).'
            M_INJ_FB_NEEDED='%s not installed and uinput unavailable — keyboard injection WILL FAIL. Install the %s package.'
            M_INJ_DIRECT_OK='selected injector: %s installed.'
            M_INJ_DIRECT_NO='selected injector (%s) not installed — keyboard injection WILL FAIL.'
            M_INJ_YD_SVC_ON='ydotool service is active.'
            M_INJ_YD_SVC_OFF='ydotool service is not active. Fix: systemctl --user enable --now ydotool'
            M_INJ_YD_SOCK_ON='the .ydotool_socket socket is listening.'
            M_INJ_YD_SOCK_OFF='the .ydotool_socket socket was not found (daemon may use another path).'
            M_INJ_NONE='--inject none: keyboard injection is disabled on purpose.'
            M_INJ_UNKNOWN='unknown injector: %s'
            M_DRV_SKIP='%s does not exist; skipping.'
            M_DRV_ACTIVE='active driver: %s'
            M_DRV_CH341='ch341 driver: supports modem-line ioctls (DTR/RTS via TIOCMBIS/TIOCMGET).'
            M_DRV_CDC='cdc_acm driver does NOT support DTR/RTS (the Honeywell 1900 stays silent).'
            M_DRV_CDC_FIX='Fix: sudo modprobe ch341 (stock Arch/CachyOS/Debian kernels ship the module)'
            M_DRV_UNKNOWN="driver '%s': no DTR/RTS support information. Verify: sudo modprobe ch341"
            M_DRV_NONE='device driver not detected (no udev/sysfs).'
            M_DRV_MOD_ON='ch341 module loaded in the kernel.'
            M_DRV_MOD_OFF='ch341 module NOT loaded. Try: sudo modprobe ch341'
            M_DRV_MODINFO='modinfo ch341: %s'
            M_DRV_MODINFO_OFF='modinfo ch341: module not found in the current kernel.'
            M_DRV_KERNEL='kernel: %s'
            M_DRV_DMESG='dmesg (ch341/usbserial, last 3):'
            M_LOG_HDR='log (%s, last scan)'
            M_LOG_NONE='log does not exist yet (%s).'
            M_LOG_LAST='last scan: %s'
            M_LOG_MTIME='log modified at: %s'
            M_LOG_NOSCAN='no [scan] recorded yet.'
            M_FIX_TITLE='Applying fixes (--fix)'
            M_TS_TITLE='Live serial test (--test-serial)'
            M_FIX_KILLED='[INFO] old xemonitor-gui/xemonitor instances terminated.'
            M_FIX_RESTART='[INFO] restarting xemonitor-bridge...'
            M_FIX_WAIT='[INFO] waiting for port %s...'
            M_FIX_PORT_OFF='port %s did not come up after 30s.'
            M_FIX_POST='[INFO] Post-fix diagnostics:'
            M_FIX_HINT='To bring up GUI + client: ./run_xemonitor.sh'
            M_TS_STOP='[INFO] stopping the bridge temporarily to release %s...'
            M_TS_MISSING='%s does not exist.'
            M_TS_READ='[INFO] reading %s for 8s. TRIGGER THE SCANNER NOW (or type in the terminal).'
            M_TS_BYTES='[OK] bytes received:'
            M_TS_OK='hardware + serial OK (bytes arrived).'
            M_TS_EMPTY='no bytes in 8s. Check: scanner powered? trigger fires the laser? CH340 just reconnected?'
            M_TS_REPLUG='Try unplugging/replugging the scanner USB cable (CH340) and repeat the test.'
            M_CHK_TITLE='XeMonitor diagnostics'
            M_CHK_OK='ALL OK. (Scan and check the focused editor.)'
            M_CHK_FAIL='PROBLEMS/LAYERS DOWN. Fix or run: ./diagnose_xemonitor.sh --fix and then ./run_xemonitor.sh'
            ;;
    esac
}

# report <nível> <msg> — nível: OK | OFF | AVISO | ERRO | INFO
report() {
    local nivel="$1"
    shift
    case "$nivel" in
        OK)    printf '%s%s\n' "$P_OK" "$*" ;;
        OFF)   printf '%s%s\n' "$P_OFF" "$*"; FAIL=1 ;;
        AVISO) printf '%s%s\n' "$P_WARN" "$*" ;;
        ERRO)  printf '%s%s\n' "$P_ERR" "$*"; FAIL=1 ;;
        INFO)  printf '%s%s\n' "$P_INFO" "$*" ;;
    esac
}

usage() { printf '%s\n' "$M_USAGE"; }

set_messages
check_device() {
    echo "--- $SERIAL (CH340) ---"
    if [ ! -e "$SERIAL" ]; then
        report ERRO "$(printf "$M_DEV_MISSING" "$SERIAL")"
        return
    fi
    if [ -c "$SERIAL" ]; then
        report OK "$(printf "$M_DEV_CHAR" "$SERIAL")"
    else
        report ERRO "$(printf "$M_DEV_NOT_CHAR" "$SERIAL")"
        return
    fi
    if [ -w "$SERIAL" ]; then
        report OK "$M_DEV_WRITABLE"
    else
        report AVISO "$M_DEV_RO"
    fi
    ls -la "$SERIAL"
    echo
}

check_groups() {
    echo "--- $M_GRP_HDR ---"
    if id -nG | tr ' ' '\n' | grep -qE "uucp|dialout"; then
        report OK "$M_GRP_OK"
    else
        report AVISO "$M_GRP_MISSING"
    fi
    echo
}

check_bridge() {
    if [ "$SOURCE_MODE" = "serial" ]; then
        report INFO "$M_BRG_SERIAL"
        echo
        return
    fi
    local scope="system"
    if systemctl --user is-active --quiet xemonitor-bridge; then
        scope="user"
    elif systemctl is-active --quiet xemonitor-bridge; then
        scope="system"
    elif systemctl --user cat xemonitor-bridge >/dev/null 2>&1; then
        scope="user"
    fi
    echo "--- $(printf "$M_BRG_HDR" "$scope") ---"
    if [ "$scope" = "user" ]; then
        if systemctl --user is-active --quiet xemonitor-bridge; then
            report OK "$M_BRG_USER_ON"
        else
            report ERRO "$M_BRG_USER_OFF"
            report INFO "$M_BRG_FIX_USER"
            echo
            return
        fi
    elif systemctl cat xemonitor-bridge >/dev/null 2>&1; then
        if systemctl is-active --quiet xemonitor-bridge; then
            report OK "$M_BRG_SYS_ON"
        else
            report ERRO "$M_BRG_SYS_OFF"
            report INFO "$M_BRG_FIX_SYS"
            echo
            return
        fi
    else
        report ERRO "$M_BRG_NO_UNIT"
        echo
        return
    fi
    local pid
    if [ "$scope" = "user" ]; then
        pid="$(systemctl --user show -p MainPID --value xemonitor-bridge)"
    else
        pid="$(systemctl show -p MainPID --value xemonitor-bridge)"
    fi
    if [ "$pid" = "0" ] || [ ! -d "/proc/$pid" ]; then
        report ERRO "$(printf "$M_BRG_PID_BAD" "$pid")"
        return
    fi
    report OK "$(printf "$M_BRG_PID_OK" "$pid")"
    if grep -q "$BIN/bridge" /proc/"$pid"/cmdline 2>/dev/null || grep -q "xemonitor-bridge" /proc/"$pid"/cmdline 2>/dev/null; then
        report OK "$M_BRG_PROC_OK"
    else
        report AVISO "$(printf "$M_BRG_PROC_NO" "$pid" "$(tr '\0' ' ' < /proc/"$pid"/cmdline 2>/dev/null)")"
    fi
    echo
}

check_port() {
    if [ "$SOURCE_MODE" = "serial" ]; then return; fi
    echo "--- $(printf "$M_PORT_HDR" "$PORT") ---"
    if ! ss -tln 2>/dev/null | grep -q ":$PORT"; then
        report ERRO "$(printf "$M_PORT_DOWN" "$PORT")"
        report INFO "$M_PORT_FIX"
        echo
        return
    fi
    report OK "$(printf "$M_PORT_UP" "$PORT")"
    local pid bridge_pid
    pid="$(ss -tlnp 2>/dev/null | grep ":$PORT" | sed -E 's/.*pid=([0-9]+).*/\1/' | head -1)"
    bridge_pid="$(systemctl show -p MainPID --value xemonitor-bridge 2>/dev/null)"
    if [ -n "$pid" ] && [ "$pid" != "0" ] && [ -d "/proc/$pid" ]; then
        if grep -q "$BIN/bridge" "/proc/$pid/cmdline" 2>/dev/null || grep -q "xemonitor-bridge" "/proc/$pid/cmdline" 2>/dev/null; then
            report OK "$(printf "$M_PORT_OWNER" "$pid")"
        else
            report ERRO "$(printf "$M_PORT_BUSY" "$PORT" "$pid")"
            report INFO "$(printf "$M_PORT_BUSY_FIX" "$pid")"
        fi
    elif [ -n "$bridge_pid" ] && [ "$bridge_pid" != "0" ]; then
        report OK "$(printf "$M_PORT_SG_WRAP" "$bridge_pid")"
    else
        report ERRO "$(printf "$M_PORT_ORPHAN" "$PORT")"
        report INFO "$(printf "$M_PORT_IDENT" "$PORT")"
    fi
    echo
}

check_client() {
    echo "--- cliente (xemonitor --tcp) ---"
    local pids n
    pids="$(pgrep -x xemonitor 2>/dev/null)"
    n="$(printf '%s\n' "$pids" | grep -c . 2>/dev/null || echo 0)"
    if [ -z "$pids" ]; then
        report OFF "$M_CLI_STOP"
        echo
        return
    fi
    if [ "$n" -gt 1 ]; then
        report AVISO "$(printf "$M_CLI_MULTI" "$n" "$pids")"
        report INFO "$M_CLI_MULTI_FIX"
    else
        report OK "$(printf "$M_CLI_ONE" "$pids")"
    fi
    if ss -tn 2>/dev/null | grep ESTAB | grep -q ":${PORT}"; then
        report OK "$(printf "$M_CLI_ESTAB" "$PORT")"
    else
        report AVISO "$(printf "$M_CLI_NO_ESTAB" "$PORT")"
    fi
    echo
}

check_gui() {
    echo "--- xemonitor-gui ---"
    local n
    n="$(pgrep -x xemonitor-gui 2>/dev/null | wc -l)"
    if [ "$n" -eq 0 ]; then
        report OFF "$M_GUI_STOP"
    elif [ "$n" -eq 1 ]; then
        report OK "$M_GUI_ONE"
    else
        report AVISO "$(printf "$M_GUI_MULTI" "$n")"
        report INFO "$M_GUI_MULTI_FIX"
    fi
    echo
}

# ------------------------------- injetor (coerente com o runtime) -----------
# Injetor do cliente em execução: `--inject NAME` na cmdline; senão uinput.
client_injector() {
    local pid tok next=0
    pid="$(pgrep -x xemonitor 2>/dev/null | head -n1)"
    if [ -z "$pid" ] || [ ! -r "/proc/$pid/cmdline" ]; then
        printf 'uinput\n'; return
    fi
    while IFS= read -r tok; do
        if [ "$next" = "1" ]; then printf '%s\n' "$tok"; return; fi
        [ "$tok" = "--inject" ] && next=1
    done < <(tr '\0' '\n' < "/proc/$pid/cmdline" 2>/dev/null)
    printf 'uinput\n'
}

session_type() {
    local t="${XDG_SESSION_TYPE:-}"
    if [ -z "$t" ] && command -v loginctl >/dev/null 2>&1 && [ -n "${XDG_SESSION_ID:-}" ]; then
        t="$(loginctl show-session "$XDG_SESSION_ID" -p Type --value 2>/dev/null)"
    fi
    case "$t" in
        wayland) printf 'wayland\n' ;;
        x11)     printf 'x11\n' ;;
        *)       printf 'unknown\n' ;;
    esac
}

# ydotool como injetor efetivo (ou fallback necessário): aí o daemon importa.
check_ydotool_daemon() {
    if systemctl is-active --quiet ydotool 2>/dev/null || systemctl --user is-active --quiet ydotool 2>/dev/null; then
        report OK "$M_INJ_YD_SVC_ON"
    else
        report AVISO "$M_INJ_YD_SVC_OFF"
    fi
    if ss -x 2>/dev/null | grep -q ydotool_socket; then
        report OK "$M_INJ_YD_SOCK_ON"
    else
        report AVISO "$M_INJ_YD_SOCK_OFF"
    fi
}

check_injector() {
    echo "--- $M_INJ_HDR ---"
    local inj sess fb
    inj="$(client_injector)"
    sess="$(session_type)"
    case "$sess" in
        wayland) fb="ydotool" ;;
        x11)     fb="xdotool" ;;
        *)       fb="ydotool/xdotool" ;;
    esac
    report INFO "$(printf "$M_INJ_MODE" "$inj" "$sess")"

    case "$inj" in
        uinput)
            local usable=0
            if [ -e /dev/uinput ]; then
                if [ -w /dev/uinput ]; then
                    report OK "$M_INJ_UINPUT_OK"
                    usable=1
                else
                    report AVISO "$(printf "$M_INJ_UINPUT_RO" "$fb")"
                fi
            else
                report AVISO "$(printf "$M_INJ_UINPUT_MISSING" "$fb")"
            fi
            # Fallback da sessão: só vira erro se o uinput NÃO estiver utilizável.
            case "$sess" in
                wayland) check_fb ydotool "$usable" "wayland" ;;
                x11)     check_fb xdotool "$usable" "x11" ;;
                *)       check_fb ydotool "$usable" "wayland"
                         check_fb xdotool "$usable" "x11" ;;
            esac
            ;;
        ydotool|xdotool)
            if command -v "$inj" >/dev/null 2>&1; then
                report OK "$(printf "$M_INJ_DIRECT_OK" "$inj")"
                [ "$inj" = "ydotool" ] && check_ydotool_daemon
            else
                report ERRO "$(printf "$M_INJ_DIRECT_NO" "$inj")"
            fi
            ;;
        none)
            report OK "$M_INJ_NONE"
            ;;
        *)
            report INFO "$(printf "$M_INJ_UNKNOWN" "$inj")"
            ;;
    esac
    echo
}

# check_fb <tool> <uinput_usable 0|1> <sessão do fallback>
check_fb() {
    local tool="$1" usable="$2" label="$3"
    if command -v "$tool" >/dev/null 2>&1; then
        report INFO "$(printf "$M_INJ_FB_OK" "$tool" "$label")"
        if [ "$tool" = "ydotool" ] && [ "$usable" = "0" ]; then
            check_ydotool_daemon
        fi
        return
    fi
    if [ "$usable" = "1" ]; then
        report INFO "$(printf "$M_INJ_FB_OPTIONAL" "$tool" "$label")"
    else
        report ERRO "$(printf "$M_INJ_FB_NEEDED" "$tool" "$label" "$tool")"
    fi
}

check_driver_kernel() {
    echo "--- Driver & kernel (CH340 / DTR-RTS) ---"
    if [ ! -e "$SERIAL" ]; then
        report AVISO "$(printf "$M_DRV_SKIP" "$SERIAL")"
        echo
        return
    fi
    local driver=""
    if command -v udevadm >/dev/null 2>&1; then
        # Propriedade da tty; alguns distros expõem ID_USB_DRIVER em vez de DRIVER.
        driver="$(udevadm info -n "$SERIAL" -q property 2>/dev/null \
            | sed -n 's/^DRIVER=//p; s/^ID_USB_DRIVER=//p' | head -1)"
    fi
    if [ -z "$driver" ]; then
        # by-id/* aponta para o tty real (ex.: ../../ttyUSB0): resolve antes
        # do sysfs, senão o link /sys/class/tty/<by-id> não existe.
        local ttyname
        ttyname="$(basename "$(readlink -f "$SERIAL" 2>/dev/null)" 2>/dev/null)"
        [ -n "$ttyname" ] || ttyname="$(basename "$SERIAL")"
        if [ -L "/sys/class/tty/${ttyname}/device/driver" ]; then
            driver="$(basename "$(readlink "/sys/class/tty/${ttyname}/device/driver" 2>/dev/null)" 2>/dev/null)"
        fi
    fi
    if [ -n "$driver" ]; then
        report OK "$(printf "$M_DRV_ACTIVE" "$driver")"
        case "$driver" in
            ch341*) report OK "$M_DRV_CH341" ;;
            cdc_acm)
                report ERRO "$M_DRV_CDC"
                report INFO "$M_DRV_CDC_FIX" ;;
            *)
                report AVISO "$(printf "$M_DRV_UNKNOWN" "$driver")" ;;
        esac
    else
        report AVISO "$M_DRV_NONE"
    fi
    if command -v lsmod >/dev/null 2>&1; then
        if lsmod 2>/dev/null | grep -q "^ch341"; then
            report OK "$M_DRV_MOD_ON"
        else
            report AVISO "$M_DRV_MOD_OFF"
        fi
    fi
    if command -v modinfo >/dev/null 2>&1; then
        local modinfo_path
        modinfo_path="$(modinfo -F filename ch341 2>/dev/null | head -1)"
        if [ -n "$modinfo_path" ]; then
            report OK "$(printf "$M_DRV_MODINFO" "$modinfo_path")"
        else
            report AVISO "$M_DRV_MODINFO_OFF"
        fi
    fi
    report INFO "$(printf "$M_DRV_KERNEL" "$(uname -sr)")"
    if command -v dmesg >/dev/null 2>&1; then
        local dmesg_out
        dmesg_out="$(dmesg 2>/dev/null | grep -iE 'ch341|usbserial' | tail -3)"
        if [ -n "$dmesg_out" ]; then
            report INFO "$M_DRV_DMESG"
            printf '%s\n' "$dmesg_out" | sed 's/^/         /'
        fi
    fi
    echo
}

check_log() {
    echo "--- $(printf "$M_LOG_HDR" "$(date +%Y-%m-%d)") ---"
    if [ ! -f "$LOG" ]; then
        report AVISO "$(printf "$M_LOG_NONE" "$LOG")"
        echo
        return
    fi
    local last
    last="$(grep -E "\[scan\]" "$LOG" 2>/dev/null | tail -1)"
    if [ -n "$last" ]; then
        report OK "$(printf "$M_LOG_LAST" "$last")"
        report INFO "$(printf "$M_LOG_MTIME" "$(stat -c '%y' "$LOG" | cut -d. -f1)")"
    else
        report AVISO "$M_LOG_NOSCAN"
    fi
    echo
}

do_check() {
    echo "========================================"
    echo " $M_CHK_TITLE ($(date '+%F %T'), lang=$LANG_SEL)"
    echo "========================================"
    echo
    check_device
    check_groups
    check_bridge
    check_port
    check_client
    check_gui
    check_injector
    check_driver_kernel
    check_log
    if [ "$FAIL" -eq 0 ]; then
        echo "========================================"
        echo " $M_CHK_OK"
        echo "========================================"
    else
        echo "========================================"
        echo " $M_CHK_FAIL"
        echo "========================================"
    fi
}

do_fix() {
    echo "========================================"
    echo " $M_FIX_TITLE"
    echo "========================================"
    echo
    pkill -TERM -x xemonitor-gui 2>/dev/null
    pkill -TERM -x xemonitor 2>/dev/null
    sleep 1
    pkill -KILL -x xemonitor-gui 2>/dev/null
    pkill -KILL -x xemonitor 2>/dev/null
    echo "$M_FIX_KILLED"
    echo
    echo "$M_FIX_RESTART"
    pkexec systemctl restart xemonitor-bridge
    printf "$M_FIX_WAIT" "$PORT"
    local i
    for i in $(seq 1 30); do
        if ss -tln 2>/dev/null | grep -q ":$PORT"; then
            echo " ok"
            break
        fi
        [ "$i" = 30 ] && { echo; report ERRO "$(printf "$M_FIX_PORT_OFF" "$PORT")"; }
        sleep 1
    done
    echo
    echo "$M_FIX_POST"
    do_check
    echo
    echo "$M_FIX_HINT"
}

do_test_serial() {
    echo "========================================"
    echo " $M_TS_TITLE"
    echo "========================================"
    echo
    if [ ! -e "$SERIAL" ]; then
        report ERRO "$(printf "$M_TS_MISSING" "$SERIAL")"
        exit 1
    fi
    printf "$M_TS_STOP" "$SERIAL"; echo
    pkexec systemctl stop xemonitor-bridge
    printf "$M_TS_READ" "$SERIAL"; echo
    echo "------------------------------------------------------------"
    output="$(timeout 8 cat "$SERIAL" 2>&1 || true)"
    echo "------------------------------------------------------------"
    pkexec systemctl start xemonitor-bridge
    if [ -n "$output" ]; then
        echo "$M_TS_BYTES"
        printf '%s\n' "$output" | sed 's/^/     /'
        report OK "$M_TS_OK"
    else
        report ERRO "$M_TS_EMPTY"
        report INFO "$M_TS_REPLUG"
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --check) MODE="check"; shift ;;
        --fix) MODE="fix"; shift ;;
        --test-serial) MODE="test-serial"; shift ;;
        --lang)
            if [ $# -lt 2 ] || ! lang_valid "$2"; then
                echo "[erro] --lang exige us ou pt_br." >&2
                usage
                exit 1
            fi
            LANG_SEL="$2"; shift 2 ;;
        --help|-h) usage; exit 0 ;;
        *) usage; exit 1 ;;
    esac
done

# Recarrega mensagens se --lang mudou o idioma após a resolução inicial.
set_messages

case "$MODE" in
    check) do_check ;;
    fix) do_fix ;;
    test-serial) do_test_serial ;;
esac

exit "$FAIL"
