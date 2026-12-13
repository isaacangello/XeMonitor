# Changelog

## [0.8.24] - 2026-12-13

Janela "Leitores" reorganizada: card único "Preset" + cards de TCP/HTTP e Idioma.
- Card "Preset" (único): título + combo de presets no topo, depois o grid com
  Nome, Device, Baud, DTR/RTS, Enter, Modo de conexão (wsl|direct) e Porta
  (auto|COMx), e no rodapé os botões Inserir / Salvar / Aplicar / Restaurar.
- Removido o card separado "Modo de Conexão" (o preset carrega server_mode/port).
- Card "Conexão TCP/HTTP" separado, com botão de aplicar portas.
- Card "Idioma" separado (idioma + botão aplicar).
- Bridge `0.8.24.049` (identidade nova; código do bridge inalterado desde 046).
- Miniroot `alpine-bridge-0.8.24.049-x86_64.tar.gz` gerado sem Docker
  (patch do binário musl no rootfs existente, validado com `wsl --import`).

## [0.8.23] - 2026-12-12

Presets completos com server_mode/port embutidos, CRUD de presets na GUI.
- `Preset` struct ganha `server_mode` (`wsl`|`direct`) + `port` (`auto`|`COMx`)
  + `serial_device` — cada preset carrega TODA a config do leitor.
- GUI: remove radio "Modo de conexão" separado; preset decide tudo.
  Combo de presets popula server_mode/port/device/baud/DTR/RTS/Enter.
  Botão "Aplicar" aplica preset completo + RestartClient.
  CRUD: Inserir/Salvar/Aplicar/Restaurar funcionam com campos completos.
- MSI `WriteConf`: cria 2 presets completos na 1ª instalação:
  `usb-ch340` (wsl/auto/ttyUSB0/DTR=true) + `native-com1` (direct/COM1/COM1/DTR=false).
  Upgrade preserva `readers.conf` (não sobrescreve presets do usuário).
- Bridge `0.8.23.048` (código inalterado desde 046).

## [0.8.22] - 2026-12-12

Seletor de modo serial no instalador MSI (Single MSI com detecção
automática): USB Serial (CH340/WSL) ↔ Serial Nativa (COM1..N).
- Nova CA `DetectSerialHardware` enumera portas COM físicas (WMI/Registry)
  e detecta CH340 (`1a86:7523` via usbipd/SetupAPI).
- Dialog de escolha no instalador (instalação limpa); upgrade preserva
  modo atual lendo `xemonitor-gui.conf`.
- CAs condicionais: `ImportWSLDistro`, `AttachUsbNow`, `ScheduleUsbAttach`
  só rodam no modo USB.
- `WriteConf` grava `server_mode=wsl` + `port=auto` (USB) ou
  `server_mode=direct` + `port=COMx` (nativo).
- Cria `readers.conf` com 2 presets na primeira instalação:
  `usb-ch340` (CH340/WSL) e `native-com1` (Serial Nativa).
- Bridge versionado `0.8.22.047` (código inalterado desde 046).

## [0.8.21] - 2026-12-12

