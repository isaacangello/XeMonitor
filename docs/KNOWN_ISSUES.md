# KNOWN_ISSUES — problemas já diagnosticados (NÃO re-resolver)

Este arquivo cataloga problemas encontrados e **já resolvidos/diagnosticados**
no XeMonitor. O objetivo é evitar que agentes/desenvolvedores novos percam
tempo re-descobrindo a causa raiz ou "corrijam" uma correção que já é
necessária. Se um sintoma reaparecer, consulte primeiro esta lista.

> Antes de mexer em qualquer um destes pontos, **leia a issue completa**.
> Muitos "fixes" são requisitos de hardware/driver, não bugs a remover.

---

## 1. Serial — DTR/RTS obrigatório (Honeywell 1900)
- **Sintoma**: o bridge lê **zero bytes** do scanner em `/dev/ttyUSB0`, mesmo
  com o scanner bipando/acendendo (lê o código).
- **Causa raiz**: o Honeywell 1900 em modo serial **só transmite com
  DTR+RTS ativos**. Sem eles, a serial fica muda.
- **Fix (não remover)**: `src/bridge.zig` `configureSerial` faz
  `ioctl(TIOCMBIS)` com `TIOCM_DTR | TIOCM_RTS` **após** o `tcsetattr`.
- **Refs**: AGENTS.md (DTR/RTS obrigatórios), checkpoint 2026-08-15/08-29.

## 2. Serial — delay entre acionar DTR/RTS e leitura
- **Sintoma**: mesmo com DTR/RTS ativos, o scan não saía (bridge mudo).
- **Causa raiz**: o driver `ch341-uart` não aplicava as modem lines a tempo
  (`TIOCMGET` mostrava `0x20`, sem DTR/RTS).
- **Fix (não remover)**: `sleepNs(200ms)` entre o `TIOCMBIS` e o `TIOCMGET`
  em `configureSerial`. Teste definitivo: `sleep(1s)` em python lia o scan
  limpo a 115200; o fix de 200ms no bridge confirmou o mesmo resultado.

## 2b. Serial — constante TIOCM_BIS trocada (0x5417 = TIOCMBIC/clear)
- **Sintoma**: bridge logava `DTR+RTS nao confirmados (status=0x20)` e o
  scanner **nunca transmitia** (zero bytes), mesmo com o delay 200ms presente.
- **Causa raiz**: em `src/bridge.zig` a constante estava
  `TIOCM_BIS = 0x5417`, mas **0x5417 é TIOCMBIC (clear bits)**, não TIOCMBIS.
  O `ioctl` então **LIMPAVA** DTR/RTS em vez de setá-los. Como o ch341 já
  seta DTR/RTS no `open()` (baseline `0x26`), o ioctl errado derrubava as
  linhas (`0x20`, só CTS) e o Honeywell ficava mudo.
- **Fix (não reverter)**: `TIOCM_BIS = 0x5416` (TIOCMBIS, set bits).
  Prova empírica (2026-09-09, CachyOS/ch341 nativo):
  - `ioctl 0x5416` com DTR|RTS → `TIOCMGET` = `0x26` (DTR,RTS,CTS) ✓
  - `ioctl 0x5417` com DTR|RTS → `TIOCMGET` = `0x20` (só CTS) ✗
  - Bridge com `0x5416` loga `DTR+RTS: ok (status=0x26)` e o scan físico
    volta a funcionar (`6971695581003`, `7898567704461` → injected + enter).
- **Anti-regra**: não "corrigir" a constante `0x5416` p/ `0x5417` acreditando
  que é só um número. Conferir `asm-generic/ioctls.h`:
  `TIOCMBIS=0x5416` (set), `TIOCMBIC=0x5417` (clear).

## 3. WSL Alpine — udev NÃO roda, `/dev/serial/by-id/` nunca existe
- **Sintoma**: instalador gravava um caminho **by-id fixo** em
  `/etc/xemonitor/device`; o bridge tentava abrir device inexistente →
  zero bytes.
- **Causa raiz**: o daemon udev **não roda no WSL2**. O symlink
  `/dev/serial/by-id/...` é criado pelo udev userspace, que está inativo.
  Quem cria o `/dev/ttyUSB0` é o kernel `vhci` (usbipd).
- **Fix**: `install_windows.bat` resolve o device **real dentro do Alpine**
  (by-id se existir, senão `/dev/ttyUSB0`). Regra udev em
  `packaging/windows/udev/60-persistent-serial.rules`.

## 4. Driver CH340 no Windows — erro 31 / AccessDenied (NÃO RESOLVIDO)
- **Sintoma**: `SetCommState` erro 31, libserialport AccessDenied, PuTTY erro 5.
- **Status**: **contornado** pelo TCP bridge WSL2 (o Windows não toca na serial).
  O driver CH340 do Windows continua corrompido.
- Se um dia voltar ao acesso direto, é preciso reinstalar/diagnosticar o driver.

## 5. Serial — "1 byte lixo por scan" → Causa: nohup + vhci_hcd (RESOLVIDO)
- **Sintoma**: o bridge recebe **1 byte lixo por scan** (hex `ED/EC/E2/CD/89`)
  ou **zero bytes** com device `/dev/ttyUSB0`, mesmo DTR/RTS ativos.
- **Causa raiz**: `nohup` com redirecionamento de stdout/stderr para arquivo
  (`nohup bridge > /tmp/log 2>&1 &`) causa corrupção de dados via vhci_hcd.
  O bridge em **foreground** ou via **`setsid`** funciona perfeitamente
  (leitura limpa `7898567704461\r\n`).
- **Fix**: usar `setsid` em vez de `nohup` para background:
  `setsid /usr/local/bin/xemonitor-bridge --tcp-port 9000 < /dev/null > /dev/null 2>&1 &`
  - OpenRC `command_background="yes"` usa daemonização nativa (diferente de
    nohup) — **não afetado**.
  - `bridge_ctl.bat` usa `rc-service start` — **não afetado**.
- **Diagnóstico**: `stty -a` via vhci_hcd mostra "Not a tty" e baud 9600
  (default kernel), mas o bridge v0.8.0 com strace em foreground leu dados
  limpos. O `nohup` provoca alguma interação ruim com o vhci_hcd tunnel.
- **Refs**: sessão 2026-09-03, teste com strace vs nohup vs setsid.

## 5b. Serial — DTR/RTS status 0x20 é cosmético (vhci_hcd)
- **Sintoma**: `TIOCMGET` retorna `status=0x20` (apenas CTS), sem DTR nem RTS,
  mesmo após `TIOCMBIS` com `TIOCM_DTR | TIOCM_RTS`.
- **Causa raiz**: o vhci_hcd (USB/IP tunnel) não reflete DTR/RTS no
  `TIOCMGET`. O scanner Honeywell 1900 **transmite normalmente** — o fix
  de `TIOCMBIS` + `sleep(200ms)` continua obrigatório.
- **Fix**: nenhum (cosmético). Não remover `ioctl(TIOCMBIS)` do bridge.
- **Refs**: sessão 2026-09-03, teste com `dtr_test` C (DTR=1 RTS=1 CTS=1)
  vs bridge (status=0x20) — ambos funcionam.

## 5c. Serial — teste C com CSTOPB corrompe estado do vhci_hcd
- **Sintoma**: programa C que configura `CSTOPB` (2 stop bits) na serial via
  vhci_hcd corrompe o estado — bridge passa a ler bytes garviodos mesmo após
  `usbipd detach/reattach`.
