# Protocolo de teste de reinicialização — XeMonitor no boot do Windows

Objetivo: **provar que, ao ligar/reiniciar a máquina e fazer logon, o
mecanismo inteiro volta sozinho** — sem `schtasks /run` manual, sem
terminal em branco, sem mexer no WSL:

```
logon → XeMonitor-USB-Attach (usbipd attach --wsl 1a86:7523)
      → XeMonitor-App (GUI, Limited)
      → GUI (auto_start=true) lança o par direto:
          wsl.exe -d Alpine -- xemonitor-bridge --stdio --http   (pipe)
          xemonitor.exe --stdin                                   (SendInput)
      → a sessão-pipe viva ancora a VM (KNOWN_ISSUES #42) e a serial flui
```

Script de verificação (pré e pós): `packaging\windows\wix\scripts\verify_after_reboot.ps1`
(instalado pelo MSI em `{app}\scripts\`):

```
pwsh -File "C:\Program Files\XeMonitor\scripts\verify_after_reboot.ps1" -Phase Pre
pwsh -File "C:\Program Files\XeMonitor\scripts\verify_after_reboot.ps1" -Phase Post
```

---

## 0. Pré-voo (antes de reiniciar) — também pega regressão de instalador

- [ ] `-Phase Pre` **8/8 PASS**: conf (`auto_start=true`, `transport=direct`),
      health 200 na 9001, GUI+cliente de pé, serviço `usbipd` Automatic,
      CH340 `Attached`, **exatamente 1 bridge** na distro, `LogonTrigger`
      presente nas duas tarefas. Salva snapshot em
      `%TEMP%\xemonitor-reboot-check\pre-reboot.txt`.
- [ ] Salvar o trabalho aberto; fechar só o que não pode esperar um reboot.

> Histórico (2026-12-11): foi o pré-voo que pegou três defeitos reais do
> MSI que o teste manual escondia — tarefas com `TimeTrigger` em vez de
> logon, produtos side-by-side sem `AllowSameVersionUpgrades` e `RemoveAll`
> disparando em maintenance. Detalhes em KNOWN_ISSUES #43. **Não pular
> esta fase.**

## 1. Reiniciar

- Usar **Reiniciar** (menu Iniciar / `shutdown /r /t 60`), **não** Desligar:
  com *Inicialização Rápida* (Fast Startup) o desligamento é híbrido e o
  teste deixa de ser boot a frio de verdade.
- Logar normalmente. **Não abrir nada do XeMonitor manualmente** — é isso
  que está em prova. Aguardar **60 s** após o logon (VM + attach + GUI).

## 2. Pós-logon imediato (sem tocar em nada antes)

- [ ] Nenhuma **janela de terminal em branco** na tela (regressão
      `CREATE_NO_WINDOW` — filhos console da GUI não podem abrir janela).
- [ ] Janela/ícone do XeMonitor presente (bandeja ou tarefa).
- [ ] `-Phase Post` → **VEREDITO PASS**: boot recente, as duas tarefas com
      `LastRunTime` pós-boot e resultado 0, GUI+cliente vivos, health 200,
      CH340 `Attached`, **bridge único** (`pidof` = 1 pid), pidfile batendo
      com os PIDs vivos do par.

## 3. Teste físico (o que importa)

- [ ] Abrir o editor **não elevado**: `Win+R` → `notepad` (Enter). Editor
      aberto como administrador roda em integridade Alta e o Windows
      **bloqueia** a injeção do cliente Médio (UIPI) — sintoma: scan
      aparece só no histórico da GUI, editor vazio.
- [ ] Deixar o editor em foreground e **escanear de verdade**: o código +
      Enter devem aparecer no editor **e** no histórico da GUI (log do
      cliente: `[scan]` → `injected` → `enter sent`, sem `[error]`).

## 4. Robustez pós-boot (opcional, rápido)

- [ ] Matar o `xemonitor.exe` (cliente): o worker da GUI relança o par em
      ~10 s, health volta a 200.
- [ ] Logoff/logon (sem reboot): repetir a Fase 2/3 — exercita o reap do
      pidfile com a bridge órfã da sessão anterior.

---

## Critérios de aceite

| # | Critério | Onde |
|---|----------|------|
| 1 | Tarefas disparam no logon sozinhas (resultado 0) | `-Phase Post` |
| 2 | Zero janelas de terminal em branco | visual |
| 3 | GUI sobe e lança o par direto sem clique | processos + health |
| 4 | Um só bridge na distro, dono da serial e da 9001 | `-Phase Post` |
| 5 | Scan físico injeta no editor não elevado | Fase 3 |
| 6 | Sem VM caindo por idle (sessão-pipe ancora) | health estável 60 s+ |

## Troubleshooting

| Sintoma | Causa provável | Diagnóstico / correção |
|---|---|---|
| GUI não abre no logon | tarefa sem logon / última execução antiga | XML da tarefa (`schtasks /query /TN XeMonitor-App /xml` → `<LogonTrigger>`); reinstalar o MSI |
| GUI abre, health recusada | CH340 não attachou ou attachou em VM errada | `usbipd list` (deve ser `Attached`); rodar `schtasks /run /TN XeMonitor-USB-Attach`; nome da distro é **fixo `Alpine`** (#41) |
| Health 200 mas scan não chega | bridge órfão antigo dono da serial/9001 | `pidof xemonitor-bridge` na distro (>1 = problema); a GUI nova mata residuais no spawn (`pkill`) — reiniciar a GUI |
| Scan só no histórico da GUI | editor **elevado** (UIPI) ou sem foco | editor não elevado (`Win+R`); log do cliente com `[error] SendInput aceitou 0/N` confirma UIPI |
| Terminal em branco abrindo | regressão `CREATE_NO_WINDOW` | conferir delta de `conhost` em start/respawn; não lançar filho console sem `hidden_command` |
| VM cai minutos depois | sessão-pipe morta (GUI fechada à força) | GUI deve ficar residente (fechar a janela só esconde na bandeja); no próximo start o reap colhe órfãos |

## Registro de execuções

| Data | Máquina | Pré-voo | Pós-boot | Scan físico | Notas |
|---|---|---|---|---|---|
| 2026-12-11 | DESKTOP-J7O3IHU | 8/8 PASS | PASS | PASS | reboot executado e confirmado pelo usuário; `-Phase Post` PASS (boot 11:01, tarefas 11:03, GUI+cliente vivos, health 200, CH340 Attached, bridge único pid 29, pidfile OK); scan físico OK com Notepad **sem privilégio** (não elevado) |
| 2026-12-12 | DESKTOP-J7O3IHU | 9/9 PASS | PASS | PASS | **clean-room** (desinstalar tudo → reboot negativo → install manual → reboot) expôs 2 bugs: tarefa USB ausente pós-install manual e attach Result=1 no boot frio — corrigidos e reprovados aqui: MSI `0AC277E0…`, boot 12:07, USB Result=0 às 12:09 (warm-up Alpine + attach), tty ok, bridge único pid 65, scan pós-boot `7898405966679` injected+enter; ícone do produto visível no `appwiz.cpl` |
| 2026-12-12 | DESKTOP-J7O3IHU | 9/9 PASS | PASS 10/10 | PASS | **ciclo final do zero** (Alpine desregistrada + GUI desinstalada → reboot negativo 14:41 → install interativa do MSI corrigido `A7DC281F…` → scan → reboot 15:24): tarefas Limited no logon (USB result **0** às 15:26), bridge único pid 58, scan físico pós-boot `7898405966679` injected+enter. Este ciclo também pegou o bug `E_ACCESSDENIED` da instalação interativa (KNOWN_ISSUES #43) |
