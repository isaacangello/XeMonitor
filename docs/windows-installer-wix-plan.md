# PLANO — Instalador Windows via WiX (MSI) — para executar no Windows

> Salvo em 2026-12-07 a pedido do usuário (executar quando estiver no
> Windows real). Substitui Inno Setup + TODOS os .cmd/.bat do deploy
> (install_windows.bat, wsl_timeout.ps1, install_autostart.bat,
> uninstall_autostart.bat — o bridge_ctl.bat sobrevive como ferramenta
> manual de console, sem vínculo do instalador).

## Objetivo
Instalador **livre, sem nenhum script .cmd**, que configura o sistema:
cliente Rust (`xemonitor.exe`), import do **miniroot** no WSL, tarefa
agendada de **attach usbipd** (CH340 no logon), conf em `%APPDATA%`,
atalhos e desinstalação limpa.

## Ferramenta escolhida
**WiX v5 (MSI)** — `dotnet tool install --global wix` (roda no Windows
e no CI). Custom actions em **C# (DTF)** compiladas junto. NSIS é o
plano B (plugins de serviço/tarefa; `makensis` roda no Linux).

## Pacote (Fontes do MSI)
| Arquivo | Destino |
|---|---|
| `target/release/xemonitor.exe` (cliente Rust, SendInput — build local, ver `windows-build.md`) | `{app}` |
| `packaging/windows/miniroots/alpine-bridge-current.tar.gz` (bridge Rust musl no WSL) | `{app}\miniroots` |
| `openrc/xemonitor-bridge`, `systemd/xemonitor-bridge.service` | `{app}` (p/ o import no WSL) |
| `scripts/bridge_ctl.bat` | `{app}\scripts` (console manual) |
| `assets/xemonitor.ico` | `{app}` |

## Custom Actions (C#, sem shell)
1. **ImportWSLDistro** (deferred, system): `wsl --import XeMonitor
   <C:\ProgramData\XeMonitor\wsl> {app}\miniroots\alpine-bridge-current.tar.gz`
   + validação `wsl -d XeMonitor -u root /usr/local/bin/xemonitor-bridge --version`
   (idempotente: se a distro existe, pula ou atualiza o binário via `wsl cp`).
2. **ScheduleUsbAttach** (deferred): cria a tarefa agendada
   `XeMonitor-USB-Attach` (logon) executando
   `usbipd bind --all` + `usbipd attach --wsl --hardware-id 1a86:7523`
   via `schtasks /create ... /sc onlogon` **a partir do C#**
   (ou Task Scheduler COM interop — sem cmd visível).
3. **WriteConf** (deferred): grava
   `%APPDATA%\xemonitor\xemonitor-gui.conf` com as chaves que o cliente
   realmente lê (`read_conf` em `crates/xemonitor-gui/src/main.rs`):
   `tcp_host=127.0.0.1`, `tcp_port=9000`, `http_port=9001`,
   `client_path={app}\xemonitor.exe`, `auto_start=true`,
   `lang=` — detecção automática: `CultureInfo.CurrentUICulture`;
   `pt-BR` → `pt_br`, qualquer outro → `us`. Um `lang=` válido já
   existente é preservado (update-or-append). Em sistemas em inglês o
   XeMonitor instala em inglês por padrão.
   NOTA: `server_mode=wsl`/`tray_enabled` (plano original de 2026-12-07)
   **não** são lidos pelo código atual — a GUI ignora chaves desconhecidas
   sem descartá-las; só as escreva se um recurso voltar a usá-las.
4. **RemoveAll** (uninstall): para o cliente (taskkill), remove tarefa,
   `wsl --unregister XeMonitor` **com prompt de confirmação**
   (só se o usuário marcar a checkbox "remover dados do leitor no WSL").

## UI (MSI standard)
- WelcomeDir → Features (Cliente ✓, WSL bridge ✓) → ProgressBar
- Checkbox de uninstall p/ remover a distro WSL
- Nenhum .cmd em nenhuma etapa; saída = `XeMonitor-0.8.17-setup.msi`

## CI (release.yml)
- Job Windows vira: `dotnet tool install wix` → `wix build` → artifact
  `XeMonitor-<ver>-setup.msi` (pode até migrar o build do .msi p/ o job
  Linux, já que o WiX v5 é cross-platform — manter no Windows por causa
  das custom actions C#/DTF que referenciam assemblies do Windows).
- O tarball Linux e o .msi vão para a release juntos.

## Critérios de aceite
1. Instalar num Windows limpo: cliente + distro WSL + tarefa criados,
   scan injeta em bloco de notas (usbipd attach no logon)
2. Reparo: reiniciar a tarefa/`wsl -d XeMonitor --exec
   /usr/local/bin/xemonitor-bridge` religa o leitor sem reinstalar
3. Desinstalar: remove tudo (com a checkbox) sem deixar tarefa órfã
4. Nenhum `.cmd`/`.bat` executado pelo instalador

## Notas de migração
- `install_windows.bat`/`wsl_timeout.ps1`/`install_autostart.bat`/
  `uninstall_autostart.bat` são removidos NESTE passo (o WiX cobre tudo).
- O cliente Windows GUI (fase 2b) entra como feature separada no MSI
  quando existir (`xemonitor-gui.exe` Rust/GTK — GTK runtime no Windows
  é o desafio; alternativa: tray-only via Win32 no cliente). A GUI nativa
  deve usar `GetUserDefaultUILanguage` (fallback: `us`), a mesma regra do
  `xemonitor-core::lang::detect` — `lang=` explícito sempre vence.