- **Causa raiz**: o vhci_hcd parece reter configuração termios entre sessões
  de detach/reattach. Somente **reload do módulo vhci_hcd** (`rmmod/modprobe`)
  ou **replug físico** do CH340 resolve.
- **Fix**: não usar `CSTOPB` em testes C. Se corromper: `rmmod vhci_hcd && modprobe vhci_hcd`
  ou reconectar fisicamente o CH340.
- **Refs**: sessão 2026-09-03, teste `dtr_test.c` com `CSTOPB`.

## 6. Windows — SendInput `INPUT` = 40 bytes no x64
- **Sintoma**: `SendInput` retorna 0.
- **Causa raiz**: o union interno usa `MOUSEINPUT` (32 bytes), então `INPUT`
  no x64 tem **40 bytes**. `cbSize` incorreto faz `SendInput` falhar.
- **Fix**: `cbSize` correto (40) em `src/main.zig` (struct `w`).
- **Diagnóstico**: `GetLastError()` em `w.last_sendinput_error`.

## 7. Windows — UIPI: SendInput Médio→Elevado é bloqueado
- **Sintoma**: `SendInput` retorna 0 se o alvo é de integridade maior.
- **Regra**: xemonitor e o editor alvo devem rodar em integridade **Média**
  (não elevados). Validar injeção sem elevar: tarefa `/rl LIMITED` + wrapper
  `.cmd` que redireciona stdout/stderr para arquivo.

## 8. `.bat` — parênteses em strings dentro de blocos + UTF-8 multibyte
- **Sintoma**: `cmd : . foi inesperado neste momento.`
- **Causa raiz** (duas):
  - `(`/`)` dentro de mensagens em blocos `if (...) ( ... )` corrompem o parse.
  - em-dash UTF-8 (`—`, bytes 0xE2 0x80 0x94) corrompe o parse porque o cmd
    lê .bat em codepage OEM (não UTF-8).
- **Fix/regra**: **todos os `.bat` devem ser 100% ASCII**, sem parênteses
  dentro de strings em blocos. (Verificado com scan por bytes > 127.)
- **Atenção**: parênteses no `:log` NÃO são a causa da anomalia de log
  intercalado (ver issue 16).

## 9. Build — AccessDenied ao recompilar (arquivo travado)
- **Sintoma**: `zig build` falha: `unable to update file ... AccessDenied`
  em `zig-out\bin\xemonitor.exe`.
- **Causa**: o `xemonitor.exe` anterior ainda está rodando (trava o arquivo).
- **Fix**: `taskkill /F /IM xemonitor.exe` antes de recompilar (e
  `xemonitor-gui.exe`).

## 10. Inno Setup — `#include` de texto puro NÃO define macro
- **Sintoma**: `#include "VERSION"` (arquivo com só `0.8.1`) falha com
  "Expression expected" ou "Text is not inside a section".
- **Causa**: o ISPP cola o conteúdo inline; texto puro não vira macro.
- **Fix**: passar a versão via `ISCC /DMyAppVersion=<ver>` (lida do `VERSION`).
  `xemonitor.iss` usa `#ifndef MyAppVersion` com default `0.0.0`.

## 11. Versionamento — drift entre arquivos (CORRIGIDO via VERSION file)
- **Problema**: bridge/exe/gui/iss/bat/CI versionavam separadamente
  (fonte diferente em cada). Esquecia-se de bumpar todos.
- **Fix (v0.8.1)**: `VERSION` na raiz é a **fonte única**. Bumpar =
  editar `VERSION` + `assets/xemonitor.rc` (metadados PE). Ver
  `docs/bridge-versioning.md`. Nunca bumpar binários/iss/bat direto.

## 12. Zig 0.16 — `std.process.argsAlloc` não existe
- **Sintoma**: `tools/scantest.zig` não compila.
- **Nota**: API removida/não-existente no Zig 0.16. Não é bug a corrigir;
  usar outra abordagem para ler argv (ex.: `std.process.Init.args`).

## 13. `.bat` — CRLF obrigatório
- **Sintoma**: `.bat` com LF-só executa **em silêncio** (nada acontece).
- **Fix**: garantir CRLF ao gravar `.bat` (o git converte LF→CRLF ao
  check-out com `core.autocrlf`; cuidado ao escrever via ferramentas que
  gravam LF).

## 14. `.bat` — `goto :main` para pular subrotinas
- **Sintoma**: subrotinas definidas rodam por queda e o `exit /b` encerra
  cedo o script.
- **Fix**: usar `goto :main` no topo para pular as subrotinas (que ficam
  no fim do arquivo).

## 15. GUI Windows — hang com `spawn síncrono` de wsl.exe no main loop
- **Sintoma**: o GUI congela.
- **Causa**: `runBridgeCtl("status")` a cada 1s e `runBridgeCtl("dev")` a
  cada 5s no main loop, ambos com spawn síncrono de wsl.exe/processos.
- **Fix**: status via `portIsOpen("127.0.0.1", tcp_port)` (sem spawn); check
  `dev` migrado para thread (`devCheckWorker`). Nunca spawn síncrono de
  wsl.exe/processos longos no main loop.

## 16. Instalador — log intercalado (processos cmd concorrentes)
- **Sintoma**: `%TEMP%\xemonitor-install.log` com passadas intercaladas e
  "fora de ordem" (2-3 passadas escrevendo no mesmo log).
- **Causa**: execução concorrente de processos cmd no mesmo `.bat`/log.
  Não é o padrão de parênteses do `:log` (teste isolado passou limpo).
- **Status**: não reproduzido de forma controlada. Blindar com lockfile
  single-instance + validar `%DISTRO%` não-vazio no passo 4.

## 17. Linux — `pkill/pgrep -f` casa com o shell invocador
- **Sintoma**: `pkill -f XeMonitor` mata o próprio shell (o pattern aparece
  no cmdline do shell que invoca).
- **Fix**: usar `pkill -x` / `pgrep -x` (nome exato de processo) nos scripts
  `run_xemonitor.sh`/`stop_xemonitor.sh`/`status_xemonitor.sh`.

## 18. Linux — `wl-copy` bifurca processo de fundo (trava o shell tool)
- **Sintoma**: comandos seguintes ficam enfileirados / o shell trava ~120s
  esperando EOF (o `wl-copy` herda o pipe).
- **Fix**: evitar `wl-paste` em pipe composto; usar
  `timeout 5 wl-paste > arquivo` e `pgrep -x`/kill por PID.

## 19. Zig 0.16 — `child.stdin` double-close (panic BADF no copy)
- **Sintoma**: panic `recoverableOsBugDetected` (BADF) ao usar wl-copy.
- **Causa**: Zig 0.16 fecha stdio não-nulo no `wait`; fechar `child.stdin`
  e chamar `wait` = double-close.
- **Fix**: fechar `child.stdin` e setar `child.stdin = null` antes do `wait`.
- Nota: `std.process.run` hardcoda `.stdin=.ignore`; para o wl-copy (lê
  stdin) é obrigatório `std.process.spawn` com `.stdin=.pipe`.

## 20. Build — PNG path no build.zig
- **Sintoma**: `zig build test` quebra (`file_hash FileNotFound`).
- **Causa**: `build.zig` referenciando `Barcode Scanner.png` na raiz, mas o
  arquivo vive em `src\Barcode Scanner.png`.
- **Fix**: usar `src/Barcode Scanner.png` nas 2 linhas (test-png e gui).

