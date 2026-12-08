#!/usr/bin/env bash
# XeMonitor — ponto de entrada único no Linux.
# O autostart lê a configuração persistida; flags da linha de comando têm precedência.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# O dir só é elegível se contiver AMBOS os binários; um dir com cliente mas
# sem bridge geraria unit com ExecStart inexistente (loop 203/EXEC).
bin_dir_complete() { [ -x "$1/xemonitor" ] && [ -x "$1/xemonitor-bridge" ]; }
if [ -n "${XEMONITOR_BIN_DIR:-}" ]; then
    BIN_DIR="$XEMONITOR_BIN_DIR"
elif bin_dir_complete "$SCRIPT_DIR"; then
    BIN_DIR="$SCRIPT_DIR"
elif bin_dir_complete "$SCRIPT_DIR/zig-out/bin"; then
    BIN_DIR="$SCRIPT_DIR/zig-out/bin"
else
    BIN_DIR=/usr/local/bin
fi
CFG_DIR="${XEMONITOR_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/xemonitor}"
CONF="$CFG_DIR/xemonitor-gui.conf"
USER_UNIT_DIR="${XEMONITOR_USER_UNIT_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user}"
UNIT_NAME="${XEMONITOR_UNIT_NAME:-xemonitor-bridge}"
TCP_HOST="${XEMONITOR_TCP_HOST:-127.0.0.1}"
PORT="${XEMONITOR_TCP_PORT:-9000}"
HTTP_PORT="${XEMONITOR_HTTP_PORT:-9001}"

SOURCE_MODE="tcp"
SYSTEM_MODE=0
SYSTEM_RECONFIGURE=0
SERVER_MODE="systemd-user"
DETECTED_DEVICE="/dev/ttyUSB0"
DEVICE_EXPLICIT=0
AUTO_ENABLE=1
FAKE_SCAN=""
RUN_GUI=1
RUN_CLIENT=1
BRIDGE_ONLY=0
INJECTOR=""
REPAIR=0
FACTORY=0
BAUD=115200
ACTIVE_READER=""
LANG_SEL=""
SET_KEYS=()

# Idioma da UI (us|pt_br): locale do ambiente; mesma regra da GUI/install.
detect_lang() {
    local loc="${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}"
    case "$loc" in
        ""|C|POSIX|posix) printf 'us\n' ;;
        C.UTF-8|C.utf8)    printf 'us\n' ;;
        pt*|PT*)           printf 'pt_br\n' ;;
        *)                 printf 'us\n' ;;
    esac
}

load_conf() {
    [ -f "$CONF" ] || return 0
    while IFS='=' read -r key value; do
        value="${value%$'\r'}"
        case "$key" in
            source_mode) SOURCE_MODE="$value" ;;
            tcp_host) TCP_HOST="$value" ;;
            serial_device) DETECTED_DEVICE="$value"; DEVICE_EXPLICIT=1 ;;
            server_mode) SERVER_MODE="$value" ;;
            tcp_port) PORT="$value" ;;
            http_port) HTTP_PORT="$value" ;;
            baud) BAUD="$value" ;;
            reader) ACTIVE_READER="$value" ;;
            lang) LANG_SEL="$value" ;;
            auto_enable) [ "$value" = "false" ] && AUTO_ENABLE=0 ;;
            fake_scan_ms) FAKE_SCAN="$value" ;;
        esac
    done < "$CONF"
}

mkdir -p "$CFG_DIR"
load_conf
# Sem lang= na conf: detectar do locale (pt* → pt_br; resto → us).
case "$LANG_SEL" in us|pt_br) ;; *) LANG_SEL="$(detect_lang)" ;; esac
[ "$SERVER_MODE" = "systemd-system" ] && SYSTEM_MODE=1