Release estável do instalador Windows MSI (WiX v5) validada em ciclo
completo: instalação interativa do zero (import da distro Alpine no
WSL, tarefas de logon, attach USB), `-Phase Pre` 9/9, reboot com
`-Phase Post` 10/10 e scan físico injetando. Inclui o fix da tarefa USB
`Limited` (a instalação interativa falhava com `E_ACCESSDENIED` —
KNOWN_ISSUES #43) e o padrão de branches `main` estável / `develop`
(AGENTS.md). Artefatos: MSI Windows, zip do cliente Windows e tarball
Linux (CI).

## [Unreleased]

### Added

- **Script de pré-requisitos** (`packaging/windows/install_prerequisites.ps1`)
  — o MSI só verifica WSL/usbipd e aborta se faltarem; este script
  prepara a máquina antes: instala winget (App Installer via
  `aka.ms/getwinget`, fallback Loja), WSL2 (`wsl --install
  --no-distribution`, com sinalização de reboot pendente) e usbipd-win
  (via winget + serviço Automatic). Idempotente, auto-elevado, com modo
  `-NoElevate` de somente verificação; códigos de saída 0/1/2.
- **Copiar / Exportar / Zerar scans** (GUI + bandeja) — as duas primeiras
  ações entregam **só os códigos, um por linha, sem timestamp**: Copiar joga
  o segmento atual na área de transferência; Exportar abre um seletor com
  checkboxes dos arquivos encontrados em `~/.config/xemonitor` (cada dia e
  seus `.N` arquivados) e depois o diálogo de salvamento
  (`xemonitor-<data>.txt`); com arquivos de dias diferentes o código leva o
  prefixo da data. Zerar arquiva o arquivo do dia como
  `xemonitor-scans-<data>.N.log` (próximo N livre, nada é descartado),
  inicia um arquivo vazio e limpa o histórico na tela — sempre com
  confirmação simples. Helpers e numeração vivem em
  `xemonitor-core::paths` (`list_scans_files`, `next_archive_index`,
  `scan_codes_from_text`), com testes.
- **Instalador Windows MSI (WiX v5) completo, sem nenhum `.cmd/.bat/.ps1`**
  — custom actions como exe auxiliar .NET 4.8 impersonadas (import do
  miniroot Alpine 0.8.20.045 no WSL, attach USB, tarefas de logon, conf),
  GUI GTK4 + runtime (60 DLLs) em `{app}`, desinstalação simétrica
  preservando distro/dados. Deploy padrão Windows vira **modo direto**:
  a GUI lança `wsl.exe -- bridge --stdio --http` + cliente `--stdin`
  (a sessão-pipe ancora a VM — KNOWN_ISSUES #42) e **nenhum terminal em
  branco** abre (filhos console com `CREATE_NO_WINDOW`). Bridge ganha
  `--stdio --http` (mesma leitura serial p/ pipe e HTTP/SSE) e watchdog
  de stdout no modo stdio. Protocolo de reboot:
  `docs/restart-test-protocol.md`.

### Fixed

- **Histórico/backup não repete mais o último scan** (KNOWN_ISSUES #40) —
  o `/stream` do bridge nasce no `current_seq()` e usa `read_since`:
  assinante SSE recebe só scans novos, sem replay no (re)connect. A GUI
  tinha read-timeout de 30s que gerava reconnect em stream idle e cada
  reconexão reenviava o último código para o backup do dia (~32s de
  intervalo, sem ninguém escaneando). Agora: heartbeat `: ping` a cada
  15s, reconexão só em erro real/2 timeouts, e teste de regressão
  `sse_subscribe_does_not_replay_last_scan`. Scans repetidos continuam
  registrados (cada leitura física conta).
- **Instalador MSI: tarefas não disparavam no logon** (KNOWN_ISSUES #43)
  — `Triggers.Create(1)` é TimeTrigger (logon = 9); somado a
  `AllowSameVersionUpgrades` ausente (produtos side-by-side acumulados)
  e `RemoveAll` disparando em maintenance/reinstall. Corrigidos e
  provados na matriz install → maintenance → major upgrade.
- **Clean-room final do instalador** (KNOWN_ISSUES #43, addendum
  2026-12-12) — desinstalar tudo → reboot negativo → install manual →
  reboot expôs: tarefa `XeMonitor-USB-Attach` ausente após install manual
  (CAs com `NOT Installed` puladas em maintenance + erro engolido) e
  attach `Result=1` no boot a frio (corrida com o aquecimento da Alpine).
  Correções: CAs Import/Attach/Schedule idempotentes com `NOT REMOVE`;
  agendamento com `Return="check"` + assert pós-registro; tarefa USB com
  duas ações sequenciais (warm-up `wsl -d Alpine -- true` + attach por
  hardware-id); GUI espera `/dev/ttyUSB0` na distro antes do bridge;
  `verify_after_reboot.ps1` checa o tty (Pre/Post); `ARPPRODUCTICON` para
  o ícone no ARP. Provado: `-Phase Post` PASS 10/10 em boot a frio (USB
  Result=0, tty ok, bridge único) + scan físico pós-boot injetado.
- **Instalação interativa falhava com `E_ACCESSDENIED`** (KNOWN_ISSUES
  #43, addendum 2026-12-12) — a tarefa USB era registrada com
  `RunLevel=Highest` por CA impersonada; no duplo clique o token não
  está elevado e o registro falhava (`0x80070005`), abortando o install.
  Os testes anteriores mascaravam o bug lançando o MSI elevado. Tarefa
  USB agora `Limited` (o attach funciona não elevado) e exceção completa
  nos catches de agendamento.

### Added

- **Idioma da UI detectado automaticamente** — `lang` só continua explícito
  quando o usuário escolhe: sem `lang=`, o locale do ambiente decide
  (`LC_ALL > LC_MESSAGES > LANG`), com `pt*` → `pt_br` e **todo o resto
  (inclusive `C`) → `us`** (inglês passa a ser o padrão). Fonte única
  `xemonitor-core::lang` (testada); aplicada na GUI, em `run_xemonitor.sh`,
  no instalador Linux (que agora grava `lang=` na conf e preserva escolhas
  anteriores em reinstalações) e no futuro instalador WiX
  (`CultureInfo.CurrentUICulture`; GUI Windows nativa usaria
  `GetUserDefaultUILanguage`).
- `diagnose_xemonitor.sh` **bilíngue** — catálogo EN/PT completo (incluindo
  `--help`, `--fix` e `--test-serial`); `lang=` da conf precede o locale;
  overrides `--lang us|pt_br` e `XEMONITOR_LANG`.

### Fixed

- `xemonitor-diagnose --check` agora é coerente com o runtime: identifica o
  injetor real do cliente (default `uinput`; `--inject` na cmdline faz o
  modo direto) e só checa `ydotool` em sessão Wayland / `xdotool` em X11.
  `ydotool`/`xdotool` são **fallbacks** do uinput — instalados ou não, com
  uinput utilizável viraram `INFO` (não mais avisos espúrios em máquinas
  onde o caminho principal funciona).
- A checagem de driver do diagnose funciona com o device por symlink
  (`/dev/serial/by-id/...`): resolve para o tty real antes do sysfs e aceita
  a propriedade `ID_USB_DRIVER` (além de `DRIVER`), reconhecendo `ch341*`.

### Added

- **Migração para Rust (fase 1)** — workspace Cargo (`crates/`) com
  `xemonitor-core` (paths, logger datado, serial termios+DTR/RTS), cliente
  `xemonitor` (serial/TCP/stdin + uinput/ydotool/xdotool) e `xemonitor-bridge`
  (TCP raw + HTTP/SSE + fake scan), paridade de CLI/protocolo/logs com os
  binários Zig; dependência única `libc`. `make rust` / `make test-rust`.
- Entrypoint Linux único com serial direta ou TCP, seleção `user/system/external`
  e persistência de device/autostart; `--inject none` e scans simulados para
  testes sem hardware.
- Testes de integração com PTY/systemd e VM Debian com reboot real nos modos
  systemd-user e systemd-system.
- **GUI em GTK4 (fase 1 do port)** — `crates/xemonitor-gui` (gtk4-rs) substitui
  o GUI SDL3+dvui (instável; decisão do usuário: Qt ou GTK, escolhido GTK4).
  Scaffold: janela com status do bridge (TCP+/health) e versão; painéis de
  config/histórico/bandeja nas fases seguintes.
- **Bridge `--stdio` (caminho sem TCP)** — sem listeners: frames cru no
  stdout (flush por linha), logs no stderr; sai limpo no EPIPE. Consumidor
  natural `xemonitor --stdin` (ex. deploy Windows/WSL:
  `wsl.exe -d Alpine -- bridge --stdio | xemonitor --stdin`). Base para o
  stdio virar método padrão no deploy Windows (decisão 2026-12-05), com o
  TCP permanecendo opção do instalador. Teste: `tests/test_stdio.sh`.

### Fixed

- `status_xemonitor.sh` detecta divergência de porta entre a conf e o bridge
  em execução (classe KNOWN_ISSUES #37 — a causa da "instabilidade de TCP"
  era drift de configuração, não rede).

### Added

- **Boot à prova de falhas (R1)** — `loginctl enable-linger` na instalação
  (bridge user unit sobe no boot sem login); GUI via XDG autostart ao login.
- **Reparo de 1 clique (R2)** — `run_xemonitor.sh --repair [--factory]`:
  para cliente+bridge, restaura a conf (**LKG** = last known good, promovido
  automaticamente a cada start validado; `--factory` restaura
  `/etc/xemonitor/golden.conf` gravado pelo instalador), re-detecta o device
  se o do golden sumiu, test DTR/RTS antes do bridge, sobe e valida TCP+HTTP.
  Botões **Reparar (LKG)** e **Restaurar fábrica** na GUI.
- **Presets de leitores (R4)** — `~/.config/xemonitor/readers.conf` (dono: GUI,
  INI editável direto) com seções por leitor (device/baud/DTR-RTS/Enter);
  janela filha **Leitores** (combobox + campos + Inserir/Salvar); conf ganha
  `baud`/`reader` (unit recebe `--baud`); **portas configuráveis** (TCP/HTTP)
  pela mesma janela; escrita da conf SEMPRE via `run_xemonitor.sh --set`
  (dono: entrypoint — anti-drift #37).
- **GUI tema dark-amber (R5)** — aparência adaptada do PVZ2 Gardendless
  (Tauri/Rust, desktop/src/settings.css) via GtkCssProvider, com acentos
  trocados para a família **dourada do ícone** (#f4c65d/#d8942f em fundo
  #131007/#0a0805): cards radius 16px, botão primário âmbar, status
  lime/gold/danger.
- **i18n no GUI (R6)** — textos us/pt_br via `lang=` da conf (porta das
  tabelas do src/i18n.zig).
- **Ícone do app (R7)** — assets/xemonitor.ico embutido no binário e
  instalado em hicolor 256x256 na primeira execução (janela + desktop).
- **Bandeja (systray)** — SNI via ksni (ícone `xemonitor` + menu
  Mostrar/Reparar/Sair); fechar a janela esconde para a bandeja.
- **Seletor de idioma + idiomas extensíveis (R6)** — card Idioma na janela
  Leitores (`--set lang=` via entrypoint, reinicia a GUI); novos idiomas:
  criar `~/.config/xemonitor/langs/<id>.ini` com `# name: <Nome>` + chaves
  (faltantes caem no fallback embutido pt_br/us).
- **RUNTIME 100% RUST (v0.8.17)** — código Zig eliminado do repositório
  (`src/*.zig`, `build.zig`, `build.zig.zon`, `src/bridge.py`, scripts de
  miniroot dependentes de Zig); cliente + bridge + GUI instalados a partir
  de `target/release` (Makefile/release.yml reescritos para Cargo). O
  miniroot WSL continua com o tarball commitado até o port musl do bridge.
- **Fix: vazamento de fd/thread no bridge (EMFILE)** — conexões ociosas
  nunca escreviam, então o handler nunca percebia o fechamento do peer
  (o probe de status da GUI gerava 1800 conexões/hora → 1024 fds →
  `accept error` em ~35min). Agora `poll()` detecta POLLHUP/EOF no TCP,
  no SSE e hangup do tty no reader serial (reopen no re-enumerate
  ttyUSB0→ttyUSB1). `--set` usa update-**ou**-append (`set_conf_key`) —
  chave nova na conf não falha mais em silêncio. (KNOWN_ISSUES #39)

### Fixed

- Serial direta abre sem bloqueio, aplica DTR/RTS e não perde bytes alternados.
- Autostart, GUI, desktop e units respeitam a configuração persistida, sem
  reiniciar o bridge duas vezes nem misturar units user/system.
- Seleção correta de `uucp/dialout`, `sg` apenas quando necessário, readiness
  TCP/HTTP real e cleanup/idempotência do entrypoint, instalador e desinstalador.

## [0.8.15] — 2026-09-10

### Added

- **GUI — histórico em tempo real com backup persistente** — o painel de
  histórico passou a receber os scans **ao vivo via SSE** do bridge (fonte
  primária; o stderr do cliente virou fallback quando o SSE está offline —
  antes cada scan entrava **duplicado**, um por caminho). Cada scan real vira
  **1 linha**, e a GUI **apenda cada leitura** em um arquivo datado
  `xemonitor-scans-YYYY-MM-DD.log` na pasta de config (backup independente do
  bridge/cliente). Abrir a GUI **recarrega o arquivo de hoje** (backfill com
  timestamps originais), então o histórico sobrevive a restart. Janela em
  memória: 200 → **1000** (prune automático). Botão **"Abrir backup"** abre o
  arquivo de scans (xdg-open / cmd start). Mensagens novas en/pt
  (`msg_scans_backup_failed`, `msg_scans_open_ok/failed`).
- **GUI — auto-restart do cliente gerenciado** — se o `xemonitor` (filho)
  morrer, a GUI o reinicia com backoff 2s→5s→10s (reset após 15s estáveis). O
  status do painel mostra `PID  scans  last HH:MM:SS` (ou
  `stopped (exit d)`), e no startup a GUI **mata clientes órfãos** de sessões
  anteriores (`killStaleClient`, Linux).
- **Botões novos no painel**: **Limpar** (limpa a janela de histórico, o
  backup em disco é preservado) e **Abrir arquivo de log** (janela de Log —
  abre o `xemonitor-YYYY-MM-DD.log` de hoje).

### Fixed

- **`bridge.zig` — `open()` travado no DCD detect (hang do CH340)** — o
  `open()` sem `O_NONBLOCK` espera carrier detect (`tty_port_block_til_ready`)
  que o ch341 não afirma com o scanner ocioso; o thread reader ficava parado
  no syscall 2 sem nunca abrir a serial ("não escaneia"). Agora os 3 `open()`
  usam `O_NONBLOCK` e o flag é limpo via `fcntl(F_SETFL, ~O_NONBLOCK)` após o
  `tcsetattr`, voltando o `read()` a usar VMIN/VTIME. (KNOWN_ISSUES #34)
- **keep-alive DTR/RTS removido (perda intermitente de scan)** — reacionar
  DTR/RTS a cada 2s podia derrubar/embaralhar frames; removido (config serial
  115200 8N1 + assert inicial de DTR/RTS é o suficiente). (KNOWN_ISSUES #34)
- **`build.zig.zon` sincronizado** — `.version`/`.bridge_version` estavam
  travados em `0.8.2` desde o 0.8.3; agora seguem `VERSION` (0.8.15).

### Docs

- `docs/KNOWN_ISSUES.md` #34 — diagnóstico "bridge não escaneia": (a) DCD hang
  no `open()`; (b) flood de retransmissão do scanner (Honeywell serial
  re-emite o último código sem ACK do host); causas, fixes e validação do
  CachyOS em 2026-09-10.

## [0.8.14] — 2026-09-10

### Added

- **Wrapper `xemonitor-autostart` — autostart/ícones via entrada padrão** —
  novo script (repo root + `dist/entrypoint/`) que cria `~/.config/xemonitor`
  e executa `run_xemonitor start` com stdout/stderr redirecionados para
  `~/.config/xemonitor/console.log`. O `install.sh` passa a gravar
  `autostart/xemonitor.desktop` e `share/applications/xemonitor.desktop` com
  `Exec=${BIN_DIR}/xemonitor-autostart` (antes chamavam `xemonitor-gui`
  direto, pulando detect_device, teste DTR/RTS, autosuspend, wait da porta e
  rewrite da conf — e ainda subiam o GUI sem stdio válido no login, classe do
  SIGABRT da KNOWN_ISSUES #28). `xemonitor-gui.service` (opcional) aponta para
  o wrapper também.
- **udev rule de autosuspend do CH340** (`99-xemonitor-autosuspend.rules`) —
  no nível do **device USB** (`idVendor=1a86`, `idProduct=7523/55d4/55d3`):
  `ATTR{power/control}="on"` + `ATTR{power/autosuspend_delay_ms}="-1"` +
  `udevadm control --reload-rules && udevadm trigger`. Antes, a desativação
  do autosuspend era só o sysfs write best-effort do `run_xemonitor.sh`
  (root-only → sempre "Permissão negada"): o CH340 suportava autosuspend,
  dormia e o bridge passava a ler **zero bytes** — principal candidata ao
  ciclo "funciona → quebra" após reboot. (KNOWN_ISSUES #31)
- **install.sh — avisos explícitos de contexto** — (1) rodar como root **sem**
  `sudo` (`REAL_USER` vazio) cai silenciosamente em modo `system` sem
  autostart/GUI; (2) instalar via sessão `tty`/SSH desativa o GUI
  (`GUI_AVAILABLE=0`), o installer "sucede" mas nada sobe no login. Agora
  ambos emitem `attention` com instruções. (KNOWN_ISSUES #32)
- **`install.sh` bump 1.5.0 → 1.6.0** — nova regra udev de autosuspend,
  autostart/menu via `xemonitor-autostart`, conf sempre regravada e avisos de
  contexto (ver itens acima).

### Fixed

- **`run_xemonitor.sh` — `pkill` com dois padrões falha em silêncio** — as
  linhas 146/148/306/308 usavam `pkill -TERM -x xemonitor-gui xemonitor`; o
  procps aceita **um único padrão** (confirmado na CachyOS: `pkill: apenas um
  padrão pode ser fornecido`, exit 2; o `|| true` escondia). Com isso o
  `--replace` **não matava nada**. Separado em `pkill -x xemonitor-gui` +
  `pkill -x xemonitor` (formato do `stop_xemonitor.sh`). Hoje atenuado pelo
  `killStaleClient` do GUI (`pkill -9 -x xemonitor`, correto); em versões sem
  isso virava injeção duplicada. (KNOWN_ISSUES #33)
- **install.sh — conf central regravada sempre** — removido o `if
  [ ! -f ...conf ]` que deixava `server_mode`/`bridge_path`/`client_path`
  stale de instalação antiga (ex.: `systemd-system` quando o default virou
  `systemd-user`). Agora `xemonitor-gui.conf` é (re)escrita de forma
  canônica em toda instalação, no modo escolhido pelo instalador.

### Docs

- **KNOWN_ISSUES** — adicionadas #31 (autosuspend CH340 / udev rule), #32
  (autostart pulava a entrada padrão) e #33 (pkill multi-pattern). Incluídos
  na seção a seguir.

## [0.8.13] — 2026-09-10

### Fixed

- **GUI Linux — crash não derruba mais o bridge** — `stopBridge`/`stopClient`
  removidos do `deinit` (chamado em panic/unwind) e movidos para o final de
  `main` (só roda no quit explícito). Antes, um SIGABRT do GUI derrubava o
  bridge junto via `deinit` → `stopBridge`. Agora o bridge sobrevive a crashes
  do GUI. (KNOWN_ISSUES #28)
- **`run_xemonitor.sh` — erro "Permissão negada" suprimido** — `2>/dev/null`
  movido antes do `>` redirect em `disable_usb_autosuspend`. Bash processa
  redirects da esquerda pra direita; o erro aparecia antes do redirect ter
  efeito. (KNOWN_ISSUES #29)

### Docs

- **KNOWN_ISSUES** — adicionadas entradas #28 (GUI abort/panic printer
  deadlock Zig 0.16) e #29 (sysfs redirect). #12 duplicado renumerado
  para #30. Anti-regra sobre posicionamento de `2>/dev/null` em bash.

## [0.8.12] — 2026-09-09

### Added

- **Console de controle `run_xemonitor`** (`start|stop|status`) — um único
  executável sem extensão que despacha para `run_xemonitor.sh` /
  `stop_xemonitor.sh` / `status_xemonitor.sh` (irmãos no mesmo diretório).
  Instalado pelo `install.sh` em `/usr/local/bin` e empacotado no release
  (`dist/entrypoint/`). Funciona do repo e do sistema instalado.
- **`install.sh` v1.5.0 — paradigma default de unit de USUARIO** — em sessão
  gráfica com systemd o instalador agora cria a unit
  `~/.config/systemd/user/xemonitor-bridge.service` (via `sg`, sem sudo no
  runtime), a habilita e inicia, grava `server_mode=systemd-user` na conf do
  GUI e desativa o serviço de sistema legado (guarda da porta 9000,
  KNOWN_ISSUES #23). A reinstalação migra instalações antigas para o novo
  default. Novo flag **`--system`** força o serviço de SISTEMA (espelha
  `run_xemonitor.sh --system`); OpenRC/headless continuam com serviço de
  sistema automaticamente.
- **Makefile** — `make all/install/only-install/install-gui/install-bridge/
  uninstall/clean` (build ReleaseSafe + copia os 3 binários; `SUDO` só na cópia).
- **README** — seção Build/Makefile + lista de Dependências, instalação Linux
  atualizada para o paradigma v1.5.0.

### Changed

- **`install.sh`** — validação (16) e bloco de status (17) checam a unit/serviço
  do modo escolhido (user via `XDG_RUNTIME_DIR`, system, ou OpenRC); resumo
  ganha a linha `run_xemonitor start|stop|status`.
- **`uninstall.sh`** — passa a remover a unit de USUARIO do bridge
  (`~/.config/systemd/user/xemonitor-bridge.service`, `systemctl --user disable
  --now`) e os entrypoints (`run_xemonitor` + 3 scripts).
- **`release.yml`** — tarball embute `entrypoint/` (run_xemonitor + 3 scripts).
- **Versão** — `VERSION` + `assets/xemonitor.rc` em **0.8.12**.

## [0.8.11] — 2026-09-09

### Fixed

- **Bridge Linux — leitor serial duplicado no modo híbrido (`--http`)** — o
  modo híbrido chamava `spawnSourceTasks` duas vezes (HTTP thread + TCP main),
  criando dois `serialReaderTask` competindo pelos bytes do `/dev/ttyUSB0` e
  perdendo ~50% dos scans. Agora TCP e HTTP compartilham um único
  `SharedState` + um único leitor. Validado: TCP e `/stream` recebem ambos
  **100%** dos eventos em teste fake-scan.
- **Bridge Linux — reads parciais/keep-alive DTR+RTS** — `serialReaderTask`
  acumula bytes até `\r`/`\n` (brides de reads parciais de adaptadores USB);
  VMIN=0/VTIME=50 e re-assert de DTR+RTS a cada silêncio de 5 s mantém o
  scanner vivo durante pausas (evita sleep mode do CH340).
- **GUI Linux — oscilação do status do bridge** — o status curto da Linha 2
  do painel Server chamava `systemctl is-active` (spawn) a cada frame do
  render loop, causando flicker. Extraída `computeShortBridgeStatus`, cacheada
  em `refreshStatus` (throttle 1 s).

### Changed

- **`run_xemonitor.sh`** — novo helper `disable_usb_autosuspend` desativa
  autosuspend do USB do scanner no boot do script (best-effort, sem erro se o
  usuário não tiver permissão).
- **Versão** — `VERSION` e metadados do PE (`assets/xemonitor.rc`, há muito
  presos em 0.8.2) sincronizados em **0.8.11**.

## [0.8.10] — 2026-09-06

### Changed

- **Build do miniroot movido para o host** — o `release.yml` não compila mais
  o miniroot no CI (Docker) por causa de instabilidades
  (`docker export/save`, `ss`/`netstat`, quoting de heredoc). O miniroot agora é
  gerado localmente (`zig build bridge -Doptimize=ReleaseSafe` +
  `scripts/build_miniroot_ci.sh`) e commitado em
  `packaging/windows/miniroots/alpine-bridge-<version>.<build>.tar.gz`. O CI só
  empacota. Documentação em `docs/bridge-versioning.md`.
- **Miniroot 0.8.9.006 empacotado** — gerado a partir do bridge ReleaseSafe
  0.8.9 build 006 (11.1 MB, Alpine 3.24 com OpenRC, eudev, ch341, iproute2).

## [0.8.9] — 2026-09-06

### Fixed

- **CI: miniroot build ainda não gerava arquivo visível** — `docker export |
  gzip > file` resultava em step "succeeded" mas o PowerShell seguinte não achava
  os arquivos (possível problema de atomicidade no CI runner). Fix: usar
  `docker commit + docker save | gzip` em vez de `docker export | gzip`
  (abordagem mais robusta, mesma do v0.8.0 que funcionou em produção).

## [0.8.7] — 2026-09-06

### Fixed

- **CI: miniroot build falhava com "comando não encontrado"** — três bugs
  encontrados via teste local com Docker real: (1) linha 93 tinha `'` solto
  que fechava a string `sh -c '` da linha 73 prematuramente; (2) `mkdir`
  estava em `docker exec` separado do `cat >` do heredoc, e `/etc/udev`
  não existia no segundo shell; (3) `printf "%.1f"` com saída de `bc -l`
  (muitos decimais) falhava. Fix: remove `'` solto, une tudo num único
  `docker exec`, volta ao `bc scale=1` simples.

## [0.8.6] — 2026-09-06

### Fixed

- **CI: miniroot Alpine build ainda falhava** — `ss` tambem nao existe no
  Alpine padrao sem `iproute2`. `docker commit` gerava formato errado
  (image archive vs rootfs tarball). Fix: instala `iproute2` explicitamente,
  remove checagem de porta (desnecessaria no CI), volta ao `docker export`
  (rootfs tarball para WSL import).

## [0.8.2] — 2026-09-04

### Fixed

- **Bridge via `nohup` corrompe dados (vhci_hcd)** — rodar o bridge com
  `nohup ... > arquivo 2>&1 &` causava bytes garviodos ou zero bytes na
  leitura serial. Causa raiz: redirecionamento de stdout em processo via
  vhci_hcd interfere no tunnel USB/IP. Fix: usar `setsid` ou foreground.
  OpenRC `command_background="yes"` não é afetado (daemonização nativa).
- **DTR/RTS status 0x20 é cosmético** — `TIOCMGET` retorna `0x20` (só CTS)
  via vhci_hcd mesmo com DTR/RTS funcionais. Scanner Honeywell 1900
  transmite normalmente. Fix de `TIOCMBIS` + `sleep(200ms)` continua
  obrigatório (não remover).
- **Teste C com CSTOPB corrompe estado vhci_hcd** — programa C que seta
  `CSTOPB` (2 stop bits) na serial via vhci_hcd corrompe o estado do
  CH340. Só resolve com `rmmod vhci_hcd && modprobe vhci_hcd` ou replug
  físico. Documentado em KNOWN_ISSUES #5c.

### Changed

- Bridge build 031 (v0.8.2) — compilado e validado em Alpine WSL2.
- Pipeline E2E validado: CH340 → vhci_hcd → bridge → TCP 9000 →
  xemonitor.exe → SendInput. Scans reais (`7898773920105`, `7898567704461`)
  injetados corretamente.

### Documentation

- KNOWN_ISSUES.md: issue #5 resolvida (nohup), #5b (DTR/RTS cosmético),
  #5c (CSTOPB corruption); anti-regra nohup adicionada.
- AGENTS.md: nota vhci_hcd cosmético + anti-regra nohup.
- .checkpoint.md: sessão 2026-09-03/04 documentada.

## [Unreleased]

### Fixed (install.sh 1.4.2)

- **URL de download por tag — 404** — com a detecção de versão do 1.4.1,
  `VERSION` passou a carregar o tag real (`v0.8.0`), mas o `BASE_URL` usava
  o formato inválido `releases/{TAG}/download` (que só funcionava por acaso
  com `latest`). O download da release falhava com `curl: (22) 404`.
  Corrigido para o formato real do GitHub: `releases/download/{TAG}/...`.
  Mantém `releases/latest/download` para o fallback `latest`.

### Fixed (install.sh 1.4.1)

- **Detecção da própria versão** — quando o install rodava com
  `VERSION=latest` (padrão), ele gravava o literal `latest` em
  `/usr/local/share/xemonitor/VERSION` (e exibia "Versao: latest" no resumo),
  então ninguém sabia qual release estava de fato instalada. O install agora
  consulta a API do GitHub (`releases/latest`) para descobrir o `tag_name`
  real (ex.: `v0.8.0`) antes de baixar, e grava essa versão concreta no
  arquivo VERSION e no resumo. Fallback para `latest` se a API falhar.
- **`ver_newer` tolera sufixo `v`** — versões como `v0.8.0` (formato das
  tags) não geravam mais erro `[: v0: esperava número inteiro` e comparam
  corretamente.

## [0.8.0] — 2026-08-29

### Added (install.sh 1.4.0)

- **Autodetect de device USB-serial no bridge** — `src/bridge.zig` agora tem
  `autoDetectSerial()` que tenta, em ordem: `/dev/serial/by-id/*` (udev
  symlinks; mais estavel entre reboots) → `/dev/ttyUSB*` → `/dev/ttyACM*` →
  `/dev/ttyUSB0` (fallback). Override via `--device <path>`. O install grava
  o resultado em `/etc/xemonitor/device`; as units systemd/OpenRC fazem
  `source` desse arquivo e passam `--device "$DEVICE"` para o bridge.
- **`--print-device` flag no bridge** — detecta e imprime o path, depois
  sai. Usado pelo install.sh para descobrir o device antes de instalar.
- **DTR/RTS confirmados via `TIOCMGET`** — após `ioctl(TIOCMBIS)`, o bridge
  chama `TIOCM_GET` e loga se as modem lines ficaram realmente setadas.
  Quando o driver é `cdc_acm` (sem suporte), o log avisa e sugere
  `sudo modprobe ch341` (driver nativo que suporta DTR/RTS).
- **Detecção de sessão gráfica + install do injetor** — install detecta
  `XDG_SESSION_TYPE` e:
  - **Wayland**: instala `ydotool` via `pacman`/`apt`/`dnf`/`apk` e ativa
    `ydotool.socket` (systemd de usuário).
  - **X11**: instala `xdotool` (idem).
  - **tty/sem GUI**: pula GUI/desktop entry/autostart e loga que o cliente
    CLI continua funcional. Validação real vai para `xemonitor-diagnose`.
- **Detecção de libc (glibc vs musl)** — em Alpine/musl, install pula o
  GUI e avisa (binário glibc é incompatível com musl). Bridge+CLI continuam.
- **Pre-check de driver kernel** — install.sh consulta `udevadm info`/
  `/sys/class/tty/.../driver` para detectar o driver ativo do device.
  Se for `cdc_acm`, tenta `modprobe ch341` automaticamente. Status aparece
  no resumo final.
- **Banner destacado de logout/login** — quando `id -Gn` difere dos grupos
  no `/etc/group` (mudanças não-efetivas), install exibe um banner
  amarelo no momento de `usermod -aG` E no resumo final. Resolve o
  problema clássico "instalei, mas o GUI não injeta" (uinput negado).
- **Status real no resumo final** — bloco com cores mostrando serviço,
  porta 9000, device, driver, injetor (ydotool.socket/xdotool), grupos.
  Falhas em qualquer item aparecem com cor vermelha + instrução de fix.
- **Flag `--client-only`** — instala só cliente+GUI (sem bridge/service/
  udev de CH340). Para thin clients conectando a um bridge remoto.
- **Flag `--bridge-only`** — instala só bridge+service+udev CH340
  (sem GUI/cliente). Para servidores headless.
- **Reinstall = restart do service** — rodar install.sh duas vezes
  detecta o service existente e chama `systemctl restart` (em vez de
  `enable`+`start`, que podem falhar se já rodando). Binário é atualizado.
- **`xemonitor-diagnose` no tarball** — `diagnose_xemonitor.sh` agora
  vai no release e é instalado como `/usr/local/bin/xemonitor-diagnose`.
  Nova seção "Driver & kernel" cobre driver ativo, módulo ch341
  carregado, modinfo e dmesg.

### Added (GUI 0.8.0)

- **Askpass (sem polkit)** — `runPrivileged` em `src/gui.zig` agora
  detecta o askpass disponível na ordem `ksshaskpass` (KDE) → `zenity`
  → `yad` → `gnome-passwd` → terminal (`konsole`/`xterm`/`gnome-terminal`/
  `alacritty`/`foot`) → instrução manual. Quando o GUI precisa
  `systemctl start` (modo `systemd-system`), o askpass gráfico pede a
  senha; o terminal fallback spawna um `konsole`/`xterm` pedindo senha
  nativa do sudo. Resolve a dependência implícita de `polkit`/`pkexec`
  que quebrava em distros sem agente polkit.
- **Detecção automática de server_mode (systemd-system vs user)** — no
  init do GUI, em Linux, detecta qual unit está realmente rodando e
  reconcilia com o `server_mode` do conf. Resolve a inconsistência
  documentada (CachyOS user unit vs Arch system unit; install
  rescrevendo o conf do run_xemonitor.sh).

### Changed

- **`run_xemonitor.sh`** agora autodetecta device (via `bridge
  --print-device` + fallback) e grava em `/etc/xemonitor/device`. Coerente
  com o caminho `install.sh`.
- **Systemd unit** agora faz `source /etc/xemonitor/device` para pegar o
  `DEVICE=...` (em vez de hardcoded `--device /dev/ttyUSB0`).
- **OpenRC init** idem: `start_pre()` faz source do device file.
- **`install.sh 1.3.0 → 1.4.0`** (separado do binário `0.7.2 → 0.8.0`).

### Fixed (v0.8.0 em CachyOS — real install, EXIT=0 / validação TUDO OK)

- **`local` no top-level removido** — em 5 pontos (grupos, injetor,
  validação porta 9000, validação/status ydotool) um `local` fora de função
  abortava o script com `set -euo pipefail` ("local: somente pode ser usado
  em uma função"). Trocado por variáveis globais sem `local`.
- **ydotool unit por distro** — Arch/CachyOS/Manjaro usam `ydotool.service`
  (não `.socket`, inexistente). install detecta a unit real
  (`ytool.socket` → `ytool.service`) antes de `enable --now`, e a validação/
  status acha qualquer uma das duas. No CachyOS ativou `ydotool.service`
  corretamente.
- **Grupos inexistentes no usermod/check_groups** — Arch/CachyOS usam
  `uucp` sem `dialout`; install agora adiciona só os grupos que existem e o
  `check_groups` ignora grupo inexistente (elimina o aviso falso
  "FALTAM dialout" e o erro `usermod: grupo 'dialout' não existe`).
- **Validação da porta 9000 com retry** — o `restart` do bridge pode
  demorar a escutar; a validação esperava até 10s antes de marcar erro
  (corrige falso negativo "porta não está escutando").
- **Comparação de versão do instalador** — `check_update` avisava
  "existe uma versao mais nova (1.3.0)" quando a local era 1.4.0. Novo
  comparador `ver_newer()` (semver) só avisa quando a remota é de fato
  maior.
- **Bridge: delay entre `TIOCMBIS` e leitura serial** — `src/bridge.zig`
  (`configureSerial`) aciona DTR+RTS via `ioctl(TIOCMBIS)` mas, sem um
  intervalo entre o set e o uso, o driver `ch341-uart` não aplicava as
  modem lines a tempo (o `TIOCMGET` confirmava `status=0x20` sem DTR/RTS,
  e o scanner ficava mudo mesmo com DTR/RTS fisicamente ativos). Adicionado
  `sleepNs(200 * std.time.ns_per_ms)` entre o `TIOCMBIS` e o início da
  leitura. Validado em CachyOS: scan cru em 115200 com DTR+RTS confirmados
  (`7898773920105\r\n`) injetado de ponta a ponta no Kate.

### Notes

- **Plataforma-alvo primaria**: CachyOS (KDE Wayland). Validado: ydotool
  em `[extra]`, ksshaskpass nativo, ch341 no kernel padrão. WSL2 e Docker
  ficam como TODOs (documentados no `.checkpoint.md`).
- **Backward-compat**: o autodetect é backward-compatible (sem flag
  `--device` = comportamento antigo + log). Quem tinha `/dev/ttyUSB0`
  fixo continua funcionando.
- **Backward-compat do GUI conf**: campo `server_mode` aceita os 4 valores
  antigos (`subprocess`/`systemd-user`/`systemd-system`/`wsl`); a
  detecção só ajusta quando há mismatch entre conf e unit real.

## [0.7.2] — 2026-08-17

### Fixed
- **Instalador: erros silenciados do bridge agora propagam** — `copy_bridge`,
  `copy_openrc` e `svc_enable` no `install_windows.bat` viram `_FATAL` em vez
  de `AVISO` (antes, a Fase 3 "concluía" sem bridge ou init script e a
  Fase 4 mentia "Bridge iniciado"). Diagnostico comprovado pelos logs reais
  do usuário: `bridge-task.log` nunca existiu, cliente ficou 12h em loop
  `TCP connect failed: error.Unexpected`, bridge nunca subiu.
- **`svc_enable` (`wsl_timeout.ps1`) propaga erro real** — removido o
  `2>/dev/null || true` silenciador; se `rc-service` não existe (Fase 2
  falhou默默) ou `rc-service start` falha, retorna erro 201.
- **`bridge_ctl.bat :rc_start` valida porta 9000 ouvindo** — após
  `rc-service start`, roda `ss -tln | grep :9000` para confirmar que o
  daemon realmente subiu (não só que o OpenRC reportou `started`).
- **`install_windows.bat :runwsl` checa `XEMONITOR_SRC` vazio** — evita
  `cp "" /usr/local/bin/...` silencioso quando `to_wsl_path` falha.

### Added
- **CI/CD Windows Build** — `build-windows` job no `release.yml`: `windows-latest` runner, Zig 0.16.0, Inno Setup via Chocolatey, `ISCC.exe` compila `XeMonitor-*-setup.exe`
- **`release` job** — agrega `linux-binaries` + `windows-installer` → GitHub Release único
- **install.sh v1.3.0** — SHA256 verification, ANSI colors embutidos, `--check-only/--dry-run/--validate/--quiet/--verbose`, `$HOME/.local/share` para dados grandes
- **`wsl_timeout.ps1` tarefa `svc_status`** — verifica `rc-service status`
  + `ss -tln | grep :9000` após `svc_enable`; usado pelo `install_windows.bat`
  pós-Fase 4 passo 1 para confirmar que o bridge está realmente ouvindo.
- **`.gitattributes`** — `* text=auto` + binários explícitos (`*.png`,
  `*.ico`, `*.exe`, etc.). Normaliza line endings para LF no repo;
  resolve diferenças CRLF (partição Windows) vs LF (clone Linux).

### Changed
- **Auto-elevação: `fltmc` no lugar de `net session`** — `net session`
  falha quando `LanmanServer` está parado mesmo em admin. `fltmc`
  (Filter Manager) é confiável em qualquer estado de serviços Windows.
- **Lockfile mata processo ativo** — antes, lockfile presente abortava
  o instalador ("Outra instancia parece estar em execucao"). Agora
  mata o processo PID dono do lock (se ativo) e segue; limpa locks
  órfãos automaticamente.
- **Padrão `:die` centralizado** — substitui `del lockfile; pause; exit /b 1`
  espalhado por 5+ pontos. `if !_FATAL!==1 goto :die` é goto-safe (nunca
  dentro de blocos `( )`), garante cleanup consistente.
- **Inno Setup `PrepareToInstall` robusto** — trata aspas no path do
  desinstalador, extrai só o `.exe` (remove params extras), fallback
  HKCU depois de HKLM.

## [0.7.1] — 2026-08-17

### Changed
- **Instalador: desinstalacao automatica** — `UninstallExistingInstall=yes` no
  Inno Setup. Qualquer versao existente (mesma, mais velha ou mais nova) e
  desinstalada automaticamente antes de instalar. Suporta upgrade, downgrade
  e restore.
- **Alpine sempre fresh** — `install_windows.bat` remove Alpine existente
  e reimporta do minirootfs. Garante estado limpo em qualquer reinstalacao.
- **Processos mortos antes da desinstalacao** — `taskkill` no `[UninstallRun]`
  antes do `uninstall_autostart.bat` para evitar arquivos locked.
- **GUI inicia apos instalacao** — removido `skipifsilent` do `[Run]` step 2;
  a tarefa `XeMonitor-App` e disparada mesmo em modo silencioso.

## [0.7.0] — 2026-08-17

### Changed
- **Instalador reestruturado em 4 fases** — elimina fragilidade do `sh -c
  "complex_cmd"` via `wsl_timeout.ps1`. Scripts `.sh` são gerados via `echo`
  no `.bat`, copiados para Alpine, e executados de lá. Cada fase é
  independente e pode ser re-executada.
  - Fase 1: Dependências Windows + Alpine (WSL2, winget, wget, usbipd, download+import)
  - Fase 2: Dependências Alpine (openrc, kmod, eudev — verificado ANTES de usar)
  - Fase 3: Cópia de arquivos + config Alpine (bridge, init script, udev, wsl.conf, modulos)
  - Fase 4: Configuração final (servico, binarios, tarefas, USB, scanner)
- **`wsl_timeout.ps1` simplificado** — novas tasks genéricas `copy_file` e
  `run_script` substituem `setup_wsl`, `copy_bridge`, `copy_openrc`,
  `copy_systemd`. Download do Alpine removido do PS1 (fica no .bat).
- **wget com progresso** para download do Alpine (`JernejSimoncic.Wget` via
  winget; fallback: `Invoke-WebRequest`). winget adicionado como requisito.
- **Logs consolidados em `%APPDATA%\xemonitor\logs\`** — install.log,
  wsl.out.txt, wsl.err.txt, setup-usb.log, bridge-task.log, app-task.log.
- **`setup_usb.bat` simplificado** — remove `apk add kmod` (garantido na Fase 2).

### Removed
- **`setup_wsl.sh` removido do pacote Inno Setup** — scripts agora são gerados
  via echo no install_windows.bat. Arquivo mantido no repo para Linux/manual.

## [0.6.1] — 2026-08-16

### Fixed
- **Tarefa `XeMonitor-App` abria console visível** — o TR da tarefa apontava
  para `start_xemonitor.cmd` (wrapper `cmd.exe`) que criava uma janela de
  console. Agora aponta direto para `xemonitor-gui.exe` (subsystem=windows),
  sem console. Aplicado em `install_autostart.bat` e no fallback do
  `install_windows.bat`.

## [0.6.0] — 2026-08-16

### Added
- **Modo Reparo no instalador** — detecta instalação existente e oferece
  `[R]eparo / [C]ancelar` (ou auto-reparo com `/silent`). Reparo: kill
  GUI/cliente → recopia binários/scripts → `setup_wsl.sh` → recria tarefas →
  `setup_usb.bat` (attach + modprobe ch341 + poll 15s) → bridge → GUI via
  tarefa `XeMonitor-App` `/RL LIMITED`. Backup + reset de `xemonitor-gui.conf`.
- **Módulo `ch341` automatizado** — `setup_wsl.sh` adiciona `modprobe ch341`
  ao `[boot] command` do `wsl.conf` e verifica `lsmod` ao final. `setup_usb.bat`
  garante o módulo carregado *após* o attach com poll de `/dev/ttyUSB0` (15s)
  e log em `%APPDATA%\xemonitor\setup-usb-task.log`. `bridge_ctl.bat` ganha
  nova ação `ch341` (modprobe + test). `gui.zig` repairWorker executa
  `bridge_ctl ch341` antes do poll.
- **`diagnose_windows.bat --check/--fix`** camada `check_ch341` — verifica se o
  driver ch341 está carregado e `/dev/ttyUSB0` existe; `--fix` garante o módulo
  antes do poll.
- **Lockfile single-instance** no instalador — `xemonitor-install.lock` em
  `%TEMP%` evita que duas instâncias rodem em paralelo.
- **PID no log** do instalador — `%INSTALL_PID%` em cada linha de log para
  correlacionar com processos.
- **`diagnose_windows.bat` empacotado** no setup.exe (`{app}\diagnose_windows.bat`).

### Fixed
- **Instalador elevava o GUI** — `[Run]` passo 2 rodava `xemonitor-gui.exe`
  direto (herdando admin do setup) → GUI congelava (UIPI) e SendInput não
  injetava. Agora usa `schtasks /Run /TN XeMonitor-App` (tarefa `/RL LIMITED`).
- **Tarefa `XeMonitor-USB-Attach` pendurada** — `setup_usb.bat` sem `/silent`
  fazia `pause` no final, mantendo a tarefa "Running" indefinidamente. Agora
  a tarefa roda `setup_usb.bat /silent`.
- **Attach falhava silenciosamente no logon** — Alpine pode não estar pronto
  quando a tarefa `XeMonitor-USB-Attach` roda (~logon). `setup_usb.bat` agora
  faz poll de `wsl -d Alpine echo ok` (até 30s) antes do `usbipd attach`.
- **`%DISTRO%` vazio** — se o passo 3 do instalador falhasse, `%DISTRO%` ficava
  vazio e todos os `wsl -d` subsequentes retornavam rc=-1 silenciosamente.
  Validação explícita de `%DISTRO%` antes do passo 4; aborta com mensagem.

### Changed
- **Versão 0.6.0** (`assets/xemonitor.rc`, `packaging/windows/xemonitor.iss`,
  `build.zig.zon`).

## [0.5.1] — 2026-08-16

### Added
- **Botão "Reparar" na GUI (modo wsl/Windows)** — em um clique: para o bridge,
  reattacha o CH340 via tarefa agendada `XeMonitor-USB-Attach` (elevada, sem
  popup UAC), espera o `/dev/ttyUSB0` voltar (~15s), reinicia o bridge, mata o
  cliente órfão e relança o `xemonitor.exe` conectando na porta 9000.
- **`diagnose_windows.bat`** — diagnóstico/auto-recuperação no Windows, espelho
  do `diagnose_xemonitor.sh`: `--check` (WSL/CH340/bridge/porta/cliente/GUI/
  tarefas/UIPI/log), `--fix` (reattach USB + restart bridge + relança GUI) e
  `--test-serial` (leitura live do `/dev/ttyUSB0` por 8s, sem pendurar).
- **`VERSIONINFO` 0.5.1** nos binários Windows (`xemonitor.exe` e
  `xemonitor-gui.exe`) — `assets/xemonitor.rc` compartilhado.

### Fixed
- **Hang do GUI no modo wsl** — o main loop spawnava `wsl.exe` sincronamente a
  cada 1s (status) e 5s (check do device), congelando a janela. O status agora
  usa `portIsOpen(127.0.0.1:9000)` (sem spawn) e o check do device roda em
  thread; ações de bridge (`start/stop/restart`) também foram movidas para
  thread no Windows.
- **`. foi inesperado` no cmd** — parênteses dentro de strings em blocos
  `if (...)` multi-linha quebravam o parse do cmd nos `.bat` (aplicado também
  no novo `diagnose_windows.bat`).

### Changed
- **`xemonitor-gui.exe` agora é app de janela (subsystem GUI)** no Windows —
  sem terminal de console. O cliente `xemonitor.exe` continua console (CLI) e
  é spawnado com `create_no_window` (SDK `std.process.run`).
- **Instalador Windows reescrito para feedback real** — o `[Run]` do Inno roda
  `install_windows.bat` **elevado e visível** (`/silent` suprime os `pause`),
  mostrando o progresso `[1/7]..[7c]`; o GUI é lançado em seguida pelo
  `[Run]` com `runascurrentuser` (integridade **Média** — evita o bloqueio
  UIPI do `SendInput` ao injetar em apps não-elevados).
- **Feedback do scanner USB-Serial** — o instalador verifica `/dev/ttyUSB0`
  no WSL e avisa claramente quando o Honeywell 1900 USB-SERIAL (CH340) não
  está conectado; a GUI (modo `wsl`) também avisa na barra de status e o
  `bridge_ctl.bat` ganhou a ação `dev` para testar a presença do dispositivo.

### Fixed
- **Bridge no Alpine recém-instalado** — o `install_windows.bat` agora copia
  o init script `openrc/xemonitor-bridge` (e a unit systemd) para o WSL antes
  de `rc-update add`/`systemctl enable`; antes só rodava o `rc-update`, que
  falhava silenciosamente (`|| true`) numa distro nova.
- **`wsl --install` do Alpine** — corrigido para `wsl --install -d Alpine
  --no-launch` (a sintaxe `--name` usada antes não é válida).
- **Setup USB na instalação** — `install_windows.bat` agora executa
  `setup_usb.bat` ao final (attach do CH340 ao WSL), em vez de só criar a
  tarefa agendada.
- **translate-c no ReleaseSafe (Windows)** — `scripts/patch_sdl3_release.ps1`
  aplica o workaround do bug do translate-c (issue #327) no `sdl3-c.zig`
  gerado, permitindo `zig build gui -Doptimize=ReleaseSafe`.

## [0.5.0] — 2026-08-15

### Added
- **Migração WSL: Arch/systemd → Alpine/OpenRC** — distro WSL padrão passa a ser
  **Alpine** (menor footprint; fallback mantido para Arch). Novo init script
  `openrc/xemonitor-bridge` (sem `need net`; softlevel para WSL/container) e
  `scripts/install_bridge_service.sh` agora **detecta o init** (systemd vs
  OpenRC) e instala o serviço correto.
- **`scripts/bridge_ctl.bat`** — controla o serviço do bridge no WSL de forma
  transparente (detecta Alpine/OpenRC → `rc-service`, Arch/systemd →
  `systemctl`). Ações: `status | start | stop | restart | enable`; override de
  distro via `XEMONITOR_WSL_DISTRO`. Usado pelos scripts .bat, pelas tarefas
  agendadas e pelo GUI (modo `wsl`).
- **GUI como app principal no Windows** — o `xemonitor-gui.exe` passa a ser o
  executável inicial (janela + bandeja). No Windows:
  - modo `wsl` controla o bridge via `bridge_ctl.bat` (resolve o caminho junto
    ao exe: `<exe_dir>\scripts\bridge_ctl.bat` → `.\scripts\` → `.\`);
  - `startClient` resolve o `xemonitor.exe` como binário **irmão** do GUI
    (instalação/pasta de release);
  - a config `xemonitor-gui.conf` é gravada pelo instalador em
    `%APPDATA%\xemonitor` (`server_mode=wsl`, `auto_start=true`,
    `tray_enabled=true`, `lang=pt_br`).
- **Instalador Windows (`packaging/`)** — novo pacote em `packaging/windows`:
  - `xemonitor.iss` (Inno Setup, wizard next-next-finish): instala
    `xemonitor-gui.exe` + `xemonitor.exe` + bridge + scripts, roda
    `install_windows.bat` e inicia o GUI. `MyAppExeName=xemonitor-gui.exe`.
  - `install_windows.bat`: WSL2/usbipd/Alpine → setup_wsl.sh → bridge →
    binários em `%ProgramFiles%\XeMonitor` → config GUI → tarefas agendadas →
    início automático (bridge + GUI).
  - `start_xemonitor.cmd` / `start_bridge.cmd`: wrappers das tarefas agendadas
    (`/rl LIMITED` p/ UIPI média) com stdout/stderr em arquivo.
- **Autostart migrado para o GUI** — a tarefa `XeMonitor-App` roda
  `start_xemonitor.cmd` (que inicia o `xemonitor-gui.exe`, que lê a config e
  sobe bridge + cliente); `XeMonitor-Bridge` usa `bridge_ctl.bat enable`.
- **Portabilidade Windows no código** — `src/main.zig`, `src/gui.zig` e
  `src/tray.zig` compilam no Windows com Zig 0.16 sem `@cImport("time.h")`
  (datas/timestamps via `std.time.epoch`), `std.os.windows.GetCurrentProcessId`
  para PID, `child_pid` como `std.atomic.Value(u32)`, constantes Win32
  `GENERIC_READ/WRITE` etc. localmente, `BOOL.FALSE` explícito, e `szTip`
  com `std.mem.len`/`@min`.
- **Release empacota o fluxo novo** — `release.yml` inclui `openrc/`,
  `systemd/` e `scripts/install_bridge_service.sh` no tarball; `install.sh`
  usa o init script/unit versionados do release quando presentes (fallback
  inline mantido) e corrige o caminho do binário pelo prefixo escolhido.

### Changed
- `run_bridge.bat`, `status_bridge.bat`, `stop_bridge.bat` e `setup_usb.bat`
  detectam a distro WSL (Alpine primeiro, Arch fallback) e delegam ao
  `bridge_ctl.bat`.
- `setup_wsl.sh`: reescrito para `#!/bin/sh`, detecta Alpine/Arch, instala
  `eudev kmod openrc` no Alpine, usa `timeout` no `udevadm`, cria o softlevel
  OpenRC, configura `wsl.conf` **sem** `systemd=true` no Alpine, e suporta
  `doas` (Alpine) além de `sudo`.
- `README.md`/`README.pt-BR.md`: caminho do Zig no Windows atualizado para
  `C:\zig\zig-x86_64-windows-0.16.0\`.
- `build.zig.zon` → `.version = "0.5.0"`.

### Fixed
- **Portabilidade Windows (Zig 0.16)** — no Windows, `std.posix.pid_t` é um
  HANDLE (ponteiro); `child_pid` migrou para `u32` e o PID é extraído com
  `@intFromPtr`. `todayDate`/`timestampStr`/`todayDateStr` trocaram
  `localtime_r`/`localtime_s` por `std.time.epoch` (portátil).
- `tray.zig` (Windows): `@memcpy` de `szTip` com `[*:0]const u16` (sem `.len`)
  → `std.mem.len`; `POINT` duplicado em `MSG` apontava para tipo errado no
  Windows (usa o `POINT` já existente).
- **Bridge não acionava DTR/RTS** — o Honeywell 1900 em modo serial só
  transmite com as linhas DTR/RTS ativas; sem elas o `configureSerial` do
  bridge (termios raw) lia **zero bytes** (capturas cruas de 22s/45s/40s vazias
  no WSL). Corrigido em `src/bridge.zig` com `ioctl(TIOCMBIS)` após o
  `tcsetattr`, acionando `TIOCM_DTR | TIOCM_RTS`. Scan físico revalidado de
  ponta a ponta: `7898405966679`/`7898567704461` → `/dev/ttyUSB0` → bridge →
  TCP 9000 → `xemonitor` → `SendInput` → Bloco de Notas (título
  `* 7898567704461 - Bloco de notas`).

### Notes
- **Scan físico no Windows revalidado (2026-08-15)**: durante o diagnóstico, o
  scanner Honeywell 1900 via CH340 bipava/luzia mas a captura crua em
  `/dev/ttyUSB0` não recebia bytes (nem como HID). Causa raiz: **bridge não
  acionava DTR/RTS** (ver `Fixed`). Após a correção, o scan físico fluiu de
  ponta a ponta e injetou no Bloco de Notas (`7898567704461`). O dispositivo
  `c0f4:08f5` (teclado HID) era o teclado físico, não o scanner.

## [0.4.0] — 2026-08-15

### Added
- **i18n (inglês padrão + PT-BR)** — nova `src/i18n.zig` com as duas tabelas de
  strings (`us`/`pt_br`), seletor de idioma no painel do GUI e chave `lang` no
  config (padrão `us`). Todas as strings da interface (painéis, botões, status,
  mensagens `setMsg`, diálogo de encerramento, janela de log, exportação, bandeja)
  migraram para `i18n.t("chave")`. Chaves divergentes entre as tabelas falham em
  tempo de compilação; formatação runtime de `{s}`/`{d}` em `formatInto`.
- **Diálogo de confirmação de encerramento** — botão "Encerrar" e bandeja "Sair"
  agora pedem confirmação; "Cancelar"/fechar mantém o GUI rodando. Sem bandeja, o
  X continua encerrando direto.
- **Header compacto** — seletor de idioma + botão "Encerrar" movidos para o topo
  ao lado de "XeMonitor", liberando espaço vertical para o histórico.
- **Histórico com scroll + tempo real** — `scrollArea` vertical auto (barra só
  aparece quando a lista cresce); *stick-to-bottom*: quando chega scan novo e o
  usuário está no fim, a lista rola sozinha para mostrar o item (padrão
  `offsetFromMax <= 0` do dvui).
- **Tema claro/escuro em runtime** — detecção no init via `SDL_GetSystemTheme()`
  (portal `org.freedesktop.appearance/color-scheme`); reaplica automaticamente
  quando o sistema troca o tema (usa `SDL_EVENT_SYSTEM_THEME_CHANGED` via
  `backend.preferredColorScheme()` + `win.themeSet()` no loop principal).
- **Tamanho da janela fixo** — geometria persistida antiga removida; janela
  respeita `.size = 880x660` do `initWindow`.

### Fixed
- **Deadlock no `ManagedProc.stop()`** — a thread `waiter` segura o mutex durante
  o `wait` bloqueante do filho vivo, então o `stop()` que travava no `mutex.lock`
  nunca sinalizava o filho. Agora o `stop()` mata por pid primeiro
  (SIGTERM → SIGKILL fallback em 500ms) antes de adquirir o mutex; o encerramento
  do GUI para bridge/cliente nunca mais trava (guardado com `os != .windows`).
- **Panic `@memcpy` alias no status** — `computeBridgeStatus` grava direto em
  `status_buf` (modo subprocesso); `refreshStatus` agora pula o memcpy quando o
  ponteiro é o próprio buffer.
- **Layout do header** — header box (horizontal) agora fechado antes das seções
  seguintes (bloco explícito) para que subtitle, server, client e history
  permaneçam no root vbox vertical.

## [0.3.1] — 2026-08-14

### Changed
- **Desinstalador no sistema** — o `uninstall.sh` agora vem **dentro do release**
  (`xemonitor-uninstall`) e o `install.sh` (1.2.2) o grava em
  `/usr/local/bin/xemonitor-uninstall`. Não precisa mais baixar o uninstaller
  pelo CDN (o problema do `curl | bash --purge` some). O instalado descobre o
  prefixo sozinho (mesmo com `--prefix` customizado) e se remove junto na
  desinstalação.
- `install.sh` 1.2.2: instala o desinstalador (desde 1.2.1 também cria o grupo
  `input` quando ele não existe — Debian/Ubuntu minimal sem udev).

## [0.3.0] — 2026-08-14

### Added
- **Log rotativo por data** — o cliente grava `xemonitor-YYYY-MM-DD.log` na pasta
  central (ex.: `xemonitor-2026-08-14.log`); a cada escrita o `logPrint` verifica
  se o arquivo do dia existe e, se o dia mudou, abre um novo (evita um log de
  vários dias). Vale para Windows e Linux. O GUI lê o datado de hoje no
  `backfillLog` (fallback para o legado `xemonitor.log`).
- **Desinstalador Linux** — novo `uninstall.sh` na raiz: remove binários, serviços
  (systemd/OpenRC), regras udev (CH340 + uinput), `/etc/modules-load.d`,
  `.desktop`/autostart e ícone hicolor, mas **mantém** `~/.config/xemonitor`
  (config + logs). `./uninstall.sh --purge` remove também config, logs e pids.
- **Compatibilidade Ubuntu/Debian** — CI passa a compilar em `ubuntu-22.04`
  (glibc 2.35): o `xemonitor-gui` lançado roda em Ubuntu 22.04+, Debian 12+ e
  derivados (antes exigia glibc 2.39/24.04). `install.sh` 1.2.0 instala as deps
  de runtime do GUI via apt (`libdbus-1-3 libsystemd0`), adiciona o usuário ao
  grupo `input` e instala regra udev/modulo para `/dev/uinput` (injetor nativo).
- `install.sh` agora avisa `apt install ydotool` no fallback Wayland.

### Changed
- `status_xemonitor.sh` e `diagnose_xemonitor.sh` passam a ler o log datado de
  hoje (fallback p/ `xemonitor.log`).
- `build.zig.zon` → `.version = "0.3.0"`.

## [0.2.0] — 2026-08-14

### Added
- **Injetor Linux nativo** — novo `src/uinput.zig` cria teclado virtual em
  `/dev/uinput` (sem dependência de ydotool/xdotool; agora o **padrão** no Linux),
  com fallback automático para `ydotool` (Wayland) / `xdotool` (X11) e flag
  `--inject <uinput|ydotool|xdotool>`.
- **Config central** — novo `src/paths.zig` resolve/cria o diretório da aplicação:
  Linux `~/.config/xemonitor` (ou `$XDG_CONFIG_HOME`), Windows `%APPDATA%\xemonitor`
  (fallback `%LOCALAPPDATA%`), override `XEMONITOR_CONFIG_DIR` p/ testes; fallback
  cwd. `xemonitor.log`, pids (`xemonitor.pid`, `xemonitor-gui.pid`,
  `xemonitor_tray.pid`) e `xemonitor-gui.conf` passam a morar nesse diretório.
- **Ícone da janela** — `setWindowIcon()` no GUI (SDL3 `SDL_CreateSurface` +
  `SDL_SetWindowIcon`, desenho das barras do barcode); no Wayland o ícone vem do
  `.desktop` (`assets/xemonitor.desktop` → `Icon=xemonitor`). `src/icon.zig`
  (barcode 24x24) com o ícone procedural da bandeja.
- **Autostart do GUI** — `install.sh` instala autostart XDG
  (`~/.config/autostart/xemonitor.desktop`) + unit systemd de usuário opcional
  (`systemd/xemonitor-gui.service`, `/etc/systemd/user/`, não habilitada por padrão).
  O servidor (bridge) já inicia com o sistema via systemd/OpenRC.
- **GUI no release** — `release.yml` passa a compilar `xemonitor-gui`
  (`x86_64-linux-gnu`, SDL3 de fonte + dbus-1 do sistema) e incluí-lo no tarball.
- `status_xemonitor.sh`/`status_bridge.bat` reportam a pasta central (config/log/pids)
  e as últimas linhas do log.
- `install.sh` 1.1.0: instala `xemonitor-gui`, `.desktop`, autostart, cria
  `~/.config/xemonitor` com `xemonitor-gui.conf` padrão (auto_start), resumo novo.
- `docs/windows-installer.md` — instruções do instalador Windows (wizard
  next-next-finish, Inno Setup recomendado) e de como era feito antes (scripts .bat).
- `diagnose_xemonitor.sh` — diagnóstico/auto-recuperação do host Linux
  (`--check`, `--fix`, `--test-serial`), alinhado à pasta central e ao bridge systemd.

### Changed
- **Layout do GUI** — a lista de scans/logs agora fica em uma nova linha abaixo do
  cabeçalho "Histórico (últimos scans)" (botões Copiar/Exportar não ocupam mais a
  coluna esquerda; box horizontal fechado corretamente).
- `run_xemonitor.sh` grava a config e o log na pasta central (`$CFG_DIR`).
- `build.zig.zon` → `.version = "0.2.0"`.

## Antes de v0.2.0 — histórico (work pré-0.2.0)

### Added
- Native Win32 serial API (`--winapi` flag) with DTR/RTS fallback
- TCP mode (`--tcp <HOST:PORT>`) for reading from network (e.g. WSL2 bridge)
- Stdin mode (`--stdin`) for reading from standard input
- `logPrint()` function with file logging (`xemonitor.log`) and thread-safe mutex
- Single-instance mutex on Windows to prevent duplicate processes
- CH340 serial adapter detection in auto-scan scoring
- Bridge unit tests for `SharedState` and `parseHttpPath` in `src/bridge.zig`
- `zig build test-bridge` step (Linux-only)
- `AGENTS.md` — agent context file
- `TODO.md` — session plan/checklist
- `systemd/xemonitor-bridge.service` — systemd unit for the bridge in WSL2
- `scripts/install_bridge_service.sh` — installs/enables the bridge systemd unit (supports `--reinstall`)
- `scripts/install_autostart.bat` — creates scheduled tasks (USB attach, bridge, xemonitor)
- `scripts/uninstall_autostart.bat` — removes the scheduled tasks
- `status_bridge.bat` — bridge service + xemonitor status
- `.github/workflows/release.yml` — GitHub Actions workflow: tags `v*` → build musl estático (x86_64-linux, ReleaseSafe) → tarball `xemonitor-linux-x86_64.tar.gz` + sha256 → publica Release
- `install.sh` — instalador Linux (`curl -LsSf | bash`): baixa a última Release, instala `xemonitor`/`xemonitor-bridge` em `/usr/local/bin`, regra udev CH340, grupos `uucp,dialout`, serviço systemd ou OpenRC; flags `--prefix`/`--no-service` e overrides `XEMONITOR_VERSION`/`XEMONITOR_BASE_URL`
- Versionamento SemVer **v0.<recurso>.<correção>** — primeira tag: v0.1.0
- README bilíngue: `README.md` (inglês, padrão GitHub) + `README.pt-BR.md` (português), com link de navegação mútuo na linha do título; conteúdo atualizado (features atuais, instalação via `install.sh`/Releases, versionamento, troubleshooting)

### Fixed
- `install.sh`: eliminado o re-exec `exec sudo -E bash "$0"` (quebrado quando invocado via pipe com caminho absoluto do bash — `$0=/usr/bin/bash` → "cannot execute binary file"). Agora usa `sudo` por comando, funcionando em qualquer invocação (`curl | bash`, `bash install.sh`, `./install.sh`, root direto)

### Changed
- Replaced all `std.debug.print` calls with `logPrint()` for unified logging
- Refactored main loop to support serial/TCP/stdin modes cleanly
- Updated usage/help text with new flags
- Fixed `build.zig.zon` serial dependency URL to a pinned commit
- Bridge raw TCP mode now accepts multiple/recurring connections (shared-state reader thread + per-client writer threads), matching the HTTP mode pattern
- `run_bridge.bat` now starts the bridge via systemd (`systemctl start xemonitor-bridge`) instead of a detached window
- `stop_bridge.bat` stops the systemd service + kills xemonitor
- `setup_usb.bat` — fallback path for usbipd when not in PATH
- Git remote switched to SSH (`git@github.com:isaacangello/XeMonitor.git`)
- Windows scheduled task `init Docker WSL` now runs at Boot + Logon and starts Docker via systemd

### Removed
- `ORIENTACAO.md` (obsolete; content merged into README/AGENTS)

### Added (new files, histórico)
- `.gitignore` — ignore build output and cache
- `.checkpoint.md` — development session context
- `setup_wsl.sh` — WSL2 udev rule for CH340 + wsl.conf kernel modules
- `test_com4.ps1` — PowerShell COM4 connectivity test
- `src/bridge.py` — Python bridge alternative (stdlib-only)
- `setup_usb.bat` — automated USB setup via usbipd (admin auto-elevation)