## 21. GUI Linux — quote/escaping de heredoc via `sh -c` no Windows
- **Sintoma**: ao copiar conteúdo multi-linha (regra udev) via
  `wsl ... sh -c '...'`, o escaping quebra.
- **Fix**: `packaging/windows/udev/60-persistent-serial.rules` é um **arquivo
  separado** copiado via DrvFS (evita o heredoc/`sh -c`). Não embutir regras
  udev em strings do `.bat`.

## 22. wsl_timeout.ps1 — quoting e LF do argumento sh
- **Problemas resolvidos**: LF normalization do argLine; **quoting externo
  single-quote** em `sh -c '...'` (resolve conflito de aspas com o
  CommandLineToArgvW via ProcessStartInfo); fallback manual se
  `rc-service start` falhar; validação porta 9000 com `ss` **ou** `netstat`
  (Alpine só tem netstat); `mkdir -p /run /run/openrc /run/lock` antes do
  `rc-service`.

## 23. CachyOS — conflito de porta 9000 (unit systemd de sistema legado)
- **Sintoma**: um unit systemd **de sistema** legado respawnava e tomava a
  porta 9000 do unit de usuário (bridge antigo como root, `Restart=always`).
- **Fix**: `systemctl disable --now xemonitor-bridge` (unit de sistema).
  Agora só existe o unit de usuário. Refs: AGENTS.md.

## 24. Tray (Windows) — órfão de PowerShell ao matar com `taskkill /f`
- **Sintoma**: o ícone de bandeja usa PowerShell oculto; matar o processo
  com `taskkill /f` deixa o PS órfão.
- **Fix**: bandeja é **opt-in** (`--tray`, padrão desligado); limpar cache
  `TrayNotify` + reiniciar explorer se órfão.

## 25. musl estático — bridge roda em glibc e musl sem recompilar
- **Nota (não é bug)**: `zig build bridge` linka musl por padrão → o binário
  roda em Arch/CachyOS (glibc) **e** Alpine (musl). Confirmado via `readelf`
  (sem dynamic interpreter).

## 26. Bridge Linux — dois `serialReaderTask` em modo `--http` (hybrid mode)
- **Sintoma**: leituras intermitentes no Linux com `--http` ativo (o modo padrão
  do `run_xemonitor.sh`); aproximadamente 50% dos scans são perdidos — às vezes
  lê, às vezes não lê, independentemente de pausa entre leituras.
- **Causa raiz**: o modo híbrido (`--http`) chamava `spawnSourceTasks` **duas
  vezes** — uma em `runHttpMode` (thread HTTP) e outra em `runTcpMode` (main
  loop). Os dois `serialReaderTask` abriam `/dev/ttyUSB0` simultaneamente e
  competiam pelos bytes. Os bytes de cada scan iam ora para o estado HTTP, ora
  para o estado TCP; o cliente `xemonitor --tcp` só enxerga o estado TCP, logo
  ~50% dos scans eram ignorados.
- **Fix (v0.8.11+, 2026-09-09)**: extraída `httpAcceptLoop(host, port, *SharedState)`
  de `runHttpMode`. No modo híbrido, um único `SharedState` e um único
  `spawnSourceTasks` são usados; TCP e HTTP compartilham o mesmo leitor serial.
  Arquivos: `src/bridge.zig` — funções `httpAcceptLoop`, `httpAcceptLoopThread`,
  bloco `} else if (http_enabled) {` em `main()`.
- **Anti-regra**: nunca chamar `runHttpMode` e `runTcpMode` de forma independente
  no modo híbrido; cada um cria seu próprio `SharedState` + serial reader.

## 27. GUI Linux — oscilação de status do bridge (spawn por frame)
- **Sintoma**: o status do bridge na linha 2 do painel Server oscila/pisca a
  cada frame mesmo com o bridge estável.
- **Causa raiz**: a linha 2 ("Bridge: X | Histórico: Y") calculava `bridge_status`
  **inline no render loop**, chamando `runSystemdStatus` (que faz `spawn` de
  `systemctl is-active`) em todo frame. Como o spawn tem latência variável, o
  resultado oscilava entre "Rodando" e "Parado".
- **Fix (v0.8.11+, 2026-09-09)**: extraída `computeShortBridgeStatus`. O status
  curto é cacheado em `bridge_status_buf`/`bridge_status_len` dentro de
  `refreshStatus` (throttle 1 s). O render loop usa apenas o cache.
  Arquivo: `src/gui.zig` — struct `App`, `computeShortBridgeStatus`, `refreshStatus`,
  `renderServerPanel`.
- **Anti-regra**: nunca chamar `runSystemdStatus` ou qualquer `spawn` diretamente
  dentro do render loop; usar `refreshStatus` (throttled) ou thread de fundo.

## 28. GUI Linux — abort (SIGABRT) no startup: panic printer deadlock (Zig 0.16)
- **Sintoma**: GUI abre janela branca e morre ~77s depois; core dump `SIGABRT`
  (UID 1000, não root). Nenhuma mensagem de panic visível. Se o GUI rodou via
  autostart + auto_start, o `deinit` chama `stopBridge` → derruba o bridge →
  "nada funciona".
- **Causa raiz**: o Zig 0.16 tem um deadlock no printer de panic
  (`debug.SelfInfo.Elf.getLoadedElf` → `Io.Threaded.Environ.scan` → mutex
  futexWait → abort). Qualquer panic no startup (ex.: SDL init, log via
  `std.debug.print`) aciona o printer, que trava e aborta sem mostrar a
  mensagem original. Stack trace: `sdl.initWindow` → `Io.lockStderr` →
  `initLockedStderr` → `Environ.scan` → `FullPanic` → `getLoadedElf` →
  deadlock → SIGABRT.
- **Fix (pendente)**: mover `stopBridge`/`stopClient` do `deinit` para o
  caminho de quit explícito (crash não derruba mais o bridge); investigar
  o panic original (rodar GUI num terminal pra capturar a mensagem antes
  do deadlock).
- **Diagnóstico**: `coredumpctl info <PID>` mostra `SIGABRT` com stack em
  `Io.Threaded.Syscall.finish`. O GUI rodou como UID 1000 (não root — a
  hipótese de "iniciado como root" está descartada).
- **Refs**: sessão 2026-09-10, core dump PID 5588, release v0.8.12.

## 29. `run_xemonitor.sh` — erro "Permissão negada" no sysfs (cosmético)
- **Sintoma**: ao rodar `run_xemonitor.sh start`, aparece:
  ```
  /usr/local/bin/run_xemonitor.sh: linha 103: /sys/.../power/control: Permissão negada
  /usr/local/bin/run_xemonitor.sh: linha 104: /sys/.../power/autosuspend_delay_ms: Permissão negada
  ```
  O script continua normalmente (`|| true`), mas a mensagem polui o console.
- **Causa raiz**: `2>/dev/null` está **depois** do `>` redirect:
  `echo "on" > /sys/.../power/control 2>/dev/null || true`
  Bash processa redirects da esquerda pra direita — o `> /sys/.../power/control`
  falha (Permission denied) **antes** do `2>/dev/null` ter efeito.
- **Fix**: mover `2>/dev/null` **antes** do `>`:
  `echo "on" 2>/dev/null > /sys/.../power/control || true`
- **Nota**: a função `disable_usb_autosuspend` é best-effort — desabilitar
  autosuspend requer root e o script roda como usuário. O fix é só cosmético.
- **Refs**: sessão 2026-09-10, linhas 103-104 de `run_xemonitor.sh`.