usage() {
    cat <<EOF
Uso: $0 [opções]

  --source tcp|serial  Seleciona bridge/TCP ou serial direta (persistido).
  --system             Usa a unit systemd de sistema (persistido).
  --user               Usa a unit systemd de usuário (persistido; default).
  --external           Não gerencia bridge; conecta ao TCP configurado.
  --device PATH        Dispositivo serial (persistido).
  --fake-scan MS       Bridge simulado, sem abrir a serial física (persistido).
  --no-fake-scan       Volta a usar o scanner físico.
  --no-enable          Não habilita a unit para novas sessões/boot (persistido).
  --enable             Reativa a unit para novas sessões/boot (persistido).
  --bridge-only        Sobe e valida apenas o bridge; útil para testes.
  --no-gui             Executa o cliente em foreground, sem GUI.
  --inject NAME        Injetor do modo --no-gui: uinput, ydotool, xdotool, none.
  --replace            Reinicia o bridge antes de abrir a GUI (default).
  --help               Mostra esta ajuda.

Variáveis de isolamento para testes: XEMONITOR_BIN_DIR, XEMONITOR_CONFIG_DIR,
XEMONITOR_USER_UNIT_DIR, XEMONITOR_UNIT_NAME, XEMONITOR_TCP_PORT e
XEMONITOR_HTTP_PORT.
EOF
}

# Pré-scan: extrai `--set k=v [k=v...]` (pares consecutivos) do argv — o
# parser normal não pode vê-los (o shift do loop engoliria o --flag seguinte).
SET_KEYS=()
PRE=()
while [ $# -gt 0 ]; do
    if [ "$1" = "--set" ]; then
        shift
        while [ $# -gt 0 ]; do
            case "$1" in -*) break ;; esac
            SET_KEYS+=("$1")
            shift
        done
    else
        PRE+=("$1")
        shift
    fi
done
set -- "${PRE[@]}"

while [ $# -gt 0 ]; do
    case "$1" in
        --source)
            [ $# -ge 2 ] || { echo "[ERRO] --source exige tcp ou serial" >&2; exit 2; }
            SOURCE_MODE="$2"; shift ;;
        --system) SYSTEM_MODE=1; SYSTEM_RECONFIGURE=1; SERVER_MODE="systemd-system" ;;
        --user) SYSTEM_MODE=0; SERVER_MODE="systemd-user" ;;
        --external) SYSTEM_MODE=0; SERVER_MODE="external" ;;
        --device)
            [ $# -ge 2 ] || { echo "[ERRO] --device exige um caminho" >&2; exit 2; }
            DETECTED_DEVICE="$2"; DEVICE_EXPLICIT=1; SYSTEM_RECONFIGURE=1; shift ;;
        --fake-scan)
            [ $# -ge 2 ] || { echo "[ERRO] --fake-scan exige intervalo em ms" >&2; exit 2; }
            FAKE_SCAN="$2"; SYSTEM_RECONFIGURE=1; shift ;;
        --no-fake-scan) FAKE_SCAN=""; SYSTEM_RECONFIGURE=1 ;;
        --no-enable) AUTO_ENABLE=0; SYSTEM_RECONFIGURE=1 ;;
        --enable) AUTO_ENABLE=1; SYSTEM_RECONFIGURE=1 ;;
        --bridge-only) RUN_GUI=0; RUN_CLIENT=0; BRIDGE_ONLY=1 ;;
        --no-gui) RUN_GUI=0 ;;
        --inject)
            [ $# -ge 2 ] || { echo "[ERRO] --inject exige um nome" >&2; exit 2; }
            INJECTOR="$2"; shift ;;
        --replace) SYSTEM_RECONFIGURE=1 ;;
        --repair) REPAIR=1 ;;
        --factory) FACTORY=1 ;;
        --user-bridge)
            echo "[ERRO] --user-bridge foi removido: use o modo systemd com --fake-scan para testes." >&2
            exit 2 ;;
        --help|-h) usage; exit 0 ;;
        *) echo "[ERRO] Opção desconhecida: $1" >&2; exit 2 ;;
    esac
    shift
done

case "$SOURCE_MODE" in tcp|serial) ;; *) echo "[ERRO] source_mode inválido: $SOURCE_MODE" >&2; exit 2 ;; esac
case "$SERVER_MODE" in systemd-user|systemd-system|external) ;; *) echo "[ERRO] server_mode inválido: $SERVER_MODE" >&2; exit 2 ;; esac
case "$INJECTOR" in ""|uinput|ydotool|xdotool|none) ;; *) echo "[ERRO] injetor inválido: $INJECTOR" >&2; exit 2 ;; esac
if [ "$SOURCE_MODE" = "serial" ] && [ -n "$FAKE_SCAN" ]; then
    echo "[ERRO] --fake-scan pertence ao modo TCP; para serial direta use um PTY." >&2
    exit 2
