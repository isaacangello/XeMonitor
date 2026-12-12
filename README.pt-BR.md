# XeMonitor &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp; [🇺🇸 English](README.md)

> **Leitor de código de barras → teclado virtual.** Transforma qualquer leitor de código de barras USB-Serial (ex.: Honeywell Granit 1900) em um teclado (keyboard wedge) no Windows e Linux.

Aplicação em **Rust** que lê códigos de barras de um scanner (ex.: Honeywell 1900 / Granit) e injeta o conteúdo recebido como teclado no sistema operacional — virando um "teclado virtual" utilizável em qualquer programa.

*Palavras-chave: software leitor de código de barras, Honeywell 1900, Honeywell Granit, leitor USB serial, CH340, adaptador USB serial, keyboard wedge, escanear para teclado.*

## Hardware suportado

Funciona com qualquer dispositivo que emita texto por **porta serial/COM** (padrão `115200 8N1`, configurável) com fim de linha `\r`/`\n`:

- **Honeywell Granit 1900 / 1980 / 1990** (via adaptador USB-Serial CH340) — o hardware de referência
- **Honeywell Xenon 1900 / 1902 / 1950**, modelos seriais **Voyager / Orbit / Solaris**
- Qualquer **leitor de código de barras USB-Serial** com adaptador CH340, CP210x ou FTDI
- **Leitores RFID / crachá, leitores OBD** e outros dispositivos seriais que emitem linhas de texto

Se o seu leitor aparecer como **porta serial/COM** (não como teclado USB-HID), o XeMonitor consegue ler. Leitores USB-HID já funcionam como teclado nativo e não precisam de software.

## Fluxo de funcionamento

### Windows (fluxo ativo — driver CH340 quebrado)

O driver CH340 no Windows está corrompido (erro 31 / AccessDenied), então o acesso à serial é feito via **bridge TCP no WSL2** (distro padrão **Alpine**/OpenRC; Arch/systemd mantido como fallback):

```
Scanner USB-Serial (CH340) → WSL2 (Alpine) lê /dev/ttyUSB0 → bridge TCP :9000
        → xemonitor-gui.exe (app principal: janela + bandeja)
            → xemonitor.exe --tcp 127.0.0.1:9000 → SendInput (Win32 nativo) → Enter
```

O `xemonitor-gui.exe` é o **app principal no Windows**: lê
`%APPDATA%\xemonitor\xemonitor-gui.conf` (`server_mode=wsl`, `auto_start=true`) e
inicia o bridge (via `bridge_ctl.bat`) + o cliente automaticamente.

### Linux

O bridge pode rodar localmente e o `xemonitor` injeta via **teclado virtual nativo `/dev/uinput`** (padrão, sem ferramentas extras), com fallback para `ydotool` (Wayland) ou `xdotool` (X11) quando indisponível (`--inject uinput|ydotool|xdotool`).

## Características

- **Leitura serial** (`--port`, `-p`, porta direta) em `115200 8N1` sem handshake, com auto-detecção de scanners Honeywell/Xenon.
- **Modo TCP** (`--tcp HOST:PORT`) para ler de uma rede (ex.: bridge no WSL2) — reconecta a cada 2s.
- **Modo stdin** (`--stdin`) para pipe de outras fontes.
- **Injeção de teclado**:
  - Windows: `SendInput` nativo (Win32) com `KEYEVENTF_UNICODE` — sem PowerShell/clipboard.
  - Linux: teclado virtual nativo `/dev/uinput` (padrão) — sem precisar de ydotool/xdotool;
    fallback automático para `ydotool` (Wayland) / `xdotool` (X11), override com `--inject`.
- Envia `Enter` (`VK_RETURN`) logo após o texto injetado.
- Reconexão automática em caso de desconexão (serial ou TCP).
- **Pasta central de config/log**: `~/.config/xemonitor` (Linux) / `%APPDATA%\xemonitor`
  (Windows) — **logs datados** `xemonitor-YYYY-MM-DD.log` (um arquivo novo por dia,
  verificado a cada escrita), pids e `xemonitor-gui.conf` moram todos lá
  (override `XEMONITOR_CONFIG_DIR`; fallback para o diretório atual).