---

## Anti-regras rápidas (resumo executivo)

- **NÃO remover** o `ioctl(TIOCMBIS)` DTR/RTS nem o `sleepNs(200ms)` do
  `src/bridge.zig`.
- **NÃO** trocar `TIOCM_BIS` p/ `0x5417` (é TIOCMBIC/clear, limpa DTR/RTS
  e deixa o scanner mudo). Manter `0x5416` (TIOCMBIS/set). Ver issue 2b.
- **NÃO** usar `/dev/serial/by-id/` como device fixo no WSL Alpine.
- **NÃO** bumpar versão editando mais de 2 arquivos (VERSION + rc).
- **NÃO** usar `#include` de texto puro no ISPP; usar `-DMyAppVersion`.
- **NÃO** colocar parênteses em strings dentro de `if (...)` nem em-dash
  UTF-8 em `.bat`. `.bat` = ASCII puro + CRLF.
- **NÃO** rodar xemonitor/editor elevados (UIPI bloqueia o SendInput).
- **NÃO** recompilar com xemonitor rodando (AccessDenied).
- **NÃO** spawn síncrono de wsl.exe/processos longos no main loop do GUI.
- **NÃO** `pkill -f` em scripts Linux (casa com o shell); usar `-x`.
- **NÃO** usar `nohup ... > arquivo 2>&1 &` para background do bridge via
  vhci_hcd — causa dados garviodos. Usar `setsid` ou foreground.
- **NÃO** colocar `2>/dev/null` **depois** de `>` redirect em bash — o erro de
  permissão aparece antes do redirect ter efeito. Colocar `2>/dev/null` **antes**
  do `>` ou usar `{ cmd > file; } 2>/dev/null`.

## 30. OpenRC init — sintaxe compacta POSIX quebra em BusyBox ash (CORRIGIDO)
- **Sintoma**: `rc-service xemonitor-bridge start` falha com
  `line 53: syntax error: unexpected "done" (expecting "fi")` no Alpine
  WSL durante o build do miniroot.
- **Causa**: BusyBox ash (shell do OpenRC) não aceita a sintaxe compacta
  `[ -e "$d" ] && { dev="$d"; break; }` nem `[ -e "$tty" ] || continue`
  dentro de `for ... do ... done` em todos os contextos. `local` também
  não é suportado no escopo do OpenRC run.
- **Fix (v0.8.2)**: `openrc/xemonitor-bridge` reescrito com
  `if/then/fi` explícito e sem `local` (commit `00a537b`). Validado:
  `rc-service status: started` no miniroot rebuild.
- **Anti-regra**: em scripts OpenRC, **preferir `if/then/fi` explícito**
  em vez de atalhos `&&`/`||` com agrupamento `{ ... }` ou `continue`.
  OpenRC usa BusyBox ash, não bash.