fi

# Serializa starts concorrentes, sem manter o lock no GUI/cliente após exec.
exec 9>"$CFG_DIR/.start.lock"
if command -v flock >/dev/null 2>&1; then flock -x 9; fi

set_conf_key() {
    # update-or-append (sed so-replace falha silenciosamente em chave nova)
    local key="$1" val="$2"
    if grep -q "^${key}=" "$CONF" 2>/dev/null; then
        sed -i "s|^${key}=.*|${key}=${val}|" "$CONF"
    else
        printf '%s=%s\n' "$key" "$val" >> "$CONF"
    fi
}

save_config() {
    cat > "$CONF" <<EOF
tcp_host=$TCP_HOST
tcp_port=$PORT
http_port=$HTTP_PORT
server_mode=$SERVER_MODE
baud=$BAUD
reader=$ACTIVE_READER
lang=$LANG_SEL
source_mode=$SOURCE_MODE
serial_device=$DETECTED_DEVICE
bridge_path=$BIN_DIR/xemonitor-bridge
client_path=$BIN_DIR/xemonitor
log_path=$CFG_DIR/xemonitor.log
auto_start=true
auto_enable=$([ "$AUTO_ENABLE" = "1" ] && echo true || echo false)
fake_scan_ms=$FAKE_SCAN
tray_enabled=true
EOF
}

detect_ch340_device() {
    local d tty
    for d in /dev/serial/by-id/usb-1a86*; do
        if [ -e "$d" ]; then echo "$d"; return 0; fi
    done
    for tty in /dev/ttyUSB*; do
        if [ -e "$tty" ] && udevadm info -a -n "$tty" 2>/dev/null | grep -q "1a86"; then
            echo "$tty"; return 0
        fi
    done
    if [ -e /dev/ttyUSB0 ]; then echo /dev/ttyUSB0; return 0; fi
    return 1
}

test_dtr_rts() {
    command -v python3 >/dev/null 2>&1 || return 0
    [ -e "$1" ] || return 0
    python3 -c "
import os, fcntl, struct, time
fd=os.open('$1', os.O_RDWR|os.O_NOCTTY|os.O_NONBLOCK)
try:
    fcntl.ioctl(fd, 0x5416, struct.pack('I', 0x002|0x004))
    time.sleep(0.2)
finally:
    os.close(fd)
" 2>/dev/null || echo "[AVISO] Não foi possível confirmar DTR/RTS em $1."
}

serial_group() {
    local group effective account
    effective="$(id -nG)"
    account="$(id -nG "$(id -un)")"
    for group in uucp dialout; do
        if printf '%s\n' "$effective" | tr ' ' '\n' | grep -qx "$group"; then
            echo "$group"; return 0
        fi
    done
    for group in uucp dialout; do
        if printf '%s\n' "$account" | tr ' ' '\n' | grep -qx "$group"; then
            echo "$group"; return 0
        fi
    done
    # Sem grupo: degrada sem wrapper. A regra udev do instalador (MODE=0666)
    # garante o acesso ao device; o sg/SupplementaryGroups só é necessário
    # quando a distribuição não aplica MODE=0666.
    echo "[AVISO] $(id -un) não pertence a uucp/dialout; seguindo sem grupo serial (depende da regra udev 0666)." >&2
    return 0
}

systemd_quote() {
    local value="${1//\\/\\\\}"
    value="${value//\"/\\\"}"
    printf '"%s"' "$value"
}

bridge_exec_line() {
    local serial_group_name="$1" arg quoted line=""
    shift
    local -a args=("$@")
    if [ -n "$serial_group_name" ]; then
        local cmd sg_path
        printf -v cmd '%q ' "${args[@]}"
        sg_path="$(command -v sg || true)"
        [ -n "$sg_path" ] || { echo "[ERRO] 'sg' é necessário até o próximo login aplicar o grupo serial." >&2; return 1; }
        printf -v quoted '%s' "$(systemd_quote "$cmd")"
        line="$sg_path $(systemd_quote "$serial_group_name") -c $quoted"
    else
        for arg in "${args[@]}"; do
            quoted="$(systemd_quote "$arg")"
            line+="$quoted "
        done
    fi
    printf '%s' "$line"
}

