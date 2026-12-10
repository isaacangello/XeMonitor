# Instalador Windows — estado atual e plano

> Status: **Inno Setup removido na v0.8.17**. O instalador oficial do Windows
> será um **MSI WiX v5** com custom actions em C#/DTF e **nenhum `.cmd`** —
> plano completo, arquitetura e critérios de aceite em
> [`windows-installer-wix-plan.md`](windows-installer-wix-plan.md).
>
> Até o MSI existir, o deploy no Windows continua pelo **fluxo de transição**
> descrito abaixo (`packaging/windows/install_windows.bat`), que é o mesmo
> caminho que o WiX vai absorver.

## Situação hoje

| Item | Estado |
|---|---|
| Cliente Windows (`xemonitor.exe`, `SendInput`) | ✅ **Rust nativo**, buildado pelo CI (`windows-latest`, `-p xemonitor --target x86_64-pc-windows-msvc`) e publicado como `xemonitor-windows-x86_64.zip` desde a v0.8.16 |
| Bridge (leitor serial no WSL) | ✅ Rust, dentro do **miniroot** Alpine/OpenRC (`packaging/windows/miniroots/alpine-bridge-*.tar.gz`) |
| Deploy transição | `packaging/windows/install_windows.bat` (auto-eleva) + `start_*.cmd` + `scripts/bridge_ctl.bat` |
| GUI Windows nativa | ⏳ fase 2b (a GUI atual é GTK4/Linux; no Windows o app principal é o cliente + bandeja Win32) |
| Instalador MSI | ⏳ WiX v5 + custom actions C# (depende de .NET SDK 8 + `dotnet tool install -g wix`) |

## Fluxo de transição (`packaging/windows/`)

O `install_windows.bat` faz, em um console elevado e visível:

1. WSL2 (`wsl --status` / `--update`; instala com `--no-distribution` se faltar);
2. usbipd-win (via `winget install usbipd`, fallback `C:\Program Files\usbipd-win\`);
3. distro WSL (detecta Alpine → Arch; instala Alpine com
   `wsl --install -d Alpine --no-launch` se faltar);
4. bridge: `setup_wsl.sh` + binário Rust para `/usr/local/bin/xemonitor-bridge`
   + init script `openrc/xemonitor-bridge` (e a unit systemd) + serviço
   (OpenRC no Alpine / systemd no Arch);
5. binários Windows para `%ProgramFiles%\XeMonitor`;
6. `xemonitor-gui.conf` em `%APPDATA%\xemonitor`
   (`server_mode=wsl`, `auto_start=true`, `lang=` detectado);
7. tarefas agendadas de logon (`XeMonitor-USB-Attach`, `XeMonitor-Bridge`,
   `XeMonitor-App` em `/rl LIMITED` — não elevado por causa do UIPI);
8. `setup_usb.bat` (bind/attach do CH340) + verificação do `/dev/ttyUSB0`.

`bridge_ctl.bat` sobrevive como **ferramenta manual de console** e **não** é
invocado pelo instalador futuro.

## Lembretes que valem para os dois caminhos

- **UIPI**: cliente e editor-alvo devem rodar **não elevados**; o instalador
  pede admin para Program Files/tarefas, mas a injeção (`SendInput`) precisa
  de integridade Média.
- **Pasta de config**: `%APPDATA%\xemonitor`
  (`crates/xemonitor-core/src/paths.rs`); logs datados `xemonitor-YYYY-MM-DD.log`.
- **DTR/RTS obrigatórios**: o Honeywell 1900 em modo serial só transmite com
  DTR+RTS ativos — o bridge aciona ambos com `ioctl(TIOCMBIS)` após o
  `tcsetattr` (`crates/xemonitor-bridge/src/main.rs`). Sem isso a leitura em
  `/dev/ttyUSB0` fica em zero bytes.
- **Driver CH340 no Windows quebrado** (erro 31): por isso o fluxo usa o
  bridge TCP no WSL — o Windows não acessa a serial diretamente.
- **Idioma**: `lang=` explícito vence; sem ele, detecção do ambiente
  (`pt*` → `pt_br`, resto → `us`). No MSI isso será
  `CultureInfo.CurrentUICulture` na custom action `WriteConf`.

## Próximo passo

Ver [`windows-installer-wix-plan.md`](windows-installer-wix-plan.md): fontes em
`packaging/windows/wix/`, custom actions (import da distro, tarefa de attach,
gravação do conf, desinstalação) e os critérios de aceite.