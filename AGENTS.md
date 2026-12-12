# AGENTS.md — Contexto para o assistente (XeMonitor)

## Projeto
**XeMonitor** — aplicação **Rust** (100% do runtime desde a v0.8.17) que lê códigos de barras de um scanner Honeywell 1900 (Granit) via **CH340 (USB-SERIAL)** e injeta o texto como teclado no Windows via **`SendInput` nativo (Win32)**.

> Importante: o alvo é o scanner **USB-SERIAL**. Scanners USB-HID já funcionam como teclado nativo no Gerenciador de Dispositivos e **não** fazem parte do fluxo.

- Scanner: Honeywell 1900 · adaptador CH340 USB-Serial · porta atual `COM4` (pode mudar)
- Serial: `115200 8N1`, sem handshake
- Bridge Rust tem modo **`--stdio`** (sem rede): frames no stdout, logs no
  stderr, saída limpa no EPIPE — pipe com `xemonitor --stdin`; base do
  método "acesso direto ao miniroot" (padrão futuro no deploy Windows/WSL)
- **DTR/RTS obrigatórios**: o Honeywell 1900 em modo serial só transmite com
  **DTR+RTS ativos**. O bridge aciona ambos com `ioctl(TIOCMBIS)`
  (`TIOCM_DTR | TIOCM_RTS`) após o `tcsetattr` em `crates/xemonitor-bridge/src/main.rs`
  (`configureSerial`). Sem isso, a leitura crua em `/dev/ttyUSB0` fica em
  **zero bytes** (sintoma visto em 2026-08-15). Não remover essa chamada.
  Nota: via vhci_hcd (USB/IP), `TIOCMGET` pode retornar `status=0x20`
  (apenas CTS) mesmo com DTR/RTS funcionais — é cosmético (ver KNOWN_ISSUES #5b).
- Driver CH340 no Windows **quebrado** (erro 31 / AccessDenied) → o fluxo ativo usa **TCP bridge via WSL2**:
  - **WSL2** lê `/dev/ttyUSB0` e serve via TCP na porta **9000** (bridge Rust em `/usr/local/bin`) — hoje **Alpine/OpenRC/musl** (padrão; Arch/systemd mantido como fallback legacy)
  - **Windows** conecta com `xemonitor.exe --tcp 127.0.0.1:9000` e injeta via `SendInput` (Win32, nativo, sem PowerShell/clipboard)
  - O **`xemonitor-gui.exe` é o app principal no Windows** (janela + bandeja); ele lê `%APPDATA%\xemonitor\xemonitor-gui.conf` e, com `server_mode=wsl` + `auto_start`, controla o bridge (via `bridge_ctl.bat`) e sobe o cliente automaticamente.

## Injeção de teclado (Linux)
- No Linux o bridge pode rodar local (ex.: CachyOS) e o `xemonitor` injeta via **ydotool** (Wayland) ou **xdotool** (X11), tornando o app um "teclado virtual" usável em qualquer programa.
- Linux (CachyOS) validado de ponta a ponta: bridge sob **systemd** (unit de usuário, ver abaixo) → TCP 9000 → `xemonitor --tcp` → ydotool → editor focado.
- Binário do bridge é **musl estático** (Zig linka musl p/ Linux por padrão): roda em glibc (Arch/CachyOS) **e** musl (Alpine) sem recompilação — provado via `readelf` (sem dynamic interpreter).

## Injeção de teclado (Windows)
- Padrão: `.windows_sendinput` — `SendInput` com `KEYEVENTF_UNICODE` (texto) e `VK_RETURN` (Enter), em um único batch.
- Fase 2 pendente: cliente Windows nativo (SendInput em Rust; `INPUT` tem **40 bytes no x64** — o union interno usa MOUSEINPUT de 32 bytes; `cbSize` errado faz `SendInput` retornar 0).
- UIPI: `SendInput` de Médio→Médio funciona; retorna 0 (bloqueado) se o alvo for de integridade maior. xemonitor e editor devem rodar **não elevados**.
- Fallback legado `.windows_powershell` (SendKeys + clipboard) ainda existe no enum, mas não é selecionado.

## Estrutura
```
Cargo.toml            → workspace Rust (RUNTIME 100% RUST desde v0.8.17; deps: libc + gtk4 + ksni)
crates/xemonitor-core/ → shared: paths, logger datado, serial (termios+DTR/RTS)
crates/xemonitor/      → cliente Rust (serial/TCP/stdin + injeção uinput/ydotool/xdotool)
crates/xemonitor-bridge/ → bridge Rust (TCP raw + HTTP/SSE + fake scan + --stdio; poll anti-vazamento #39)
crates/xemonitor-gui/   → GUI Rust GTK4 (gtk4-rs): tema dark-amber, i18n extensível (langs/*.ini), bandeja ksni, repair/presets/portas
(src/*.zig, build.zig, build.zig.zon, bridge.py REMOVIDOS em v0.8.17 —
 código Zig/legado eliminado; o miniroot WSL ainda usa o tarball commitado
 até o port musl do bridge Rust)
assets/xemonitor.desktop → desktop entry (ícone da janela/menu; Wayland usa Icon=xemonitor)
diagnose_xemonitor.sh → diagnóstico/auto-recuperação do host Linux (--check, --fix, --test-serial)
tests/test_entrypoint.sh → integração systemd-user/TCP/fake-scan/idempotência (unit temporária)
tests/test_serial_direct.py → serial direta via PTY, sem injeção física (--inject none)
tests/test_vm_reboot.py → VM Debian descartável: user/system, exclusão mútua e 2 reboots reais
VERSION               → FONTE ÚNICA da versão (uma linha, ex. 0.8.1). Bumpar = editar este + assets/xemonitor.rc.
docs/KNOWN_ISSUES.md  → problemas já diagnosticados/resolvidos (LEIA antes de "corrigir" um sintoma)
 docs/windows-build.md → build do cliente Windows nesta máquina (rustup gnu + GCC msys2; PATH do ucrt64 é obrigatório)
README.md             → README em inglês (padrão do GitHub; link p/ português)
README.pt-BR.md       → README em português (link p/ inglês)
docs/windows-installer.md → instruções do instalador Windows (wizard next-next-finish)
run_bridge.bat        → inicia bridge (via bridge_ctl) + xemonitor + Bloco de Notas
stop_bridge.bat       :: encerra bridge + xemonitor
status_bridge.bat     :: status do serviço bridge + xemonitor + pasta de config
run_xemonitor.sh      → (Linux) entrypoint padrão: TCP (systemd-user/system/external) ou serial direta;
                       persiste source/server/device/enable em xemonitor-gui.conf + GUI com bandeja
stop_xemonitor.sh     → (Linux) mata GUI + cliente + para o bridge (user unit por padrão)
status_xemonitor.sh   → (Linux) status serviço/GUI/cliente/serial + pasta de config
setup_usb.bat         → attach CH340 ao WSL via usbipd (auto-eleva)
setup_wsl.sh          → setup udev + modulos usbip + wsl.conf (detecta Alpine/Arch)
scripts/bridge_ctl.bat → controla o serviço do bridge no WSL (Alpine/OpenRC + Arch/systemd): status|start|stop|restart|enable|dev|ch341
scripts/install_bridge_service.sh → instala o serviço do bridge (detecta init: systemd/OpenRC)
scripts/install_autostart.bat     → cria tarefas agendadas (USB/bridge/GUI)
scripts/uninstall_autostart.bat   → remove as tarefas agendadas
systemd/xemonitor-bridge.service  → unit systemd do bridge (sistema)
systemd/xemonitor-gui.service     → unit systemd de usuário opcional do GUI (autostart é o padrão)
openrc/xemonitor-bridge            → init script OpenRC do bridge (padrão no Alpine WSL)
packaging/windows/                → deploy Windows: install_prerequisites.ps1 (winget/WSL2/usbipd-win antes do MSI; idempotente, -NoElevate só verifica) + install_windows.bat + start_bridge.cmd + start_xemonitor.cmd (fluxo de transição; Inno/ISCC REMOVIDOS na v0.8.17) + miniroots versionados do bridge
packaging/windows/udev/           → regra udev CH340 (60-persistent-serial.rules; arquivo separado, copiado via DrvFS)
packaging/windows/wix/            → fontes do instalador MSI WiX v5 + custom actions .NET 4.8 (exe auxiliar type-38) — ver docs/windows-installer-wix-plan.md
install.sh                        → instalador Linux (curl | bash): release + udev + grupos + serviço
uninstall.sh                      → fonte do desinstalador Linux (--purge remove config+logs);
                                    empacotado no release como /usr/local/bin/xemonitor-uninstall
.github/workflows/release.yml     → CI/CD: tags v* → **build-linux** (ubuntu-22.04, Rust estável: cliente + bridge + GUI GTK4) + **build-windows** (windows-latest, Rust msvc: só o cliente em zip) → **release job** agrega artefatos → GitHub Release
TODO.md               → plano/checklist da sessão atual
.checkpoint.md        → diário de sessão (contexto + pendências)
CHANGELOG.md          → changelog
```

## Pasta central de config/log (v0.2.0+)
- Linux: `~/.config/xemonitor` (ou `$XDG_CONFIG_HOME/xemonitor`); Windows: `%APPDATA%\xemonitor`
  (fallback `%LOCALAPPDATA%`); override p/ testes: `XEMONITOR_CONFIG_DIR`; fallback final: cwd.
- Moram lá: logs **datados** `xemonitor-YYYY-MM-DD.log` (append; o `logPrint` verifica
  o dia a cada escrita e abre um novo arquivo na virada do dia), `xemonitor.pid`,
  `xemonitor-gui.pid`, `xemonitor_tray.pid`, `xemonitor-gui.conf`.
- Implementação única em `crates/xemonitor-core/src/paths.rs` (+ logger `logx.rs`).
  Não reintroduzir arquivos soltos no cwd do usuário.

## Versionamento (fonte única: arquivo VERSION)
- **`VERSION` (raiz) é a fonte única** da versão (uma linha, ex. `0.8.1`).
  Todos os binários (bridge/exe/gui) e o instalador derivam a versão dele.
  Bumpar = editar **`VERSION` + `assets/xemonitor.rc`** (metadados do PE).
- `build.rs` de cada crate Rust lê o `VERSION` e injeta via `rustc-env`
  (`XEMONITOR_VERSION`/`XEMONITOR_BRIDGE_VERSION`). NUNCA bumpar versão
  editando binários/iss/bat/CI — são derivados.
- `xemonitor --version` / título da janela do GUI mostram a versão.
- Instalador Windows será o **MSI WiX v5** (`packaging/windows/wix/`): a versão
  entra como propriedade `-d version=<VERSION>` no `wix build` (WiX v5 é
  cross-platform; as custom actions C#/DTF referenciam assemblies do Windows,
  por isso o build do .msi fica no job Windows). CI: `release.yml` usa
  `$(cat VERSION)` / `Get-Content VERSION`. **NUNCA** bumpar versão editando
  binários/iss/bat/CI — são todos derivados do `VERSION`.
- `Cargo.toml` (workspace) usa placeholder `0.0.0` — a versão real vem do
  `VERSION` via `build.rs`. Ver `docs/bridge-versioning.md`.

## Roadmap (visão geral)
1. ✅ **xemonitor como teclado nos dois SO** — Windows: `SendInput` (validado com **scan físico real** no v0.5.0 — ver fix DTR/RTS abaixo); Linux: uinput/ydotool (validado no CachyOS).
2. ✅ **Migrar bridge WSL de Arch/systemd → Alpine/OpenRC** (menos recursos) — feito e validado no v0.5.0 (`openrc/xemonitor-bridge` + `bridge_ctl.bat`); Arch mantido como fallback.
3. ✅ **Instalador Windows (Inno)** — `install_windows.bat` (next-next-finish) validado no v0.5.1; Inno/ISCC **removidos** na v0.8.17. ⏳ **MSI WiX v5 + custom actions C#/DTF, sem nenhum `.cmd`** — plano e critérios de aceite em `docs/windows-installer-wix-plan.md` (depende do .NET SDK 8 + `dotnet tool install -g wix`).
4. ✅ **Instalador Linux**: `curl -LsSf https://raw.githubusercontent.com/isaacangello/XeMonitor/main/install.sh | bash` (feito; tags v0.1.0 a v0.5.0 publicadas). **v0.8.0**: install.sh 1.4.0 com autodetect de device, detecção de sessão/libc, install do injetor, banner logout, status real, `--client-only`/`--bridge-only`, driver/kernel check, DTR/RTS confirm, diagnose no tarball, askpass sem polkit, GUI detecta system vs user unit.
5. ⏳ **v0.8.0 release** (validação CachyOS + tag + release)
6. ⏳ **WSL2 + Docker** — TODOs pós-v0.8.0

## Comandos
```cmd
:: Compilar tudo (exe Windows + bridge Linux) e rodar testes
cargo build --release
cargo test
make test-rust               :: entrypoint + serial PTY + stdio (target/release)

:: Bridge Rust (instalado em /usr/local/bin pelo make install)
make test-integration       :: serial PTY + TCP/systemd-user isolado (sem hardware)
make test-vm                :: reboot real user/system em VM (QEMU/KVM, baixa Debian cloud)
make rust                   :: cargo build --release (bridge + cliente Rust)
make test-rust              :: cargo test + testes de integração contra target/release

:: Rodar o app via TCP bridge (Windows)
run_bridge.bat              :: USB attach (se preciso) + bridge (Alpine/Arch) + xemonitor
stop_bridge.bat             :: encerrar tudo
status_bridge.bat           :: status

:: Rodar direto (sem bridge)
zig-out\bin\xemonitor.exe --tcp 127.0.0.1:9000
zig-out\bin\xemonitor.exe --port COM4 --winapi
zig-out\bin\xemonitor.exe --stdin

:: Bridge manual no WSL (Alpine/OpenRC)
scripts\bridge_ctl.bat status
scripts\bridge_ctl.bat start
scripts\bridge_ctl.bat stop
scripts\bridge_ctl.bat enable
scripts\bridge_ctl.bat ch341       :: garante driver ch341 + /dev/ttyUSB0

:: Bridge manual no WSL (Arch/systemd, fallback legacy)
wsl -d Arch -u root systemctl start xemonitor-bridge
wsl -d Arch -u root systemctl status xemonitor-bridge

:: Bridge manual no CachyOS (unit systemd de usuário)
systemctl --user start xemonitor-bridge
systemctl --user status xemonitor-bridge
journalctl --user -u xemonitor-bridge -f

:: Linux host (CachyOS) — entrypoint padrão
./run_xemonitor.sh              :: bridge systemd-user (uucp/dialout efetivo, sem sudo) + GUI
./run_xemonitor.sh --system     :: bridge systemd-system (root, exige sudo -n) + GUI
./run_xemonitor.sh --source serial --device /dev/ttyUSB0  :: serial direta + GUI
./run_xemonitor.sh --fake-scan 400 --bridge-only  :: teste via systemd-user, sem serial física
./run_xemonitor.sh --no-enable  :: desativa autostart; --enable reativa (ambos persistidos)
./stop_xemonitor.sh             :: para GUI + cliente + bridge (user unit)
./stop_xemonitor.sh --system    :: para bridge system unit (root)
./status_xemonitor.sh           :: status completo (system + user units, GUI, cliente, serial, grupos)

:: Docker (tarefa agendada 'init Docker WSL' cuida no boot/logon)
wsl -d Alpine -u root systemctl status docker
```

## Ambiente
- Zig **0.16.0** em `C:\zig\zig-x86_64-windows-0.16.0\` (Windows); **0.16.0** no WSL; CachyOS (dev/teste Linux)
- libserialport em `C:\msys64\ucrt64\`
- WSL2 distro **Alpine** (nome: `Alpine`, **OpenRC**, **musl**) - padrão; **Arch** (nome: `Arch`) mantido como fallback legacy, systemd rodando, Docker ativo
- **NOME DA DISTRO WSL É FIXO: `Alpine`** (não inventar `XeMonitor` nem outro). O instalador MSI importa o
  miniroot com **esse nome** e o `bridge_ctl.bat` usa `distro=Alpine`. **Não** renomear sem atualizar
  AGENTS.md, READMEs, `bridge_ctl.bat`, MSI e docs juntos. Revisado em 2026-12-12: **ser a distro padrão
  deixou de ser requisito** no fluxo atual — a tarefa `XeMonitor-USB-Attach` aquece a Alpine
  explicitamente (`wsl -d Alpine -- true`, ação 1) antes do `attach --wsl` (ação 2), e o boot a frio
  passou com `archlinux` como padrão. O `attach --wsl` continua sem `--distribution` no usbipd 5.x
  (ver KNOWN_ISSUES #41/#43).
- **CachyOS** (Linux host de dev/teste): Wayland + ydotool (`/run/user/1000/.ydotool_socket`), bridge via **unit systemd de usuário** `~/.config/systemd/user/xemonitor-bridge.service` com `ExecStart=/usr/bin/sg uucp -c '...bridge'` (wrapper dispensa re-login; sessão antiga não herdou grupo `uucp`)
- usbipd em `C:\Program Files\usbipd-win\usbipd.exe` (nem sempre no PATH)
- `gh` (GitHub CLI) em `C:\Program Files\GitHub CLI\gh.exe`
- Git remote: `git@github.com:isaacangello/XeMonitor.git` (SSH)

### CI/CD (GitHub Actions)
- **build-linux**: `ubuntu-22.04` → Rust stable → `cargo build --release` (cliente + bridge + GUI GTK4) → `xemonitor-linux-x86_64.tar.gz` + sha256
- **build-windows**: `windows-latest` → Rust estável (`-p xemonitor --target x86_64-pc-windows-msvc`) → `xemonitor-windows-x86_64.zip` (cliente Windows nativo em Rust, já ativo). Instalador **.msi via WiX v5** = fase planejada (docs/windows-installer-wix-plan.md).
- **release**: `needs: [build-linux, build-windows]` → `ubuntu-22.04` → baixa artifacts → `softprops/action-gh-release@v2` → publica release com ambos artefatos

## Padrão de desenvolvimento (branches) — decidido 2026-12-12
- **`main` é limpa e estável** (ou muito próximo disso): **nunca commitar
  direto na `main`**. Ela só recebe código validado, via merge de
  `develop` (ou de uma branch de feature já aprovada/testada).
- **Toda modificação nova nasce fora da `main`**: em branch de feature
  (`feat/<slug>`, `fix/<slug>` — vida curta, deletada após o merge) ou
  diretamente na **`develop`** (branch de integração, onde o trabalho em
  andamento pode ficar instável).
- Fluxo padrão: `feat|fix/<slug>` → merge em `develop` → (validado)
  merge em `main`. Tags de release (`vX.Y.Z`) sempre a partir da `main`.
- Correção urgente não é exceção à regra: nasce em `fix/<slug>`, valida e
  converte para `main` (e, se preciso, volta para a `develop`).
- Branch antiga de longa duração (ex.: `rust-migration`) **não** é mais o
  fluxo: foi promovida para a `main` por fast-forward em 2026-12-12 e
  deletada. Este worktree (`C:\XeMonitor\XeMonitor`, único) é o checkout
  padrão; trabalho novo sai dele em `develop`/feature.

## Convenções / avisos
- **Não rodar o CLion elevado para testes de injeção**: processo admin não injeta teclas (UIPI) em janelas não-elevadas.
- Bridge executa de `/usr/local/bin/xemonitor-bridge` (cópia feita pelo install script); ao recompilar, rodar install script com `--reinstall` ou re-rodar o install.
- Preferir `logPrint()` (stderr + log datado `xemonitor-YYYY-MM-DD.log`) em vez de `std.debug.print`.
- Logs das 3 vias (stdin/TCP/serial): `[scan] '...'` (conteúdo lido), `[info] injected '...'` e `[info] enter sent` (sucesso do SendInput). Eco cru de byte foi removido — não reintroduzir.
- Ícone de bandeja é **opt-in** (`--tray`); padrão desligado. O ícone usa PowerShell oculto — se o processo for morto com `taskkill /f`, vira órfão (limpar cache `TrayNotify` + reiniciar explorer).
- **Idioma da UI**: `lang=` explícito sempre vence; sem ele, detecta do ambiente (`LC_ALL > LC_MESSAGES > LANG`), com `pt*` → `pt_br` e **todo o resto → `us`** (inglês é o padrão; `diagnose_xemonitor.sh` é bilíngue). Fonte única Rust = `xemonitor_core::lang`; o install/run replicam a mesma regra em shell. Windows usa `CultureInfo.CurrentUICulture` (custom action WiX) / `GetUserDefaultUILanguage` (GUI nativa, fase 2b).
- **`ydotool`/`xdotool` são FALLBACKS** do `uinput` (Wayland → ydotool, X11 → xdotool; só entram se o uinput falhar, ou via `--inject` direto). `uinput` é o injetor principal no Linux; o diagnose deve refletir isso — não exigir os dois.
- **Scans do dia**: `~/.config/xemonitor/xemonitor-scans-<data>.log` (fonte persistente do painel Histórico). "Zerar scans" (GUI/bandeja) arquiva como `xemonitor-scans-<data>.N.log` (N livre) e recria o vazio — **nunca descarta**. Copiar/Exportar entregam só os códigos, sem timestamp (multi-dia no export prefixa a data). `xemonitor-uninstall --purge` apaga a pasta inteira — exportar antes.
- O modo TCP do bridge deve aceitar múltiplas conexões (xemonitor reconecta a cada 2s).
- Validar injeção sem elevado: tarefa agendada com `/rl LIMITED` + wrapper `.cmd` que redireciona stdout/stderr para arquivo; ler o log com a ferramenta read (a saída do terminal corrompe bytes).
- **LEIA `docs/KNOWN_ISSUES.md` antes de "corrigir" um sintoma** — muitos "fixes"
  (DTR/RTS, delay 200ms, by-id vs ttyUSB0, cbSize 40, #include ISPP, parênteses
  em .bat, etc.) são requisitos, não bugs.
- **.bat do repo = ASCII puro + CRLF**: nunca parênteses em strings dentro de
  `if (...)` nem em-dash/UTF-8 multibyte (corrompem o parse do cmd).
- **NÃO usar `nohup` para background do bridge via vhci_hcd** — causa dados
  garviodos ou zero bytes. Usar `setsid` ou foreground. OpenRC
  `command_background="yes"` usa daemonização nativa (não afetado).
- Ver `TODO.md` (plano atual) e `.checkpoint.md` (contexto histórico/pendências).