stop_conflicting_system_unit() {
    # Units de teste isoladas nunca tocam no serviço real.
    [ "$UNIT_NAME" = "xemonitor-bridge" ] || return 0
    # Nunca chama sudo no caminho user a menos que exista algo habilitado/ativo.
    if systemctl is-active --quiet xemonitor-bridge 2>/dev/null || systemctl is-enabled --quiet xemonitor-bridge 2>/dev/null; then
        sudo -n systemctl disable --now xemonitor-bridge 2>/dev/null || true
    fi
    if systemctl is-active --quiet xemonitor-bridge 2>/dev/null; then
        echo "[ERRO] A unit de sistema continua ativa e disputaria a serial/porta." >&2
        echo "       Rode: sudo systemctl disable --now xemonitor-bridge" >&2
        return 1
    fi
}

start_user_bridge() {
    stop_conflicting_system_unit
    mkdir -p "$USER_UNIT_DIR"
    local group="" exec_line
    if [ -z "$FAKE_SCAN" ]; then
        group="$(serial_group)"
        if id -nG | tr ' ' '\n' | grep -qx "$group"; then group=""; fi
    fi
    local -a args=("$BIN_DIR/xemonitor-bridge" --http --http-port "$HTTP_PORT" --tcp-port "$PORT" --device "$DETECTED_DEVICE" --baud "$BAUD")
    [ -n "$FAKE_SCAN" ] && args+=(--fake-scan "$FAKE_SCAN")
    exec_line="$(bridge_exec_line "$group" "${args[@]}")"
    cat > "$USER_UNIT_DIR/$UNIT_NAME.service" <<UNIT
[Unit]
Description=XeMonitor serial-to-TCP bridge [user]
After=network-online.target

[Service]
Type=simple
ExecStart=$exec_line
Restart=always
RestartSec=3

[Install]
WantedBy=default.target
UNIT
    systemctl --user daemon-reload
    if [ "$AUTO_ENABLE" = "1" ]; then
        systemctl --user enable "$UNIT_NAME" >/dev/null
    else
        systemctl --user disable "$UNIT_NAME" >/dev/null 2>&1 || true
    fi
    systemctl --user restart "$UNIT_NAME"
}

start_system_bridge() {
    # Após reboot a unit já está ativa: o login só precisa abrir o cliente/GUI,
    # sem renovar sudo nem reiniciar um bridge saudável.
    if [ "$SYSTEM_RECONFIGURE" = "0" ] && systemctl is-active --quiet xemonitor-bridge 2>/dev/null; then
        systemctl --user disable --now "$UNIT_NAME" 2>/dev/null || true
        return 0
    fi
    if ! sudo -n true 2>/dev/null; then
        echo "[ERRO] --system exige sudo -n. Rode 'sudo -v' no terminal primeiro." >&2
        exit 1
    fi
    systemctl --user disable --now "$UNIT_NAME" 2>/dev/null || true
    sudo mkdir -p /etc/xemonitor
    printf 'DEVICE=%s\n' "$DETECTED_DEVICE" | sudo tee /etc/xemonitor/device >/dev/null
    local -a args=("$BIN_DIR/xemonitor-bridge" --http --http-port "$HTTP_PORT" --tcp-port "$PORT" --device "$DETECTED_DEVICE" --baud "$BAUD")
    [ -n "$FAKE_SCAN" ] && args+=(--fake-scan "$FAKE_SCAN")
    local cmd
    cmd="$(bridge_exec_line "" "${args[@]}")"
    sudo tee /etc/systemd/system/xemonitor-bridge.service >/dev/null <<UNIT
[Unit]
Description=XeMonitor serial-to-TCP bridge
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=$cmd
Restart=always
RestartSec=3

[Install]
WantedBy=multi-user.target
UNIT
    sudo systemctl daemon-reload
    if [ "$AUTO_ENABLE" = "1" ]; then
        sudo systemctl enable xemonitor-bridge >/dev/null
    else
        sudo systemctl disable xemonitor-bridge >/dev/null 2>&1 || true
    fi
    sudo systemctl restart xemonitor-bridge
}