- **GUI** (`xemonitor-gui`, GTK4 + bandeja ksni): janela + bandeja + controle do
  bridge/cliente, histórico dos scans do dia com **Copiar / Exportar / Zerar**
  (só os códigos, sem timestamp), presets de leitores, reparo/fábrica, idioma
  selecionável (Português/Inglês, extras como `langs/<id>.ini`). **App principal
  no Windows** (modo `wsl` via `bridge_ctl.bat`); no Linux o ícone vem do
  `.desktop`/hicolor (app_id) e a bandeja usa StatusNotifierItem via D-Bus.
  Config `xemonitor-gui.conf` na pasta central, `auto_start` no login.

## Instalação

### Linux

Instalador oficial (baixa o binário da última GitHub Release e configura tudo — regras udev do CH340 e do uinput, grupos `uucp/dialout/input`, deps de runtime do GUI via apt no Debian/Ubuntu e o serviço do bridge em systemd ou OpenRC):

```bash
curl -LsSf https://raw.githubusercontent.com/isaacangello/XeMonitor/main/install.sh | bash
```

- Instala `xemonitor`, `xemonitor-bridge`, `xemonitor-gui` e o **console de controle
  `run_xemonitor`** (`start|stop|status`) em `/usr/local/bin`.
- Cria as regras udev `99-ch340.rules` (`MODE="0666"`) e `99-xemonitor-uinput.rules`
  (`GROUP="input"`, `MODE="0660"`), além de `/etc/modules-load.d/xemonitor-uinput.conf`
  para o injetor nativo `/dev/uinput` funcionar direto.
- Adiciona o usuário aos grupos `uucp`, `dialout` e `input`.
- **Padrão (v1.5.0+) — bridge como unit systemd de USUÁRIO**
  (`~/.config/systemd/user/xemonitor-bridge.service`, via `sg`, **sem sudo em
  runtime**): com `loginctl enable-linger` o bridge sobe no BOOT (antes do login)
  e a GUI entra pelo autostart XDG no login (`server_mode=systemd-user`,
  `auto_start=true`). Controle manual: `run_xemonitor start|stop|status`.
  `--system` instala o serviço de SISTEMA (root; boot headless); OpenRC
  (Alpine WSL) e sessões headless continuam no serviço de sistema.
- Instala o `.desktop` do app, o autostart XDG (GUI inicia no login) e um
  `~/.config/xemonitor/xemonitor-gui.conf` padrão (`auto_start=true`).
- Também instala a unit systemd de usuário opcional
  (`/etc/systemd/user/xemonitor-gui.service`) para quem preferir ao autostart:
  `systemctl --user enable xemonitor-gui.service`.
- Requer `sudo` (ou rodar como root).

**Distros suportadas**: o GUI do release (`xemonitor-gui`) é compilado no Ubuntu 22.04
(glibc 2.35) e roda em **Ubuntu 22.04+ / Debian 12+** e derivados; o bridge também
é empacotado como **musl estático** no miniroot do Alpine (WSL). O instalador
detecta apt no Debian/Ubuntu e instala as deps de runtime do GUI
(`libdbus-1-3`, `libsystemd0`).

**Desinstalar** (mantém a config e os logs) — o `install.sh` instala um comando
no sistema (sem precisar baixar pelo CDN):

```bash
xemonitor-uninstall           # remove binarios, servicos, regras udev, desktop/autostart e icone
xemonitor-uninstall --purge   # remove tambem ~/.config/xemonitor (config, logs e pids)
```

(Alternativa de desenvolvedor/repo: `./uninstall.sh`.)

Alternativa local (desenvolvedor): `cargo build --release` → `target/release/xemonitor-gui`
(ver `run_xemonitor.sh`).

### Windows

> **Pré-requisitos (máquina nova, antes do MSI):** rode
> `packaging\windows\install_prerequisites.ps1` (elevado; `-NoElevate` só
> verifica). Ele instala **winget**, **WSL2** e **usbipd-win** — o MSI apenas
> *verifica* essas dependências (`PreflightChecks`) e aborta se faltarem;
> importar a distro `Alpine` a partir do miniroot é papel do próprio
> instalador. Ver [docs/windows-installer.md](docs/windows-installer.md).

1. Compile o cliente com o toolchain MSVC nativo:
   `cargo build --release -p xemonitor --target x86_64-pc-windows-msvc`
   (gera `target\x86_64-pc-windows-msvc\release\xemonitor.exe`; a GUI é distribuída
   separadamente — GTK4 no Windows ainda é fase 2b do roadmap).
2. Prepare o WSL2 (**Alpine**/OpenRC padrão; Arch/systemd fallback) com o bridge:
   `setup_usb.bat` (attach CH340 via usbipd) + `scripts/install_bridge_service.sh`
   (detecta init e instala o serviço).
