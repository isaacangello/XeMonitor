# XeMonitor Session Export — 2026-12-11 (MSI WiX + modo direto, bridge 045)

## Objetivo da sessão
Concluir o instalador Windows do XeMonitor via WiX/MSI **sem nenhum
`.cmd/.bat/.ps1` no fluxo**, com GUI GTK4 empacotada, miniroot Alpine
importado no WSL e fluxo direto `wsl.exe --stdio` substituindo o TCP
daemon no Windows — sem abrir terminais em branco e sem quebrar o
build Linux. Antes do teste do instalador: remover qualquer resquício
anterior. Distro WSL com nome **fixo `Alpine`** (usbipd só attacha na
distro padrão — KNOWN_ISSUES #41).

## Estado inicial (resumo do checkpoint anterior)
- HEAD local `b27e4b6` (branch `rust-migration`, 3 commits sem push:
  `ead1c17`, `31e32f8`, `b27e4b6`); `VERSION=0.8.20`.
- E2E do MSI 042 tinha provado a falha estrutural do TCP: VM desliga por
  idle sem sessão ancorada (#42) — cliente conectava e tomava EOF ~8 s
  após o fim da última sessão `wsl.exe` (hipótese "proxy usbipd ancora"
  falsificada).
- Plano "acesso direto ao miniroot" já registrado como padrão futuro
  (bridge `--stdio` + cliente `--stdin`).

## Decisões-chave
- **Opção A (aprovada pelo usuário)**: bridge `--stdio --http` (uma
  única leitura serial alimenta pipe + HTTP/SSE 9001 via `SharedState`)
  e spawn do par pela GUI — o `wsl.exe` do pipe é o anchor da VM,
  dispensando holder/tarefa extra. Transporte padrão: `direct` no
  Windows, `tcp` no Linux; `transport=` explícito na conf sempre vence.
- Custom actions = exe auxiliar .NET 4.8 (`XeMonitor.InstallActions.exe`,
  type-38), **impersonadas** (contexto do usuário instalante, nunca
  SYSTEM); DTF/SFXCA abandonados (falha `0x80131700` sem .NET 3.5).
- Attach USB por `--hardware-id 1a86:7523` (nunca GUID persistido),
  tentado já no install (CA não-bloqueante) + tarefa de logon.
- Política de upgrade da distro: gerenciada pelo instalador —
  reimporta quando `bridge --print-version` da distro ≠ identidade
  embutida no MSI. Contador do bridge: baseline Linux 041 → **042**
  semeada nesta máquina → 043 consumida numa tentativa no host (sem
  miniroot) → **044** (`--stdio --http`) → **045** (watchdog de stdout).
  Nunca reutilizar número já usado.

## O que foi implementado
### Bridge (`crates/xemonitor-bridge/src/main.rs`)
- `--stdio --http`: `stdio_source_task` publica no `SharedState` quando
  presente; `run_stdio_mode(..., http_port)` sobe o HTTP na mesma fonte.
- **Watchdog de stdout** (045): com stdout pipe/socket, `poll(POLLHUP)`
  derruba o bridge limpo quando o consumidor morre mesmo sem frames
  (órfão ocioso segurando VM+serial). Nota: stdout p/ arquivo/terminal
  não arma o watchdog.

### GUI (`crates/xemonitor-gui/src/main.rs`)
- `hidden_command`: único caminho de spawn; `CREATE_NO_WINDOW` só em
  `cfg(windows)` — **causa dos terminais em branco eliminada** (GUI é
  subsystem windows; filho console sem a flag ganhava janela nova).
- Modo direto (`#[cfg(windows)]`): `wsl.exe -d Alpine -u root -- bridge
  --stdio --http` → cópia stdout→stdin em thread → cliente `--stdin`;
  `shutdown` simétrico; worker com poll 250 ms + backoff + respawn.
- Anti-órfão: PIDs rastreados (`SPAWNED_PIDS`) **persistidos** em
  `<config>/xemonitor-pipe.pids`; reap na inicialização seguinte com
  checagem de nome de imagem (PID reciclado não vira vítima); **kill
  gracioso no Quit da bandeja/restart**; pré-spawn na distro
  `pkill -9 xemonitor` garante **bridge único** (2 bridges dividem os
  bytes da serial — visto ao vivo: pids 26+122).
- Conf: `transport` (default direct/tcp por SO), `wsl_distro=Alpine`,
  `bridge_path`, `wsl_user=root`.
- `kill_stale_client`: pkill (unix) / PIDs rastreados + pidfile +
  `taskkill xemonitor.exe` (windows).

### Instalador (`packaging/windows/wix/`)
- `XeMonitor.wxs`: CAs type-38, miniroot em `{app}\miniroots\`, runtime
  GTK4 (60 DLLs, incl. `zlib1.dll`), tarefas via COM com executáveis
  diretos. Sequência: Preflight → DetectAndRemoveInno → ImportWSLDistro
  → AttachUsbNow → tarefas → WriteConf (`transport=direct`,
  `server_mode=wsl`, preservando chaves do usuário).
- `InstallActions/Program.cs`: **decode robusto** da saída do `wsl.exe`
  (bytes crus + heurística UTF-16LE vs UTF-8 — forçar `Unicode` lia
  `''`/`'?????'`); import por comparação de versão; **sem daemon de
  boot no modo direto** (`[boot] command` → prep só modprobes;
  autostart-daemon vira fallback TCP manual); limpeza do resíduo
  `unins000.exe` do Inno; `RemoveAll` com `wsl --terminate Alpine`.
- `scripts/xemonitor-bridge-prep.sh` (novo) + `xemonitor-bridge-autostart.sh`
  rebaixado a fallback. `scripts/build_miniroot_rust.sh` idem + validação
  4 (`--stdio --http` no container).
- `scripts/verify_after_reboot.ps1` (novo): `-Phase Pre|Post` do
  protocolo de reboot.

### Miniroot 044 → 045
- `scripts/build_miniroot_rust.sh` (base `alpine-minirootfs-3.25.0` já
  baixada): 4 validações no container (stdio, `--print-version`,
  TCP+HTTP, `--stdio --http`), rolling 10. Promovido a
  `alpine-bridge-current.tar.gz` (sha256 045: ver git).
- P0 isolado 044 aprovado: distro temporária sobe só pelo pipe, soak
  45 s sem holder, health 200, 187 frames.

## Gates executados (tudo verde)
- Bridge: 12 testes unitários (binário musl de teste no Arch,
  `XM_BRIDGE_BUILD=045` fixo p/ não consumir contador); `--stdio --http`
  manual no Arch (health 200 + `/stream` TEST + pipe mesma fonte).
- `tests/test_stdio.sh` estendido (fase 2 `--stdio --http`), sintaxe OK
  (rodar completo exige cliente Linux — falha musl pré-existente de
  `ioctl` em `uinput.rs` contra glibc, fora de escopo).
- GUI Linux: `cargo check -p xemonitor-gui` exit 0 em container Alpine
  isolado (`gtk4.0-dev`, volume de cache) — o Arch/WSL local tem
  upgrade parcial quebrado (openssl) e **não** deve receber `-Syu`.
- GUI/cliente/core Windows: `cargo test` 21 testes OK.
- MSI final: `packaging/windows/dist/XeMonitor-0.8.20-setup.msi`
  sha256 `9FA69B510C5D24C37B37A6435C497F29AA373512A7668CC9F1AAF05515B014B5`
  (dist/ é gitignored — regenerar com `wix\build_msi.ps1`).
- Watchdog provado: soltar o leitor do pipe em idle → bridge sai limpo.

## E2E em produção (máquina do usuário, 2026-12-11)
- Install limpo do MSI 045: decode OK (`044`→reimport→`045`), conf
  direta, tarefas criadas. GUI pela tarefa `XeMonitor-App`: **zero
  janelas de terminal novas** (delta conhost 0 em start/respawn).
- Soak 75 s sem holder manual: mesmos PIDs, health 200, CH340 Attached.
- Dentro da distro: 1 bridge `--stdio --http` com fd em `/dev/ttyUSB0`,
  só a 9001 ouvindo.
- **Scans físicos reais injetados** (`7898405966679` etc. no log
  `[scan]/injected/enter sent`).
- **Achado UIPI**: "não injeta no Bloco de Notas, só na GUI" = Notepad
  do usuário em integridade **Alta** (elevado; medido RID 12288) vs
  cliente **Médio** (8192, tarefa Limited correta) → Windows bloqueia.
  Notepad via `Win+R` (Médio) **recebeu os códigos** — fluxo provado.
  Regra: editor não elevado. (Parser de integridade validado no
  próprio processo; nenhum handler da GUI rouba foco no scan.)
- Respawn: matar o cliente → worker relança o par (novo PID, health
  200, delta conhost 0). Hard-kill da GUI → (com pidfile+pkill) nova
  instância colhe órfãos e sobe bridge único.
- Desinstall simétrica com VM rodando: exit 0, tarefas/`{app}` fora,
  Alpine **Stopped** pela CA, distro+conf preservadas. Reinstall OK.

## Defeitos de instalador pegos no pré-voo do reboot (KNOWN_ISSUES #43)
1. Tarefas com `TimeTrigger` (enum COM **1**) em vez de logon (**9**) —
   nunca disparariam no boot; correções: LogonTrigger+UserId,
   StartWhenAvailable, RestartOnFailure 3×PT1M, `PT0S` (padrão 3 dias
   mataria a GUI), baterias liberadas.
2. Sem `AllowSameVersionUpgrades`: builds `0.8.20` acumulavam produtos
   side-by-side (4 no ARP; binário instalado ficava o antigo).
3. `RemoveAll` disparava em maintenance/reinstall (condição `Installed`)
   e apagava as tarefas — agora `REMOVE="ALL" AND NOT UPGRADINGPRODUCTCODE`.
- Matriz provada: install limpo → maintenance (tarefas sobrevivem) →
  major upgrade build novo (ARP=1, hash confere, health 200).

## ⏳ PENDENTE — teste de reinicialização (protocolo pronto)
`docs/restart-test-protocol.md` + `verify_after_reboot.ps1`:
- Pré-voo `-Phase Pre` **8/8 PASS** (snapshot em
  `%TEMP%\xemonitor-reboot-check\pre-reboot.txt`).
- Usuário reiniciará **manualmente** (agendamento cancelado a pedido).
  Ao voltar: aguardar 60 s pós-logon sem abrir o XeMonitor, rodar
  `-Phase Post` (esperado VEREDITO PASS), scan físico no Notepad
  não elevado (`Win+R`), preencher a tabela de execuções do protocolo.
- Sistema deixado instalado e **no ar** (GUI+par, health 200).

## Como importar/continuar no Linux
```bash
git fetch origin && git checkout rust-migration && git pull
echo 045 > target/.bridge_build        # ANTES de compilar o bridge!
export XM_BRIDGE_BUILD=045              # idem p/ builds de teste da 045
cargo build --release                   # cliente+bridge+GUI (needs gtk4/dbus dev)
cargo test
./run_xemonitor.sh --fake-scan 400 --bridge-only   # smoke sem hardware
```
- `VERSION=0.8.20`; bridge atual = `0.8.20.045`; miniroot
  `alpine-bridge-current.tar.gz` da 045 viaja no repo (versionados
  042/044/045 locais não — rolling local).
- No Linux o transporte padrão segue **tcp** (bridge systemd do host
  intocado); o modo direto é Windows/WSL.
- Não rodar o app elevado p/ testar injeção (UIPI) — vale p/ GUI,
  cliente e editor no mesmo nível.

## Restrições que NÃO mudaram
- DTR/RTS obrigatórios (`TIOCMBIS`) no serial — não remover.
- Nome da distro WSL fixo `Alpine` (usbipd attacha só na padrão).
- `.bat` do repo = ASCII puro + CRLF; scripts `*.sh` = LF (`eol=lf`).
- Sem `nohup` p/ bridge via vhci_hcd (usar setsid/foreground).
- Push/tag agora **autorizados pelo usuário** para esta entrega
  (branch `rust-migration`); fora isso, commits locais sem push.

---
Session exported at: 2026-12-11 (branch rust-migration)

Export oficial do OpenCode (sanitizado, 3621 mensagens):
`sessions/session-20261211-opencode-export.json`

Importar no Linux:

```bash
opencode session import sessions/session-20261211-opencode-export.json
```