wait_for_bridge() {
    command -v python3 >/dev/null 2>&1 || { echo "[ERRO] python3 é necessário para validar o bridge." >&2; return 1; }
    local _
    for _ in $(seq 1 30); do
        if python3 -c "import socket,urllib.request; s=socket.create_connection(('127.0.0.1',$PORT),1); s.close(); urllib.request.urlopen('http://127.0.0.1:$HTTP_PORT/health',timeout=1).read()" 2>/dev/null; then
            echo "[OK] Bridge TCP $PORT e HTTP $HTTP_PORT prontos."
            return 0
        fi
        sleep 1
    done
    echo "[ERRO] Bridge não ficou pronto; verifique journalctl --user -u $UNIT_NAME." >&2
    return 1
}
# ---- --set: valida e grava chaves da conf (dono: entrypoint; anti-drift #37).
# Não aplica por si: o chamador segue com um start normal (--bridge-only) que
# reconcilia a unit e reinicia o bridge.
if [ "${#SET_KEYS[@]}" -gt 0 ]; then
    for pair in "${SET_KEYS[@]}"; do
        key="${pair%%=*}"; val="${pair#*=}"
        case "$key" in
            tcp_port|http_port)
                echo "$val" | grep -qE '^[0-9]+$' && [ "$val" -ge 1 ] && [ "$val" -le 65535 ] \
                    || { echo "[ERRO] $key inválida: '$val'" >&2; exit 2; }
                if [ "$key" = "tcp_port" ]; then set_conf_key tcp_port "$val"; PORT="$val"
                else set_conf_key http_port "$val"; HTTP_PORT="$val"; fi ;;
            serial_device)
                case "$val" in /dev/*) ;; *) echo "[ERRO] device deve ser caminho /dev/*: '$val'" >&2; exit 2 ;; esac
                set_conf_key serial_device "$val"; DETECTED_DEVICE="$val"; DEVICE_EXPLICIT=1 ;;
            baud)
                echo "$val" | grep -qE '^[0-9]+$' && [ "$val" -ge 50 ] && [ "$val" -le 4000000 ] \
                    || { echo "[ERRO] baud inválido: '$val'" >&2; exit 2; }
                set_conf_key baud "$val"; BAUD="$val" ;;
            reader)
                set_conf_key reader "$val"; ACTIVE_READER="$val" ;;
            lang)
                echo "$val" | grep -qE '^[a-z_]{2,10}$' \
                    || { echo "[ERRO] lang inválida: '$val'" >&2; exit 2; }
                set_conf_key lang "$val"; LANG_SEL="$val" ;;
            *) echo "[ERRO] --set: chave não suportada: '$key'" >&2; exit 2 ;;
        esac
    done
    echo "[OK] conf atualizada: ${SET_KEYS[*]}"
fi

# ---- --repair: restaura (LKG por padrão; --factory força o golden de
# instalação), sobe e valida; LKG promovido só no sucesso. Não toca na GUI
# chamadora (o monitor dela re-spawna o cliente sozinho).
if [ "$REPAIR" = "1" ]; then
    echo "[repair] parando cliente + bridge..."
    pkill -x xemonitor 2>/dev/null || true
    systemctl --user stop "$UNIT_NAME" 2>/dev/null || true
    PREV_LANG="$LANG_SEL"
    GOLDEN="${XEMONITOR_GOLDEN_CONF:-/etc/xemonitor/golden.conf}"
    LKG="${XEMONITOR_LKG_CONF:-$CFG_DIR/last-good.conf}"
    if [ "$FACTORY" = "1" ] || [ ! -r "$LKG" ]; then
        if [ -r "$GOLDEN" ]; then
            cp "$GOLDEN" "$CONF"
            echo "[repair] conf restaurada de $GOLDEN (fábrica)"
        else
            echo "[repair] golden ausente ($GOLDEN); aplicando defaults seguros na conf atual"
            sed -i 's/^tcp_port=.*/tcp_port=9000/; s/^http_port=.*/http_port=9001/; s/^server_mode=.*/server_mode=systemd-user/; s/^source_mode=.*/source_mode=tcp/; s/^auto_enable=.*/auto_enable=true/' "$CONF"
        fi
    else
        cp "$LKG" "$CONF"
        echo "[repair] conf restaurada do LKG ($LKG)"
    fi
    SOURCE_MODE="tcp"; SYSTEM_MODE=0; SERVER_MODE="systemd-user"
    DEVICE_EXPLICIT=0; AUTO_ENABLE=1; FAKE_SCAN=""
    # O idioma escolhido pelo usuário sobrevive ao reparo (LKG/golden podem não tê-lo).
    load_conf
    if [ "$FACTORY" != "1" ] && [ -n "$PREV_LANG" ]; then
        LANG_SEL="$PREV_LANG"
        set_conf_key lang "$LANG_SEL"
    fi
    case "$LANG_SEL" in us|pt_br) ;; *) LANG_SEL="$(detect_lang)" ;; esac
    [ "$SERVER_MODE" = "systemd-system" ] && SYSTEM_MODE=1
    if [ ! -e "$DETECTED_DEVICE" ]; then
        DETECTED_DEVICE="$(detect_ch340_device || echo /dev/ttyUSB0)"
        sed -i "s|^serial_device=.*|serial_device=$DETECTED_DEVICE|" "$CONF"
        echo "[repair] device do golden ausente; re-detectado: $DETECTED_DEVICE"
    fi
    [ -n "$FAKE_SCAN" ] || test_dtr_rts "$DETECTED_DEVICE"
    if [ "$SYSTEM_MODE" = "1" ]; then start_system_bridge; else start_user_bridge; fi
    save_config
    if wait_for_bridge; then
        cp -f "$CONF" "${XEMONITOR_LKG_CONF:-$CFG_DIR/last-good.conf}"
        echo "[OK] reparo completo (LKG promovido)"
        exit 0
    fi
    echo "[ERRO] reparo falhou na validação; LKG NÃO alterado" >&2
    exit 1
