# PLANO — Instalador Windows via WiX (MSI) — para executar no Windows

> Salvo em 2026-12-07 a pedido do usuário (executar quando estiver no
> Windows real). Substitui Inno Setup + TODOS os .cmd/.bat do deploy
> (install_windows.bat, wsl_timeout.ps1, install_autostart.bat,
> uninstall_autostart.bat — o bridge_ctl.bat sobrevive como ferramenta
> manual de console, sem vínculo do instalador).
>
> **Atualizado em 2026-12-11** com as decisões fechadas com o usuário
> (ver "Decisões fechadas" abaixo). O espírito continua o mesmo: **o que o
> Inno fazia por script .cmd agora é feito pelo próprio instalador** — e a
> razão de ser do WiX é exatamente essa: os .cmd nunca ficaram estáveis
> (KNOWN_ISSUES #8, #13, #14, #22 são todos sobre quoting/CRLF/parse do
> cmd). Nada de `.cmd`/`.bat`/`.ps1` em nenhuma etapa do MSI.

## Decisões fechadas (2026-12-11)
| # | Decisão |
|---|---|
| 1 | **Runtime GTK4 empacotado** (opção A1): o MSI leva as DLLs do msys2 ucrt4 (~30 MB) para a GUI nova rodar em qualquer Windows limpo |
| 2 | **Distro WSL se chama `Alpine`** — nome **fixo** (o `usbipd attach --wsl` só attacha na distro padrão; ver KNOWN_ISSUES #41). **Não** usar `XeMonitor` |
| 3 | O instalador **detecta e remove** a instalação Inno antiga antes de instalar |
| 4 | A **GUI é instalada por padrão** (é o app principal no Windows) |
| 5 | Tarefas agendadas criadas por **COM (Task Scheduler)**, não por `schtasks.exe` — evita a linha de comando que era a fonte da instabilidade |
| 6 | Tarefas apontam para **executáveis** (`usbipd.exe`, `xemonitor-gui.exe`), nunca para `start_*.cmd` |
| 7 | O bridge **não precisa de tarefa no Windows**: sobe como serviço OpenRC dentro da própria distro (`rc-update add xemonitor-bridge default`) |

## Objetivo
Instalador **livre, sem nenhum script .cmd**, que configura o sistema:
cliente Rust (`xemonitor.exe`), GUI (`xemonitor-gui.exe` + runtime GTK4),
import do **miniroot** no WSL, attach do CH340 por usbipd no logon, conf em
`%APPDATA%`, atalhos e desinstalação limpa.

## Ferramenta escolhida
**WiX v5 (MSI)** — `dotnet tool install --global wix` (roda no Windows
e no CI). Custom actions em **C# (DTF)** compiladas junto. NSIS é o
plano B (plugins de serviço/tarefa; `makensis` roda no Linux).

## Pacote (Fontes do MSI)
| Arquivo | Destino |
|---|---|
| `target/release/xemonitor.exe` (cliente Rust, SendInput — build local, ver `windows-build.md`) | `{app}` |
| `target/release/xemonitor-gui.exe` (GUI Rust/GTK4 — app principal no Windows) | `{app}` |
| runtime GTK4 (fecho de DLLs de `C:\msys64\ucrt64\bin`, ver passo 3) | `{app}\gtk` |
| `packaging/windows/miniroots/alpine-bridge-current.tar.gz` (bridge Rust musl no WSL) | `{app}\miniroots` |
| `openrc/xemonitor-bridge`, `systemd/xemonitor-bridge.service` | `{app}` (p/ o import no WSL) |
| `scripts/bridge_ctl.bat` | `{app}\scripts` (console manual — **o instalador não o chama**) |
| `assets/xemonitor.ico` | `{app}` |

> **Runtime GTK4:** a GUI nova roda no Windows sobre as DLLs do msys2. Num
> Windows limpo elas não existem — daí a opção A1 (empacotar). A lista é o
> fecho de dependências do `xemonitor-gui.exe` (computado com `ldd` no
> msys2 e conferido contra as DLLs que o processo realmente carrega).

## Custom Actions (C#/DTF, sem shell — nada de .cmd/.bat/.ps1)
1. **DetectAndRemoveInno** (antes de InstallFiles): se existir
   `%ProgramFiles%\XeMonitor\unins00*.ex`, roda-o com
   `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` (é o desinstalador deles, não um
   script nosso) e remove as tarefas `XeMonitor-USB-Attach`, `XeMonitor-Bridge`,
   `XeMonitor-App` e `XeMonitor-Bridge-Watchdog` via COM. Sem isso o `MajorUpgrade`
   do MSI não remove a instalação antiga (UpgradeCode diferente).
2. **ImportWSLDistro** (deferred, system): `wsl --import Alpine
   <C:\ProgramData\XeMonitor\wsl> {app}\miniroots\alpine-bridge-current.tar.gz`
   + validação `wsl -d Alpine -u root /usr/local/bin/xemonitor-bridge --version`
   (idempotente: se a distro existe, pula ou atualiza o binário).
   **O nome é `Alpine`, não `XeMonitor`** — ver KNOWN_ISSUES #41.
   Depois, dentro da distro: `rc-update add xemonitor-bridge default` para o
   bridge subir sozinho com a distro (dispensa tarefa no Windows).
3. **ScheduleUsbAttach** (deferred): tarefa de logon `XeMonitor-USB-Attach` criada
   por **COM (`Schedule.Service`)**, cuja ação é o **executável**
   `C:\Program Files\usbipd-win\usbipd.exe` com os argumentos
   `attach --wsl --hardware-id 1a86:7523` (por VID:PID — GUID persistido pode
   apontar outra instância do CH340; ver #41).
4. **ScheduleApp** (deferred): tarefa de logon `XeMonitor-App` (COM, `/rl LIMITED`
   — UIPI) cuja ação é `{app}\xemonitor-gui.exe` direto, **sem wrapper .cmd**.
5. **WriteConf** (deferred): grava
   `%APPDATA%\xemonitor\xemonitor-gui.conf` com as chaves que o código
   realmente lê (`read_conf` em `crates/xemonitor-gui/src/main.rs`):
   `tcp_host=127.0.0.1`, `tcp_port=9000`, `http_port=9001`,
   `client_path={app}\xemonitor.exe` (**hoje vazio na máquina do usuário e é o que
   impede a GUI de subir o cliente**), `auto_start=true`,
   `lang=` — detecção automática: `CultureInfo.CurrentUICulture`;
   `pt-BR` → `pt_br`, qualquer outro → `us`. Um `lang=` válido já
   existente é preservado (update-or-append).
   NOTA: `server_mode=wsl`/`tray_enabled` (plano original de 2026-12-07)
   **não** são lidos pelo código atual — a GUI ignora chaves desconhecidas
   sem descartá-las; só as escreva se um recurso voltar a usá-las.
6. **RemoveAll** (uninstall): para o cliente e a GUI, remove as tarefas,
   `wsl --unregister Alpine` **com prompt de confirmação**
   (só se o usuário marcar a checkbox "remover dados do leitor no WSL").

## UI (MSI standard)
- WelcomeDir → Features (Cliente ✓, **GUI** ✓, WSL bridge ✓) → ProgressBar
- Checkbox de uninstall p/ remover a distro WSL
- Aviso claro de que a distro WSL se chama **`Alpine`** (nome fixo — ver #41)
- Nenhum .cmd em nenhuma etapa; saída = `XeMonitor-<ver>-setup.msi`

## Toolchain já validada nesta máquina (2026-12-10)
- WiX **5.0.0** via `dotnet tool install --global wix --version 5.0.0`
  (a **v7 exige aceitar a EULA do OSMF** — estamos na v5 por isso);
- .NET SDK **8.0.428** + extensão `WixToolset.UI.wixext` **5.0.0** no cache
  (`wix extension add -g WixToolset.UI.wixext/5.0.0` — a 7.0.1 é
  incompatível com o WiX v5);
- `packaging/windows/wix/` já gera um MSI de 5,6 MB (instala/desinstala
  testados) — falta ligar as custom actions acima;
- build do cliente/GUI: `docs/windows-build.md` (rustup gnu + GCC msys2;
  `PATH` do ucrt64 é obrigatório, senão `ld returned 53`).

## CI (release.yml)
- Job Windows vira: `dotnet tool install wix --version 5.0.0` → build das
  custom actions → `wix build` → artifact `XeMonitor-<ver>-setup.msi`
  (mantém no Windows por causa das custom actions C#/DTF, que referenciam
  assemblies do Windows).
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