## 31. Linux — CH340 cai em autosuspend e o bridge lê ZERO bytes (CORRIGIDO v0.8.14)
- **Sintoma**: o bridge funciona na instalação, mas após reboot ("work então
  quebra") deixa de ler scans — `diagnose` mostra o device OK, driver ch341,
  seriais abrem, mas o scanner não transmite.
- **Causa raiz**: o CH340 (1a86:7523) suporta USB autosuspend
  (`power/autosuspend` default "auto"; `supports_autosuspend=1`). O
  `run_xemonitor.sh` tentava `echo on > /sys/.../power/control` como usuário
  (root-only → "Permissão negada", mesmo com o fix de redirect da #29) e o
  `install.sh` só instalava regra udev de `MODE=0666` no tty — **nada tocava
  o `power/control` do device USB**. Após o device dormir, o driver não
  acorda na leitura e o bridge fica mudo.
- **Fix (v0.8.14)**: nova udev rule `/etc/udev/rules.d/
  99-xemonitor-autosuspend.rules` no nível do **device USB**:
  `ACTION=="add", SUBSYSTEM=="usb", ATTRS{idVendor}=="1a86",
  ATTRS{idProduct}=="7523"|"55d4"|"55d3", ATTR{power/control}="on"` +
  `ATTR{power/autosuspend_delay_ms}="-1"`, aplicada com
  `udevadm control --reload-rules && udevadm trigger` (pega o device já
  plugado na instalação). O sysfs write do entrypoint vira redundante.
- **Anti-regra**: desativação de autosuspend tem de ser por **udev rule UI**
  (root no hotplug), nunca sysfs write em script de usuário.
- **Refs**: auditoria 2026-09-10, install.sh seção 9, run_xemonitor.sh:95-107.

## 32. Linux — autostart/ícones pulavam a entrada padrão e o GUI subia sem stdio (CORRIGIDO v0.8.14)
- **Sintoma**: após reboot, o GUI sobe via autostart do DE mas o bridge "não
  sobe" / o comportamento diverge da sessão validada via `run_xemonitor`;
  em alguns DE o GUI morria no login (classe da #28, stdio fechado).
- **Causa**: `install.sh` gravava `Exec=${BIN_DIR}/xemonitor-gui` direto no
  `~/.config/autostart/xemonitor.desktop` e no menu — **sem** detect_device,
  teste DTR/RTS, desativação de autosuspend, wait da porta 9000, rewrite da
  conf nem `--replace`/pkill. O entrypoint validado nunca rodava no boot.
- **Fix (v0.8.14)**: novo wrapper `xemonitor-autostart` (instalado em
  `/usr/local/bin` e empacotado no release/dists) cria
  `~/.config/xemonitor` e faz `exec run_xemonitor start >>
  ~/.config/xemonitor/console.log 2>&1`. Both autostart e menu `.desktop`
  apontam para ele; `xemonitor-gui.service` (opcional) também.
- **Anti-regra**: **autostart/ícones Linux SEMPRE passam pelo entrypoint**
  (wrapper → run_xemonitor), nunca pelo binário `xemonitor-gui` direto.
- **Bonus**: a saída do entrypoint + GUI now fica no `console.log` (stdio
  válido, eliminando a classe de crash da #28 no login).
- **Refs**: audit 2026-09-10, install.sh seção 12, run_xemonitor.sh.

## 33. Linux — `pkill -x a b` aceita só UM padrão e falha em silêncio (CORRIGIDO v0.8.14)
- **Sintoma**: `run_xemonitor.sh start --replace` não derrubava instâncias
  antigas (GUI e/ou cliente continuavam rodando → possível injeção
  duplicada), sem nenhum erro visível.
- **Causa**: `pkill -TERM -x xemonitor-gui xemonitor` — procps-ng aceita um
  único padrão; o segundo argumento vira erro:
  `pkill: apenas um padrão pode ser fornecido` (exit 2), engolido pelo
  `|| true`. Presente nas linhas 146/148/306/308 de `run_xemonitor.sh`.
  Confirmado empiricamente na CachyOS 2026-09-10.
- **Fix (v0.8.14)**: dois pkill separados
  (`pkill -x xemonitor-gui` e `pkill -x xemonitor`), igual ao padrão
  correto do `stop_xemonitor.sh`. O GUI já tinha `killStaleClient`
  (`pkill -9 -x xemonitor`) antes do spawn — correto.
- **Anti-regra**: **um padrão por `pkill/pgrep`**; para múltiplos nomes,
  ou chamadas separadas ou regex única (`pkill -x 'xemonitor(-gui)?'`).
- **Refs**: auditoria 2026-09-10, empírico `pgrep: apenas um padrão`.

## 34. Linux — bridge "não escaneia": hang no `open()` por DCD + flood de retransmissão do scanner (CORRIGIDO v0.8.15)
- **Sintoma A (hang no open)**: o bridge rodando (via unit root ou de
  usuário) "não escaneava" — thread do reader parada no syscall 2 (`open`),
  **sem fd serial aberto**, e o journal **sem** as linhas `configuring serial`
  e `DTR+RTS: ok`. Intermitente: funcionava às 10:28 e travava às 11:48 do
  mesmo dia. Diagnóstico via
  `/proc/<bridge>/task/*/syscall` (tid parado em `2`, sem fds tty em
  `/proc/<bridge>/fd`).
- **Causa A**: `open("/dev/ttyUSB0")` **sem `O_NONBLOCK`** cai em
  `tty_port_block_til_ready` esperando **carrier detect (DCD)** que o driver
  ch341 não afirma enquanto o scanner está ocioso (DCD só sobe quando o
  Honeywell transmite). Como o scanner "fala" só quando bipa, o open ficava
  indefinidamente → nothing a ser lido. O keep-alive DTR/RTS de 2s deixava a
  janela frágil: se o open caísse na janela sem DCD, travava.
- **Fix A**: `O_NONBLOCK` nos 3 `c.open()` de `src/bridge.zig` (autoDetect +
  openSerial) e, no `openSerial`, limpeza do flag via
  `fcntl(F_SETFL, fd, fl & ~O_NONBLOCK)` **depois** do `configureSerial` —
  o `read()` volta a usar VMIN/VTIME. O `TIOCMBIS` (DTR|RTS) continua
  obrigatório e é reafirmado logo após o `tcsetattr`.
- **Sintoma B (flood de retransmissão)**: captura crua com **nenhum software
  XeMonitor rodando** (só leitor de python): 3.050.818 bytes em 15s =
  **203.388 frames idênticos** do último código decodificado (`7898567704461\r\n`),
  zero lixo. Explicava as centenas de entradas iguais no histórico e as
  "perdas" originais (scans reais reais se intercalavam no flood, sem ACK).
- **Causa B**: modo serial do Honeywell 1900 que **retransmite infinitamente**
  o último código até receber **ACK do host (0x06)** (protocolo de
  reconhecimento típico de scanner serial). O bridge lê cada frame como um
  scan novo — sem dedupe por decisão do usuário ("manter 100%").
- **Mitigação B**: com o fix A, os scans reais entram corretamente. O flood
  é um comportamento do **scanner** (que o usuário pode desligar
  reconfigurando o modo "ACK/NAK" pelo Programming Guide do Honeywell 1900);
  alternativa futura: responder `0x06` no bridge por frame.
- **Validação (CachyOS, 2026-09-10)**: bridge (unit systemd de usuário, `sg
  uucp`, `--http --device by-id`) + cliente `xemonitor --tcp` headless e via
  GUI; scan real injetado com 100% de entrega; histórico SSE mostrando 1 linha
  por frame; backup `xemonitor-scans-2026-09-10.log` com timestamps; GUI
  restart recarrega o backup.
- **Anti-regra**: (1) `open()` de tty **sempre** com `O_NONBLOCK`; limpar o
  flag só depois do termios, senão o `read` fica polling. (2) Não remover o
  `TIOCMBIS(DTR|RTS)` após `tcsetattr` — o Honeywell serial só transmite com
  **DTR+RTS ativos** (ver seção 5b).
- **Refs**: diagnóstico empírico 2026-09-10 (threads `/proc`, captura crua
  `/tmp/raw_idle.bin`, journal da unit); fix em `src/bridge.zig`.

## 35. GUI Linux — worker SSE travado em `poll` (painel/histórico/backup congelados)
- **Sintoma**: a GUI fica "cega" para o histórico/bridge: painel Server não
  atualiza, scans continuam sendo injetados pelo cliente (log mostra
  `injected`), mas o histórico e o backup `xemonitor-scans-*.log` **nunca**
  recebem novas entradas. O `/stream` do bridge funciona (curl watcher
  recebe os eventos SSE normalmente).
- **Causa raiz**: o worker SSE da GUI (`historyWorker`) está **conectado**
  (fd ESTAB, poll no epoll) mas **não faz `read`/`recvmsg`** no socket — fica
  parado em `poll` perpetuamente. Diagnóstico (v0.8.15, CachyOS 2026-09-10):
  `strace -f -p <gui>` mostrou **zero syscalls** no fd 28 (SSE) durante 32s,
  único tid do worker (`84992`) preso em `poll`; fd 3 = `~/.config/xemonitor`,
  conexão :9001 ESTAB. Não é bug do binário (release reinstalado idem); é um
  estado de runtime da instância (a GUI afetada estava de pé há horas).
- **Fix**: reiniciar a GUI (`kill -9` da instância + `run_xemonitor.sh`, ou
  fechar/reabrir via bandeja). Instância nova grava histórico + backup
  normalmente. Aplicado em 2026-09-10 e validado com scan físico.
- **Workaround sugerido (não aprovado)**: watchdog no `historyWorker` — se
  conectado mas sem entregar eventos por N segundos, resetar/reconnectar o
  SSE. Não implementado.
- **Anti-regra**: não confundir com bug do release — verificar antes se a GUI
  é uma instância antiga; o sintoma "injecta mas não grava/atualiza" com
  conexão SSE ESTAB e thread em `poll` aponta para estado preso, não feature
  ausente.
- **Refs**: diagnóstico 2026-09-10 (`/tmp/gui_strace3.log`, session CachyOS).

## 37. Config — drift de porta/conf entre unit, conf e cliente ("TCP instável")
- **Sintoma**: cliente/GUI mostram "conectando" e nunca conectam; journal do
  bridge mostra `client connected` (ou nada) e a porta escutada não é a que o
  cliente usa. Parece "TCP instável", mas a rede está sadia.
- **Causa raiz (classe, não bug único)** — a configuração diverge entre os 3
  pontos (unit systemd, `xemonitor-gui.conf`, args do cliente):
  1. porta alterada **depois** do bridge subir (ex.: edição no GUI) não é
     aplicada em tempo real — o cliente antigo continua na porta velha ou o
     bridge na velha, dependendo de quem iniciou por último;
  2. GUI legado reescreve a conf **sem as chaves novas** (`source_mode`,
     `serial_device`, `auto_enable`, `fake_scan_ms`) — cada save desfaz o
     modo persistido;
  3. o scanner injeta dígitos na janela **focada**: com o campo de porta em
     foco, um código de barras edita a conf (visto: `tcp_port=1607`).
- **Fix (parcial no repo, resto no GUI GTK4)**: o entrypoint reescreve a unit
  e reinicia o bridge a cada start (reconcilia); `status_xemonitor.sh` detecta
  e reporta divergência de porta (exit 1); o GUI GTK4 vai preservar chaves
  desconhecidas e a porta só muda com confirmação + restart da stack.
- **Anti-regras**: (1) nunca editar `tcp_port`/`server_mode` na conf com a
  stack de pé sem re-rodar `run_xemonitor.sh`; (2) a porta pertence ao
  entrypoint — o GUI não deve ser caminho de edição de baixo risco; (3) ao
  diagnosticar "não conecta", comparar SEMPRE a porta escutada
  (`ss -tlnp | grep xemonitor-bridg`) com a da conf antes de culpar a rede.
- **Caso real (2026-12-05, CachyOS)**: conf com `tcp_port=1607` (teste manual
  do usuário) + unit na 9000 → cliente em loop de conexão na 1607. Fix:
  `tcp_port=9000` + re-rodar entrypoint; status passou a detectar o caso.
- **Refs**: sessão 2026-12-05, branch `rust-migration`.

## 38. Serial — zero bytes com scanner apitando e DTR/RTS ok (lado RS-232)
- **Sintoma**: scanner Honeywell decodifica e **apita** (comportamento
  normal), bridge com DTR+RTS ok (`status=0x26`), autosuspend off, sem
  erros USB no dmesg, cliente/GUI conectados — e **zero bytes** chegam ao
  driver (strace do reader: 117 `read()` = 0 durante 3 scans reais;
  `xemonitor-scans-*.log` vazio; cliente sem `[scan]`).
- **Diagnóstico por eliminação (2026-12-05, CachyOS, ch341 nativo)**:
  USB ok (dmesg limpo desde boot), um único leitor no device (sem #26),
  autosuspend off (sem #31), não é vhci (sem #5c), DTR/RTS ok (sem #1/#2b),
  bridge 0.8.15 já validado com scan físico. Restou o **lado RS-232**:
  cabo DB9 frouxo, ou **estado travado do firmware do scanner** — suspeito
  principal: a retransmissão infinita sem ACK da **#34** deixou o scanner
  em estado mudo (ficou dias sem ACK depois que o bridge saiu do ar).
- **Recuperação (ordem barata primeiro)**:
  1. **Power-cycle do scanner** (retirar cabo/alimentação 10s e voltar) —
     reseta a máquina de estados serial (ACK/NAK);
  2. Replug do CH340 (USB e/ou DB9);
  3. Captura crua com python (bridge parado, DTR/RTS + 200ms) para isolar
     código vs hardware;
  4. Se a captura crua também zerar: cabo/adaptador/scanner (hardware).
- **Anti-regra**: "scanner apita" só prova o **decodificador** — não prova
  que a transmissão serial saiu. Com zero bytes, checar a cadeia física
  antes de culpar código; e não deixar o scanner em modo serial **sem
  bridge consumindo** por longos períodos (sem ACK, comportamento de
  retransmissão/estado indefinido — ver #34).
- **GOLDEN RECIPE (testada e validada 2026-12-06 — usar sempre, nunca
  re-derivar)**: abrir o device **by-id** bloqueante, **115200 8N1 raw**
  (sem BRKINT/ICRNL/INPCK/ISTRIP/IXON, OPOST off, CS8+CREAD+CLOCAL,
  ICANON/ECHO/ISIG/IEXTEN off), `TIOCMBIS (0x5416)` com **DTR|RTS**,
  **dormir 1s APÓS o assert** (200ms é insuficiente em alguns estados do
  ch341 — o teste direto de setembro usava 1s), ler com VMIN=0/VTIME.
  Resultado: `7898405966679\r\n` limpo em 5 frames. O baud **115200 é
  config de fábrica do scanner** (confirmado pelo fabricante, checkpoint
  L794) — NÃO varrer bauds.
- **Causa raiz do "leitor mudo" (fechada 2026-12-06)**: o estado de
  DTR/RTS do ch341 é derrubado por QUALQUER outro processo que abra/feche
  o device (close com HUPCL) — e o bridge só asserta no `open()` (o
  keep-alive de 2s foi removido na v0.8.15, #34). Testes/scripts que
  tocam o device com o bridge de pé deixam o leitor mudo até o restart
  do bridge. O power-cycle do scanner "acordou" o transmissor (7 bytes
  lixo = settle elétrico), que foi confundido com hardware ruim.
- **Regra operacional (agora código)**: NENHUM processo além do bridge
  abre o device em produção; `test_dtr_rts` roda SOMENTE antes do bridge
  subir; repair/botões passam pelo entrypoint (`--repair`/`--set`), que
  mantém essa ordem.
- **Refs**: sessão 2026-12-05/06 (`/tmp/opencode/direct_test.log` —
  golden recipe; `bridge_strace7.log` — bridge lendo limpo após assert
  fresco).

### 38.1 — DRIVE da portagem Rust: o sleep voltou a 200 ms (CORRIGIDO 2026-12-10)
- **Sintoma idêntico ao #38**, agora no Windows/WSL2 com o bridge Rust
  0.8.20: scanner apita, bridge conectado, cliente TCP ok — e **zero bytes**.
- **Causa raiz**: a portagem para Rust (`crates/xemonitor-core/src/serial.rs`)
  trouxe o valor antigo da **#2 (200 ms)** em vez do **1 s** da receita validada
  da #38. O comentário citava a #2 — drift silencioso entre doc e código; em
  alguns estados do ch341 200 ms não aplica DTR/RTS.
- **Fix**: `Duration::from_millis(1000)` + comentário citando a #38.
- **Validação (2026-12-10, Windows/WSL2 Alpine, bridge musl reinstalado)**:
  2 scans físicos injetados ponta a ponta
  (`[scan] '7898405966679'` → `[info] injected` → `[info] enter sent`).
- **Anti-regra**: valores de tempo da golden recipe são **requisitos**, não
  defaults. Ao portar, cada `sleep`/ioctl precisa bater com a issue que o
  originou — e o comentário deve citar a issue correta.
- **Também vale no WSL**: `usbipd attach` some com o VM idle/reboot —
  `/dev/ttyUSB0` existente é PRÉ-condição do bridge (ver #31/#38). Attach por
  **GUID persistido** pode pegar outra instância do CH340 (caso real: GUID de
  COM8 enquanto o scanner era COM6): attach por **VID:PID 1a86:7523**.

## 39. Bridge — vazamento de fd/thread em conexões TCP/SSE ociosas (EMFILE)
- **Sintoma**: após ~30min de GUI aberta, o bridge para de aceitar clientes
  (`[bridge] accept error` em spam no journal), o cliente entra em loop
  `TCP read failed: error.EndOfStream` a cada 2s e NENHUM scan chega.
  `ls /proc/<bridge>/fd | wc -l` = 1024/1024 e ~1021 threads. Cliques em
  Reparar "resolvem" por ~30min (fds zerados) e volta a morrer.
- **Causa raiz**: o handler por conexão (`handleTcpConnection` Zig /
  `handle_tcp_connection` Rust) só sai da thread em **erro de escrita** —
  e uma conexão ociosa **nunca escreve**. O probe de status da GUI
  conectava/fechava TCP 9000 a cada 2s → cada probe deixava socket+thread
  presos para sempre (1800/hora). O handler SSE (`handle_sse`) tem o
  mesmo defeito com as reconexões da GUI.
- **Fix (v0.8.17, bridge Rust)**: `poll()` de 20/50ms no fd do peer antes
  de cada iteração — POLLHUP/POLLERR ou EOF (read==0) encerra a thread e
  libera o fd. Mesmo padrão no reader serial: `poll(100ms)` com POLLHUP →
  reopen (o hangup do tty não retorna erro no `read`, caso ttyUSB0→ttyUSB1
  do reboot 2026-12-07). GUI: o probe de status cru da porta 9000 foi
  removido (fica só o /health HTTP, que o bridge atende e fecha).
- **Anti-regra**: TODO handler de conexão longa precisa detectar fechamento
  do peer independente de escrever; teste de regressão: GUI aberta 1h+
  com `ls /proc/<bridge>/fd | wc -l` estável (≈8, não 1024).
- **Refs**: journal 2026-12-07 (5724 accept errors, 1021 threads);
  diagnóstico na sessão 2026-12-07.

## 40. Histórico/backup repete o último scan a cada ~32s (idle SSE replay)
- **Sintoma**: `~/.config/xemonitor/xemonitor-scans-<dia>.log` acumula o
  MESMO código repetido em intervalos de ~32s, sem ninguém escaneando.
- **Causa raiz**: dupla. (1) O leitor SSE da GUI tem read-timeout de 30s —
  em stream idle ele interpreta o timeout como queda e reconecta. (2) Na
  reconexão, o `handle_sse` do bridge chamava `read_new` com `prev` VAZIO,
  que devolve o último scan conhecido → replay. A GUI gravava cada replay
  no backup do dia (`append_scans_backup`).
- **Fix (v0.8.19)**: `/stream` passa a nascer no `current_seq()` e usa
  `read_since` — assinante recebe só scans NOVOS (nada de replay; scans
  repetidos continuam entrando, cada leitura física conta). Heartbeat SSE
  (`: ping` a cada 15s) mantém o stream vivo; a GUI só reconecta em erro
  real ou 2 timeouts sem heartbeat (~60s) e ignora linhas de comentário.
- **Anti-regra**: replay no (re)connect do SSE é proibido; teste
  `sse_subscribe_does_not_replay_last_scan`. Validação física: stream
  idle 3min → backup do dia sem linhas novas.
- **Refs**: scans-2026-12-08.log (20:17→20:19 a cada ~32s);
  diagnóstico na sessão 2026-12-08.
## 41. WSL — usbipd attach só vai para a DISTRO PADRÃO (o nome da distro não é livre)
- **Sintoma**: o CH340 estava "Shared" (bindado) mas `/dev/ttyUSB0` **não existia**
  no WSL — o bridge rodava e lia zero bytes. `usbipd attach --distribution Alpine`
  falha com *"Unrecognized command or argument"* no usbipd 5.3.0.
- **Causa raiz**: `usbipd attach --wsl --busid <X>` attacha **sempre na distro
  padrão** do WSL. Não existe `--distribution` no usbipd 5.x — a flag foi
  inventada por nós ao planejar o instalador.
- **Consequência para o projeto**: o **nome da distro do XeMonitor é fixo**: é
  `Alpine`. É o que o `bridge_ctl.bat` usa (`distro=Alpine`), o que o instalador
  MSI importa e o que toda a documentação cita. **Não** renomear para
  `XeMonitor` (nem qualquer outro nome) sem atualizar AGENTS.md, READMEs,
  `bridge_ctl.bat` e o instalador juntos.
- **Attach por HARDWARE-ID, nunca por GUID persistido**: o GUID persistido
  (`usbipd persist`) pode apontar para **outra** instância do mesmo CH340 — caso
  real 2026-12-10: GUID de um `USB-SERIAL CH340 (COM8)` enquanto o scanner
  físico era o `COM6`. Use `usbipd attach --wsl --hardware-id 1a86:7523`.
- **Anti-regra**: ao planejar/instalar, (1) conferir `/dev/ttyUSB0` **dentro** da
  distro (não apenas `usbipd list` mostrar "Attached"), e (2) nunca trocar o nome
  da distro "por estética" — quebra o attach por usbipd e a doc.
- **Revisão (2026-12-12)**: o **nome** continua fixo `Alpine` (o instalador
  importa com esse nome e tudo chama `wsl -d Alpine`), mas **ser a distro
  padrão deixou de ser requisito** no fluxo atual: a tarefa USB aquece a
  Alpine explicitamente (`wsl -d Alpine -- true`, ação 1) antes do
  `attach --wsl` (ação 2), e o boot a frio passou com `archlinux` como
  padrão (tty presente, scan injetando). Sem o warm-up, o attach no logon
  falhava com a padrão parada (Result=1) — ver addendum no #43.
- **Refs**: sessão 2026-12-10 (Windows/WSL2 Alpine; usbipd 5.3.0).

## 42. WSL — VM desliga por idle e derruba o bridge (soak sem sessão ancorada = falso EOF)
- **Sintoma**: validação do miniroot (2026-12-11): cliente TCP conecta
  (127.0.0.1:9000 e IP direto da VM) e recebe **EOF em ~2–7s**; depois
  `10061`. Ocorreu igual com o bridge antigo (0.8.16) e com o novo
  (0.8.20.042) — não era bug do bridge nem do relay localhost do WSL.
- **Causa raiz**: a VM WSL2 desliga por idle **segundos** após terminar
  a última sessão `wsl.exe`. O `[boot] command` do `wsl.conf` roda e
  termina rápido (sobe o serviço e sai) — processo encerrado **não**
  ancora a VM. Sem nenhuma sessão `wsl.exe` aberta (nem proxy usbipd),
  a VM cai no meio do soak e o socket morre junto.
- **Prova**: com holder `wsl.exe -d <distro> -- sleep 300` em background,
  soak de 130s via localhost **e** via IP direto passaram sem EOF;
  encerrada a sessão, a distro volta sozinha a `Stopped`.
- **Anti-regra (método de validação)**: soak/teste TCP a partir do
  Windows exige sessão **ancorada** (holder `sleep` ou o comando dentro
  da mesma sessão `wsl.exe`). EOF em ~2–8s numa distro **sem USB
  attachado** é sintoma deste idle — não usar como prova de regressão
  do bridge. Não confundir com o ciclo `EndOfStream`/`10061` do bridge
  antigo (#39 e afins): aqui o processo nem chega a morrer por bug.
- **Produção (a confirmar no E2E)**: o anchor esperado é o proxy do
  `usbipd attach` (sessão hvsock viva enquanto o CH340 está attachado).
  O E2E do instalador (checklist Fase 6) deve rodar soak **sem holder,
  com scanner attachado**. Se a VM cair mesmo attachada, o instalador
  precisará de uma sessão `wsl.exe` persistente — não assumir.
- **Resolução (2026-12-11, modo DIRETO)**: a hipótese do proxy usbipd
  como anchor foi **falsificada** no E2E (VM `Stopped` ~8 s após a última
  sessão mesmo com o CH340 attachado). Solução estrutural adotada: o
  deploy padrão Windows lança o bridge **pelo pipe da GUI**
  (`wsl.exe -d Alpine -- xemonitor-bridge --stdio --http` →
  `xemonitor.exe --stdin`); a sessão `wsl.exe` viva é o anchor da VM
  (soak 75 s+ sem holder, mesmos PIDs, health 200). O `[boot] command`
  do `wsl.conf` virou só prep (`xemonitor-bridge-prep.sh`, modprobes):
  daemon TCP de boot disputaria a serial com o bridge do pipe (fica só
  como fallback manual `transport=tcp`).
- **Órfãos do pipe (bridge 045)**: (a) watchdog de stdout no bridge
  (`poll(POLLHUP)` no fd 1 pipe/socket → exit limpo); (b) a GUI persiste
  os PIDs do par em `xemonitor-pipe.pids` e os colhe na próxima
  inicialização (no Windows só com checagem de nome de imagem, contra
  PID reciclado); (c) pré-spawn `pkill -9 xemonitor` **dentro da distro**
  garante bridge único — dois bridges leem a mesma serial e **dividem
  os bytes dos scans**; (d) uninstall encerra a distro (`wsl --terminate`).
- **Nota UIPI (editor elevado)**: editor em integridade Alta não recebe
  a injeção do cliente Médio (tarefa Limited, correto) — sintoma: scan
  registrado na GUI, editor vazio; com o editor elevado em foreground o
  log do cliente mostra `[error] failed to inject ... SendInput aceitou
  0/N`. Abrir o editor não elevado (ex.: `Win+R` → `notepad` = Médio)
  resolve. GUI e editor devem rodar no mesmo nível (não elevados).
- **Refs**: validação P0 do miniroot 0.8.20.042 (base Alpine 3.25.0),
  2026-12-11; `docs/windows-installer-checklist.md` (P0/Fase 6);
  `docs/bridge-versioning.md` (contagem 041 do Linux → 042).

## 43. Instalador MSI — tarefas sem gatilho de logon, side-by-side e RemoveAll em maintenance
- **Sintomas (pegos no pré-voo do teste de reinicialização, 2026-12-11)**:
  (1) no reboot as tarefas `XeMonitor-App`/`XeMonitor-USB-Attach` **não
  disparariam** — o XML tinha só `TimeTrigger` em 2000-01-01 (só rodavam
  via `schtasks /run` manual); (2) reinstalar builds novos acumulava
  **produtos lado a lado** no ARP (4 encontrados, mesmo `0.8.20`) e o
  binário instalado nem sempre era o recém-compilado; (3) reinstalar o
  **mesmo** MSI (maintenance) apagava as tarefas sem recriá-las.
- **Causas**: (1) `Triggers.Create(1)` é `TASK_TRIGGER_TIME` — logon é
  **9** (o comentário dizia LogonTrigger, o enum não); (2) falta de
  `AllowSameVersionUpgrades="yes"` no `MajorUpgrade` (mesma
  `ProductVersion` com `ProductCode` novo = side-by-side, não upgrade);
  (3) `RemoveAll` com condição `Installed AND NOT UPGRADINGPRODUCTCODE`
  dispara em reinstall/maintenance (onde as CAs `NOT Installed` pulam a
  recriação).
- **Correções**: enum **9** + `UserId` + `StartWhenAvailable` +
  `RestartOnFailure` (3×PT1M) + `ExecutionTimeLimit=PT0S` (o padrão de
  3 dias mataria a GUI!) + baterias liberadas; `AllowSameVersionUpgrades`;
  condição do `RemoveAll` = `REMOVE="ALL" AND NOT UPGRADINGPRODUCTCODE`.
- **Prova**: matriz install limpo → maintenance (tarefas sobrevivem) →
  major upgrade com build novo (ARP=1, hash do binário confere, tarefas
  íntegras, health 200, bridge único); `verify_after_reboot.ps1 -Phase Pre`
  8/8 PASS. Reboot real: `docs/restart-test-protocol.md`.
- **Refs**: `packaging/windows/wix/XeMonitor.wxs` + `InstallActions/Program.cs`
  (`CreateLogonTask`), 2026-12-11.
- **Addendum clean-room (2026-12-12)**: o veredito final (desinstalar tudo →
  reboot negativo → install manual → reboot) pegou mais dois defeitos:
  (a) a instalação manual terminou **sem** `XeMonitor-USB-Attach` (só a
  `XeMonitor-App` existia) — as CAs de agendamento estavam com
  `Condition="NOT Installed"` e foram puladas no reinstall tratado como
  maintenance, e o erro era engolido (`Return="ignore"` + catch que
  retornava sucesso); (b) no boot a frio o attach retornou **Result=1**
  (CH340 `Shared`, `/dev/ttyUSB0` ausente) com GUI/bridge/health OK —
  falso positivo: o attach disparava junto com a GUI, antes de a Alpine
  aquecer. **Correções**: Import/Attach/Schedule com `NOT REMOVE`
  (idempotentes em repair/maintenance; nunca no uninstall); Schedule com
  `Return="check"` + assert pós-registro (`GetTask`) — falha aborta o
  install em vez de terminar OK sem tarefa; tarefa USB com **duas ações
  sequenciais** (1: `wsl -d Alpine -- true` aquece a VM; 2: `usbipd
  attach --wsl --hardware-id 1a86:7523`); a GUI espera `test -e
  /dev/ttyUSB0` na distro antes de lançar o bridge; o
  `verify_after_reboot.ps1` passou a checar o tty na Alpine (Pre e Post);
  `ARPPRODUCTICON` para o ícone do produto no ARP. **Prova**: install
  elevado exit 0 com as duas tarefas (USB com 2 ações na ordem certa),
  simulação a frio (VM desligada → App sobe e espera → USB anexa) e
  reboot real com `-Phase Post` **PASS 10/10** (USB Result=0, tty ok,
  bridge único), scan físico pós-boot injetado e ícone visível no
  `appwiz.cpl`. MSI final sha256 `0AC277E0…` (bridge 0.8.20.045).
- **Addendum instalação interativa (2026-12-12)**: no reboot seguinte ao
  clean-room, a instalação manual **interativa** (duplo clique no MSI)
  falhou em `ScheduleUsbAttach`: `E_ACCESSDENIED (0x80070005)` no
  `RegisterTaskDefinition`, abortando o install (erro 1722, rollback).
  Causa: a tarefa USB era criada com `RunLevel=1` (Highest) por CA
  **impersonada** — o token impersonado herda o lançamento: elevado nos
  testes automatizados (`RunAs`, onde HIGHEST passava) e **não elevado**
  na instalação interativa. Reproduzido via COM: Highest+token Médio →
  ACCESS_DENIED; Limited → OK. O `AttachUsbNow`, no mesmo token não
  elevado, anexou o CH340 com exit 0 (quem faz a parte privilegiada é o
  serviço usbipd). **Correção**: tarefa USB com `RunLevel=0` (Limited,
  igual à da GUI); catches de Schedule agora logam a exceção completa.
  MSI corrigido sha256 `A7DC281F…` (bridge 0.8.20.045). **Prova**
  (2026-12-12): instalação **interativa** por duplo clique concluída —
  `ScheduleUsbAttach`/`ScheduleApp` "Tarefa criada", XML com
  LogonTrigger e as 2 ações na ordem certa; disparo manual das tarefas:
  USB result `0` com CH340 `Attached` + `/dev/ttyUSB0` na Alpine (runtime
  Limited provado), App sobe GUI+cliente, health 200, bridge único,
  `-Phase Pre` 9/9 PASS. Scan físico confirmado pelo usuário no editor
  não elevado (log: `[scan] '7898405966679'` → `injected` → `enter
  sent`, sem `[error]`). **Prova de reboot/logon real concluída** no
  mesmo dia: boot 15:24 → tarefas Limited às 15:26 (USB result `0`) →
  `-Phase Post` **10/10** → scan físico pós-boot confirmado no log —
  ciclo completo do zero (reboot negativo → install interativa →
  scan → reboot → Post) aprovado.
  Reforço no mesmo dia: após reboot com estado zerado (Alpine
  desregistrada + GUI desinstalada; checagem negativa limpa — nada
  ressuscitou), nova instalação interativa **do zero** importou o
  miniroot de verdade (bridge 045), criou as tarefas e repetiu o
  `-Phase Pre` 9/9 com snapshot salvo. Nota: `XeMonitor-USB-Attach`
  com resultado 1 quando o CH340 **já está Attached** é falso-negativo
  conhecido (o `usbipd attach` retorna erro nesse caso) — a verdade de
  campo é `Attached` + `/dev/ttyUSB0` na Alpine.

  **Lição**: testar o caminho interativo de verdade (duplo clique); todo
  teste anterior mascarava o bug lançando o MSI elevado. CA impersonada
  não pode assumir token elevado.