fi

if [ "$SOURCE_MODE" = "tcp" ] && [ -z "$FAKE_SCAN" ] && [ "$DEVICE_EXPLICIT" = "0" ]; then
    DETECTED_DEVICE="$(detect_ch340_device || echo /dev/ttyUSB0)"
fi
if [ "$SOURCE_MODE" = "serial" ] && [ "$DEVICE_EXPLICIT" = "0" ]; then
    DETECTED_DEVICE="$(detect_ch340_device || echo "$DETECTED_DEVICE")"
fi
[ -z "$FAKE_SCAN" ] && test_dtr_rts "$DETECTED_DEVICE"

if [ "$SOURCE_MODE" = "serial" ]; then
    stop_conflicting_system_unit
    systemctl --user disable --now "$UNIT_NAME" 2>/dev/null || true
elif [ "$SERVER_MODE" = "external" ]; then
    : # Bridge externo nunca é iniciado, parado ou desabilitado pelo entrypoint.
elif [ "$SYSTEM_MODE" = "1" ]; then
    start_system_bridge
else
    start_user_bridge
fi
save_config

if [ "$SOURCE_MODE" = "tcp" ] && [ "$SERVER_MODE" != "external" ]; then
    wait_for_bridge
    # Start validado → promove a conf atual a "last known good" (alvo do
    # --repair). Só chega aqui se o health TCP+HTTP passou.
    cp -f "$CONF" "${XEMONITOR_LKG_CONF:-$CFG_DIR/last-good.conf}" 2>/dev/null || true
fi

if [ "$BRIDGE_ONLY" = "1" ]; then
    exec 9>&-
    exit 0
fi

CLIENT_ARGS=()
if [ "$SOURCE_MODE" = "serial" ]; then
    CLIENT_ARGS=(--port "$DETECTED_DEVICE")
else
    CLIENT_ARGS=(--tcp "$TCP_HOST:$PORT")
fi
[ -n "$INJECTOR" ] && CLIENT_ARGS+=(--inject "$INJECTOR")

exec 9>&-

if [ "$RUN_GUI" = "1" ] && [ ! -x "$BIN_DIR/xemonitor-gui" ]; then
    echo "[AVISO] xemonitor-gui não encontrado em $BIN_DIR; seguindo sem GUI." >&2
    RUN_GUI=0
fi

if [ "$RUN_GUI" = "1" ]; then
    exec "$BIN_DIR/xemonitor-gui" --replace --bridge-ready
elif [ "$RUN_CLIENT" = "1" ]; then
    exec "$BIN_DIR/xemonitor" "${CLIENT_ARGS[@]}"
fi
