# Checklist do instalador Windows (WiX/MSI) — ordem de execução e verificação

> Guia operacional para gerar e testar o instalador Windows do XeMonitor.
> Ordem de precedência: **tudo que é somente-leitura primeiro; nenhuma
> remoção antes do gate de dependências; miniroot validado antes de
> qualquer teste do instalador.** Decisões fechadas em 2026-12-11:
> distro é gerenciada pelo instalador (reimporta se a versão divergir);
> attach USB tentado no install + tarefa de logon; identidade do
> miniroot = `alpine-bridge-<VERSION>.<BRIDGE_BUILD>-x86_64.tar.gz`.

## Princípios

- `VERSION` (raiz) é a fonte única da versão do app/instalador.
- Identidade do bridge = `<VERSION>.<BRIDGE_BUILD>` (`bridge --print-version`),
  contador em `target/.bridge_build` (env `XM_BRIDGE_BUILD` no CI).
  Ver `docs/bridge-versioning.md`.
- Miniroot embarcado é a fonte autoritativa do bridge: **1 miniroot por
  build do bridge**, validado antes do instalador. O instalador nunca
  copia o binário do bridge para a distro.
- Nome da distro WSL é fixo: **`Alpine`** (usbipd só attacha na distro
  padrão — KNOWN_ISSUES #41).

---

## P0 — Miniroot (gate anterior a qualquer teste do instalador)

1. Compilar o bridge musl atual:
   `cargo build --release --target x86_64-unknown-linux-musl -p xemonitor-bridge`
   (confere: `xemonitor-bridge --print-version` → `<VERSION>.<build>`).
2. Gerar o tarball: `scripts/build_miniroot_rust.sh`
   (Docker: importa `alpine-minirootfs`, instala openrc + init script +
   autostart + `wsl.conf` + bridge, exporta
   `alpine-bridge-<VERSION>.<build>-x86_64.tar.gz`, rolling 10 +
   cópia `alpine-bridge-current.tar.gz`).
3. O rootfs já deve nascer com:
   - `/usr/local/bin/xemonitor-bridge` (musl estático)
   - `/etc/init.d/xemonitor-bridge` (OpenRC, LF)
   - `/usr/local/bin/xemonitor-bridge-autostart.sh` (modprobes + softlevel + rc-service/start)
   - `/etc/wsl.conf` → `[boot] command = /usr/local/bin/xemonitor-bridge-autostart.sh`
4. Validar importando sob **nome temporário** (ex.: `XeMonitor-Miniroot-Test`):
   - `bridge --version` / `--print-version` == nome do tarball;
   - `rc-service xemonitor-bridge start` + porta 9000 ouvindo;
   - **soak TCP ≥ 120 s idle sem EOF** (cliente conectado, sem scan) —
     **com sessão `wsl.exe` ancorada** (holder `sleep` em background, ou
     o soak dentro da mesma sessão): sem anchor, a VM desliga por idle
     em ~2–8s e o EOF é falso-negativo (KNOWN_ISSUES #42; a distro de
     teste não tem USB attachado p/ ancorar via usbipd);
   - HTTP 9001 responde; `--fake-scan` entrega `TEST<n>`;
   - terminate/relaunch da distro → bridge volta sozinho (boot command);
   - init script sem CRLF (conferir por contagem de bytes `tr -d '\r'`
     vs `wc -c` — grep com padrão CR costuma vir vazio e dar falso
     positivo).
5. Só então promover a `alpine-bridge-current.tar.gz` (sha256 registrado).
   Geração validada 2026-12-11: `alpine-bridge-0.8.20.042-x86_64.tar.gz`
   (base `alpine-minirootfs-3.25.0`, 6.121.997 bytes, bridge
   `0.8.20.042` — contagem semeada do 041 do Linux, ver
   `docs/bridge-versioning.md`), sha256
   `B6598F32E9C34E5FE9EF57495CC487120AF4D2303889CADCE59C3A5EAFF950A3`;
   soak 130s OK com holder, `/health` OK, relaunch OK, LF OK.

**Gate de build:** `packaging/windows/wix/build_msi.ps1` recusa gerar o
MSI se a versão do tarball ≠ `VERSION`.

---

## Runtime do instalador (ordem de precedência)

### Fase 0 — Pré-voo (somente leitura, zero efeitos)
- Inventário: Uninstall MSI (ProductCode) + Inno legado, arquivos em
  `{app}`, tarefas `XeMonitor-*`, `%APPDATA%\xemonitor`
  (conf/logs/scans), distro `Alpine` registrada?.
- Dependências: Windows x64, elevado, .NET Framework 4.8
  (`NDP\v4\Full` Release ≥ 528040), WSL2 funcional, `usbipd.exe`
  presente, disco ≥ 1 GB livre (VHDX do WSL).
- **Dependência faltando?** Rode antes do MSI
  `packaging/windows/install_prerequisites.ps1` (auto-elevado,
  idempotente; `-NoElevate` só verifica): instala winget (App
  Installer), WSL2 (`wsl --install --no-distribution`) e usbipd-win
  (via winget + serviço Automatic). O MSI **só verifica** essas
  dependências no `PreflightChecks` e aborta se faltarem — ele não as
  instala. Se o script pedir reboot ou instalação pela Microsoft
  Store, faça o passo e rode-o de novo (exit `2` = ação manual
  pendente). O script **não** instala a distro Alpine nem o
  XeMonitor: isso continua sendo papel do MSI.
- Scanner CH340: apenas informativo (bridge fica em retry).
- **Falha bloqueante → aborta sem tocar no sistema** (log em
  `%ProgramData%\XeMonitor\install-actions.log`).

### Fase 1 — Remover o anterior
- Parar `xemonitor`/`xemonitor-gui` → remover tarefas → desinstalar MSI
  por ProductCode / Inno `unins*` → limpar resíduos em `{app}`.
- **Preservar por padrão:** `%APPDATA%\xemonitor` e a distro Alpine
  (só sai com `REMOVEWSLDATA=1` explícito no desinstall).

### Fase 2 — Arquivos (transação MSI)
- Binários, 60 DLLs GTK4 (fecho completo — `zlib1.dll` incluso),
  scripts, miniroot em `{app}\miniroots\`. Conferir sha256 do miniroot.

### Fase 3 — WSL (configurar, não montar)
- Distro ausente **ou** `bridge --print-version` da distro ≠ identidade
  embutida no MSI → matar clientes, `wsl --unregister Alpine`, import
  do tarball validado.
- Copiar init/autostart para dentro da distro (**aspas simples** no
  `cp` via `sh -c` — aspas duplas quebram com espaços em
  `Program Files`), `rc-update add`, regravar `/etc/wsl.conf`
  idempotente, subir o bridge via autostart.
- **Gate:** `pidof xemonitor-bridge` + `--print-version` esperado no log.

### Fase 4 — Windows: tarefas + conf
- `XeMonitor-USB-Attach` (logon, Highest) →
  `usbipd.exe attach --wsl --hardware-id 1a86:7523` (nunca GUID).
- `XeMonitor-App` (logon, Limited — UIPI) → `xemonitor-gui.exe` direto.
- `WriteConf`: `client_path={app}\xemonitor.exe`, `lang` detectado,
  `auto_start=true`, portas 9000/9001 (preserva chaves do usuário).

### Fase 5 — Attach USB
- Tentativa já no install (CA não-bloqueante após o import) + tarefa da
  Fase 4 nos próximos logins. Conferir `/dev/ttyUSB0` na distro.
- Scanner ausente = aviso não-bloqueante (bridge completa ao plugar).

### Fase 6 — Verificação funcional (dentro → fora)
1. Na distro: processo, 9000/9001 escutando (`ss`/`/proc/net/tcp`), fd tty.
2. Cliente real: log `connected` + **soak idle 60–120 s sem EOF**
   (não usar `Test-NetConnection` repetido — perturba as sessões).
   **Sem holder, com o USB attachado**: resultado 2026-12-11 — o proxy
   usbipd **não** ancora (VM cai ~8 s após a última sessão, #42). O
   anchor de produção é a **sessão-pipe do modo direto** (GUI →
   `bridge --stdio --http` + cliente `--stdin`): soak 75 s+ sem holder,
   mesmos PIDs, health 200. Bridge único na distro (`pidof` = 1) e fd
   da serial abertos pelo bridge do pipe.
3. GUI pela tarefa: janela abre, sobe o cliente sozinha pelo
   `client_path`; também testar com PATH sem `C:\msys64`.
4. Lab: `--fake-scan` → log `[scan]`/`injected`/`enter sent` e texto no
   editor focado. Campo: scan físico do usuário.

### Fase 7 — Desinstalação (testar simétrica)
- Processos/tarefas/`{app}` removidos; distro e dados preservados por
  padrão (`REMOVEWSLDATA` explícito remove a distro).
- Matriz de upgrade (2026-12-11): install limpo → reinstall do mesmo
  MSI (maintenance: tarefas sobrevivem) → major upgrade com build novo
  (ARP=1, tarefas/hash íntegros). Ver KNOWN_ISSUES #43.
- **Teste de reinicialização** (boot/logon a frio): ver
  `docs/restart-test-protocol.md` (`verify_after_reboot.ps1 -Phase Pre/Post`).

---

## Lições que os gates acima codificam (não reintroduzir)

- SFXCA/DTF falha com `0x80131700` sem .NET 3.5 → custom actions são
  **exe auxiliar net48** (`InstallActions`), nunca DTF.
- Custom actions **impersonadas** (contexto do usuário): WSL é por
  usuário; como SYSTEM o import falha e o `%APPDATA%` é o errado.
- Saída do `wsl.exe`: decodificar por **bytes crus** com detecção
  UTF-16LE/UTF-8 (`DecodeAuto`) — forçar `StandardOutputEncoding=Unicode`
  quebra a saída de comandos *da distro* (`--print-version` vem UTF-8 e
  lia `''`/`'?????'`); remover `\0` ao procurar `Alpine` em `--list`.
- OpenRC no WSL para no runlevel `sysinit`: serviço habilitado não
  sobe sozinho → no fallback TCP o boot é garantido pelo `[boot]
  command`; no modo direto o boot só faz prep (modprobes).
- Leitura de pipes (`stdout`+`stderr`) sempre async.
- Tarefa de logon via COM: `TASK_TRIGGER_LOGON` = **9** (1 é TimeTrigger
  e nunca dispara — bug real #43); `StartWhenAvailable`,
  `RestartOnFailure`, `ExecutionTimeLimit=PT0S` (o padrão de 3 dias
  mataria a GUI), baterias liberadas. XML conferido pós-install.
- Builds com a mesma `ProductVersion`: `AllowSameVersionUpgrades="yes"`
  senão acumulam produtos side-by-side no ARP (#43). `RemoveAll` só em
  uninstall de verdade: `REMOVE="ALL" AND NOT UPGRADINGPRODUCTCODE`.
- VM WSL desliga por idle segundos após a última sessão `wsl.exe`;
  `[boot] command` terminado não ancora nada → soak/validação TCP do
  Windows exige holder; em produção o anchor é a sessão-pipe do modo
  direto — KNOWN_ISSUES #42.
- Bridge órfão pós-crash da GUI: pidfile `xemonitor-pipe.pids` (reap com
  checagem de imagem) + `pkill` pré-spawn na distro = bridge único;
  dois bridges dividem os bytes da serial.
- Contador do bridge é estado local por máquina (`target/.bridge_build`
  gitignored): semear do último valor conhecido (tarball/doc) ao trocar
  de máquina, senão a identidade regride (041 do Linux → 042).
- CAs de configuração (Import/Attach/agendamento) são **idempotentes**:
  rodam também em repair/maintenance (`NOT REMOVE`), nunca no uninstall.
  `NOT Installed` nelas fez um reinstall virar maintenance e terminar sem
  a tarefa USB (clean-room 2026-12-12). `WriteConf` fica `NOT Installed`
  para não sobrescrever um `transport=tcp` manual em repair.
- Agendamento **falha alto**: `Return="check"` + `Main` retorna 1 +
  assert pós-registro (`GetTask`). Engolir erro de tarefa = install "OK"
  sem scanner após o reboot.
- Tarefa criada por CA **impersonada** nunca com `RunLevel=Highest`:
  o token impersonado herda o lançamento do MSI — elevado só quando
  quem instala lança elevado; no duplo clique interativo vem **não
  elevado** e o `RegisterTaskDefinition` HIGHEST falha com
  `E_ACCESSDENIED` (2026-12-12). Ambas as tarefas são `Limited`
  (o `usbipd attach` funciona não elevado — serviço faz a parte
  privilegiada). **Testar sempre o caminho interativo**, não só o
  `msiexec` elevado dos scripts.
- Tarefa USB com **duas ações sequenciais**: (1) `wsl -d Alpine -- true`
  aquece a VM; (2) `usbipd attach --wsl --hardware-id 1a86:7523`. Sem
  warm-up, o attach no logon falhava (`Result=1`, CH340 `Shared`) com a
  distro padrão parada; health 200 + bridge no ar era falso positivo sem
  `/dev/ttyUSB0` dentro da Alpine — o `verify_after_reboot.ps1` checa o
  tty nas fases Pre e Post. A GUI também espera o tty antes de lançar o
  bridge (bridge deviceless não escaneia).
- `ARPPRODUCTICON=XeMonitorExe.ico` para o ícone do produto no ARP
  (Programas e Recursos); sem isso aparece o ícone genérico do MSI.