3. Rode `run_bridge.bat` (USB attach → serviço do bridge → `xemonitor.exe`),
   ou apenas `xemonitor.exe --tcp 127.0.0.1:9000`.

**Fluxo Windows (transição)**: `packaging/windows/install_windows.bat` instala tudo
(WSL2, usbipd, Alpine, bridge, binários em `%ProgramFiles%\XeMonitor`, config do
GUI, tarefas agendadas) e inicia o fluxo. Guia em
[docs/windows-installer.md](docs/windows-installer.md). O instalador oficial será
um **MSI WiX v5 com custom actions em C#** (sem nenhum `.cmd`) — plano e critérios
de aceite em [docs/windows-installer-wix-plan.md](docs/windows-installer-wix-plan.md).

> **O nome da distro WSL é fixo: `Alpine`.** O MSI importa o miniroot com **esse
> nome**, e o `usbipd attach --wsl` só attacha na distro **padrão** (o usbipd 5.x
> não tem `--distribution`) — por isso o nome não pode ser trocado. Attach por
> hardware id (`--hardware-id 1a86:7523`), nunca por GUID persistido. Ver
> [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md) #41.

## Compilar

Todo o runtime é **Rust** (workspace em `crates/`; `xemonitor-core` concentra o
código compartilhado: paths, logger datado, serial crua via termios + DTR/RTS e
detecção de idioma). O `make` apenas embrulha o Cargo:

```bash
make                    # cargo build --release — cliente + bridge + GUI
make rust               # o mesmo (cargo build --release)
make gui                # só a GUI (precisa dos pacotes de desenvolvimento do GTK4)
make bridge             # só o bridge
make test               # cargo test + integração entrypoint/serial/stdio
make test-rust          # testes unitários + integração contra os binários Rust
make test-integration   # serial direta via PTY + systemd-user/TCP isolado
make test-vm            # VM Debian descartável: user/system + 2 reboots reais
make install            # compila + instala em /usr/local/bin (sudo só na cópia)
make install-gui        # só a GUI: compila + instala
make install-bridge     # só o bridge: compila + instala
make uninstall          # remove os binários de /usr/local/bin
make clean              # apaga target/
```

Ou direto com Cargo:

```bash
cargo build --release                              # os três binários (Linux/glibc)
cargo build --release -p xemonitor --target x86_64-pc-windows-msvc   # cliente Windows
cargo build --release --target x86_64-unknown-linux-musl -p xemonitor-bridge  # musl estático (miniroot Alpine/WSL)
```

### Dependências

- **Rust** estável (o CI instala o stable via rustup; targets extra conforme a
  necessidade: `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-musl`).
- A serial é **termios** nativo (em `xemonitor-core`) — não precisa de
  `libserialport` (o build Zig antigo exigia).
- **Pacotes de desenvolvimento do GTK 4** + **`libdbus-1-dev`** (Linux, GUI +
  bandeja/SNI) — o CI instala via apt; necessários para compilar a GUI.
- Injetores de runtime (Linux): nenhum por padrão (`/dev/uinput` nativo);
  `ydotool` (Wayland) / `xdotool` (X11) apenas como fallback.

## Uso

```
xemonitor [--port <PORT>]
xemonitor [-p <PORT>]
xemonitor <PORT>
xemonitor --winapi      (API serial nativa Win32 no Windows)
xemonitor --tcp <HOST:PORT>  (lê de TCP em vez de serial)
xemonitor --stdin           (lê de stdin)
xemonitor --tray            (ícone de bandeja; desligado por padrão)
xemonitor --kill            (encerra uma instância em execução)
xemonitor --inject <uinput|ydotool|xdotool>  (injetor de teclado no Linux; padrão uinput)
```

Exemplos:

```bash
xemonitor --port COM4                    # serial no Windows
xemonitor --winapi                       # API serial nativa Win32
xemonitor --tcp 127.0.0.1:9000           # lê de TCP (bridge no WSL)
xemonitor-bridge --stdio | xemonitor --stdin   # modo pipe, sem TCP (WSL)
```

### Bridge

```
xemonitor-bridge                              # servidor TCP raw (porta padrão 9000)
xemonitor-bridge --http [--http-port 9001]    # + HTTP/SSE (:9001, /stream, /latest, /health)
xemonitor-bridge --device /dev/ttyUSB0 --baud 115200
xemonitor-bridge --stdio                      # frames no stdout, logs no stderr (sem listeners)
xemonitor-bridge --fake-scan 400              # scans simulados, nunca abre a serial
xemonitor-bridge -h                           # ajuda
```

O modo TCP aceita múltiplas conexões (o `xemonitor` reconecta a cada 2s). DTR+RTS
são acionados na serial (obrigatórios para o Honeywell 1900 em modo serial).

### Seleção de porta (ordem)

1. Argumento CLI (`--port`/direto).
2. Variável de ambiente `XEMONITOR_PORT`.
3. Detecção automática (scanners Honeywell/Xenon).
4. Padrão: `COM1` (Windows) ou `/dev/ttyUSB0` (Linux).

Baud rate configurável via `XEMONITOR_BAUD` (padrão: `115200`), serial `8N1` sem handshake.

### Testes de integração sem hardware

```bash
make test-integration  # serial direta via PTY + systemd-user/TCP isolado
make test-vm           # VM Debian descartável: user/system + 2 reboots reais
```

### Runtime (100% Rust desde a v0.8.17)

O Zig foi totalmente substituído por Rust (v0.8.17): mesma CLI, mesmo protocolo,
mesma saída de log — com handlers de conexão `poll()` sem vazamento, histórico via
SSE e a GUI em GTK4. Diagnóstico do host bilíngue:
`xemonitor-diagnose --check [--lang us|pt_br] --fix --test-serial`.

O entrypoint persiste a fonte e o modo do serviço. Use
`run_xemonitor start --source serial --device /dev/ttyUSB0` para serial direta,
`--source tcp --user|--system|--external` para TCP e `--no-enable`/`--enable`
para controlar a persistência no boot.

## Release / versionamento

- **Versionamento**: SemVer `v0.<recurso>.<correção>` — recurso novo aumenta o número do meio (`v0.1.0 → v0.2.0`); correção aumenta o último (`v0.2.0 → v0.2.1`).
- Tags `v*` disparam o workflow `.github/workflows/release.yml`, que compila o release Rust
  (cliente + bridge + GUI no ubuntu-22.04; cliente Windows com MSVC) e publica
  `xemonitor-linux-x86_64.tar.gz` + `xemonitor-windows-x86_64.zip` na GitHub Release.
- A GUI precisa de glibc (compilada no Ubuntu 22.04); o bridge também é empacotado como
  **musl estático** (`x86_64-unknown-linux-musl`) dentro do miniroot Alpine para o WSL.
- Releases: https://github.com/isaacangello/XeMonitor/releases

## Estrutura do projeto

```
Cargo.toml            → workspace Rust (cliente + bridge + GUI + core)
crates/xemonitor-core/ → compartilhado: paths, logger datado, serial crua (termios + DTR/RTS), detecção de idioma
crates/xemonitor/      → cliente: modos serial/TCP/stdin + injeção uinput (Linux) / SendInput (Windows)
crates/xemonitor-bridge/ → bridge: TCP raw :9000 + HTTP/SSE (:9001) + --stdio + fake-scan + index.html
crates/xemonitor-gui/   → GUI (GTK4 + bandeja ksni): tema dark-amber, i18n, histórico com copiar/exportar/zerar,
                          presets de leitores, reparo/fábrica, portas, ícone via app_id
VERSION               → fonte única da versão (build.rs injeta em todos os binários)
Makefile              → wrappers do cargo: all/rust/gui/bridge/test/install/uninstall/clean
install.sh            → instalador Linux (curl | bash; padrão unit systemd de usuário + linger)
uninstall.sh          → fonte do desinstalador Linux; empacotado no release como
                         /usr/local/bin/xemonitor-uninstall (--purge remove config+logs)
assets/xemonitor.desktop → desktop entry (ícone da janela/menu, Wayland)
assets/xemonitor.ico   → ícone do app (metadados do exe + embutido na GUI)
diagnose_xemonitor.sh → diagnóstico/auto-recuperação do host Linux, bilíngue (--check, --fix, --test-serial)
.github/workflows/release.yml → CI/CD: tags v* → build-linux + build-windows (Rust) → GitHub Release
run_xemonitor         → (Linux) console de controle: run_xemonitor start|stop|status (instalado)
run_xemonitor.sh      → (Linux) serial direta ou TCP (user/system/external) + GUI + --repair
stop_xemonitor.sh     → (Linux) mata GUI + cliente + para o bridge
status_xemonitor.sh   → (Linux) status serviço/GUI/cliente/serial + pasta de config
xemonitor-autostart   → (Linux) entrada de autostart usada pelo .desktop
run_bridge.bat        → USB attach + bridge (Alpine/Arch) + xemonitor + Bloco de Notas
stop_bridge.bat       → encerra bridge + xemonitor
status_bridge.bat     → status do serviço bridge + xemonitor
setup_usb.bat         → attach CH340 ao WSL via usbipd (auto-eleva)
setup_wsl.sh          → setup udev + módulos usbip + wsl.conf (detecta Alpine/Arch)
scripts/bridge_ctl.bat → controla o serviço do bridge no WSL (Alpine/OpenRC + Arch/systemd)
scripts/install_bridge_service.sh → instala o serviço do bridge (detecta init: systemd/OpenRC)
scripts/build_miniroot_rust.sh → compila o miniroot Alpine com o bridge Rust musl estático (Docker)
scripts/install_autostart.bat     → tarefas agendadas (USB/bridge/GUI)
scripts/uninstall_autostart.bat   → remove tarefas agendadas
systemd/xemonitor-bridge.service  → unit systemd do bridge (sistema)
systemd/xemonitor-gui.service     → unit systemd de usuário opcional do GUI
openrc/xemonitor-bridge            → init script OpenRC do bridge (padrão no Alpine WSL)
packaging/windows/                → fluxo de transição: install_windows.bat + start_*.cmd + miniroot versionado
docs/windows-installer.md → guia do instalador de transição
docs/windows-installer-wix-plan.md → MSI WiX v5 planejado (custom actions C#, sem .cmd)
TODO.md / AGENTS.md / CHANGELOG.md → plano / contexto / changelog
```

## Logs esperados

Ao escanear, o log **datado** mostra (Linux `~/.config/xemonitor/xemonitor-YYYY-MM-DD.log`,
Windows `%APPDATA%\xemonitor\xemonitor-YYYY-MM-DD.log`; um arquivo novo é criado na
virada do dia — verificado a cada escrita):

- `[scan] '7898121840147'` — conteúdo lido (completo, sem bytes soltos).
- `[info] injected '...'` — sucesso do `SendInput`.
- `[info] enter sent` — `Enter` enviado.

## Troubleshooting

### Porta serial não encontrada
O programa tenta reconectar a cada 2s. Especifique a porta: `xemonitor --port COM3` ou `export XEMONITOR_PORT=COM3`.

### Driver CH340 quebrado no Windows (erro 31 / AccessDenied)
Use o fluxo via bridge TCP no WSL2 (`run_bridge.bat`). Diagnóstico do driver: reinstalar/diagnosticar o CH340.

### UIPI bloqueando injeção no Windows
`SendInput` funciona Médio→Médio; retorna 0 se o alvo for de integridade maior. Rode o `xemonitor` e o editor alvo **não elevados**.

### Sem injeção no Linux
- O injetor padrão usa `/dev/uinput` — confira se o device existe e se seu usuário está no
  grupo `input` (regra `MODE="0660"` ou `usermod -aG input $USER`, depois relogin).
- Se o uinput falhar, há fallback automático para `ydotool` (Wayland) / `xdotool` (X11);
  force um deles com `--inject <uinput|ydotool|xdotool>`; para testes sem digitar,
  use `--inject none`.
- Wayland: confirme o socket `/run/user/.../.ydotool_socket` quando usar ydotool.
- O texto é digitado onde está o foco — o log `injected` não garante foco no editor.

### Bridge não abre `/dev/ttyUSB0`
Grupo novo (`uucp`) vale após novo login — use `sg uucp -c '...'` na sessão atual, ou deixe o serviço systemd rodar (root abre a serial). A regra udev `MODE="0666"` também libera para qualquer usuário.

## Roadmap

- [x] Teclado virtual no Windows (`SendInput`, validado com **scan físico real** no v0.5.0) e Linux (`uinput`/`ydotool`/`xdotool`, validado).
- [x] Instalador Linux + workflow de Release (v0.1.0; tags v0.1.0–v0.5.0 publicadas).
- [x] Fluxo Windows (wizard, `packaging/windows/`) validado de ponta a ponta no v0.5.1 (UAC real, GUI em janela, feedback do scanner USB-Serial) — Inno Setup removido na v0.8.17; **MSI WiX v5 planejado** (docs/windows-installer-wix-plan.md).
- [x] Migrar bridge do WSL de Arch/systemd → **Alpine/OpenRC** (v0.5.0; binário musl estático roda em ambos).
- [x] Scan físico no Windows revalidado (v0.5.0, 2026-08-15) — causa raiz: bridge não acionava DTR/RTS; corrigido (bridge Rust, `crates/xemonitor-bridge`).
