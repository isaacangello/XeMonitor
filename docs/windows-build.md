# Build do cliente Windows (Rust) — receita validada

> Inclui também a **GUI** (`xemonitor-gui`, GTK4) desde 2026-12-11: ela compila e
> roda no Windows (janela, bandeja nativa, tema claro/escuro, ícone). O runtime
> GTK4 vem do msys2 (`C:\msys64\ucrt64\bin`) — num Windows limpo ele não existe,
> e é justamente esse fecho de DLLs que o instalador MSI passa a empacotar
> (ver `docs/windows-installer-wix-plan.md`, decisão A1).

> Validado em 2026-12-10 no Windows (esta máquina): `rustc/cargo 1.100.1`
> (`stable-x86_64-pc-windows-gnu`) + **GCC 16.2.0 (msys2 ucrt64)** gerou um
> `xemonitor.exe` de ~1,28 MB, versão `0.8.20` (lida do `VERSION` pelo
> `build.rs`), importando **apenas DLLs do próprio Windows**
> (`bcryptprimitives`, `ntdll`, `userenv`) — nenhuma do msys2.

## Por que não MSVC

Esta máquina **não tem Visual Studio / MSVC** (sem `vswhere`, sem `link.exe`),
então o target padrão do rustup (`x86_64-pc-windows-msvc`) não linka. O CI
(`windows-latest`) usa MSVC — o resultado é equivalente: o alvo é o mesmo
binário `xemonitor.exe`, só a cadeia de link muda.

## O que instalar

```powershell
# 1. Toolchain Rust (rustup)
winget install --id Rustlang.Rustup -e

# 2. Toolchain alvo + default (usa o linker do msys2)
& "$env:USERPROFILE\.cargo\bin\rustup.exe" toolchain install stable-x86_64-pc-windows-gnu --profile minimal
& "$env:USERPROFILE\.cargo\bin\rustup.exe" default stable-x86_64-pc-windows-gnu

# 3. Linker C: msys2 (pacman) — GCC atual, rolling release
& "C:\msys64\usr\bin\pacman.exe" -S --noconfirm --needed mingw-w64-ucrt-x86_64-gcc
```

O `C:\msys64` já vem instalado nesta máquina (tinha só bibliotecas). O
**Cygwin também tem Rust** (pacotes `rust`, `cargo`, atualmente 1.91), mas
compila para o target `x86_64-pc-cygwin` — o `.exe` resultante depende de
`cygwin1.dll` e tem semântica POSIX; **não serve** para distribuir.

## A pegadinha do PATH (causa raiz do `ld returned 53 exit status`)

O `gcc.exe` é chamado com caminho absoluto, mas o **`cc1.exe`** (compilador
de verdade) mora em
`C:\msys64\ucrt64\lib\gcc\x86_64-w64-mingw32\<ver>\` e carrega as DLLs de
runtime (`libgcc_s_seh-1.dll`, `libstdc++-6.dll`, `libisl-23.dll`,
`libmpc-3.dll`, `libmpfr-6.dll`, `libgmp-10.dll`, `libwinpthread-1.dll`,
`libz-1.dll`, `libzstd.dll`) que ficam em `C:\msys64\ucrt64\bin`.

Sem `C:\msys64\ucrt64\bin` no `PATH`, a resolução de DLL do `cc1.exe` falha
com `STATUS_DLL_NOT_FOUND` (0xC0000135, exit `-1073741515`) — o `gcc` só
reporta `collect2.exe: error: ld returned 53 exit status`, que não deixa
clara a causa. **Sintoma:** até um hello world em C falha.

## Comando de build

```powershell
$env:Path = "C:\msys64\ucrt64\bin;" + $env:Path
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "C:\msys64\ucrt64\bin\gcc.exe"
& "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release -p xemonitor
```

A GUI (GTK4) precisa de mais duas variáveis — o `pkg-config` do msys2 e o
`PKG_CONFIG_PATH` onde estão os `.pc` do gtk4:

```powershell
$env:PKG_CONFIG       = "C:\msys64\ucrt64\bin\pkgconf.exe"
$env:PKG_CONFIG_PATH  = "C:\msys64\ucrt64\lib\pkgconfig"
& "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release -p xemonitor-gui
```

Escolha de tema no Windows: a GUI lê `AppsUseLightTheme` do registro e aplica a
paleta clara; no Linux ela perguta ao GTK. A bandeja do Windows é nativa
(`Shell_NotifyIcon`, `crates/xemonitor-gui/src/tray_win.rs`) e a decoração da
janela é a do sistema (`GTK_CSD=0` definido antes do `gtk::init`).

- Saída: `target\release\xemonitor.exe` (como o target GNU é o default, o
  cargo **não** cria `target\x86_64-pc-windows-gnu\release\`).
- Só o cliente: `-p xemonitor`. O bridge é Linux-only e a GUI é GTK4/Linux.
- `-v` **não** mostra o erro real do `ld`; para depurar, isole a chamada do
  `cc1.exe` com o `ucrt64\bin` no PATH.

## Verificação

```powershell
& target\release\xemonitor.exe --version   # xemonitor 0.8.20
```

O log vaipara `%APPDATA%\xemonitor\xemonitor-YYYY-MM-DD.log`
(`crates/xemonitor-core/src/paths.rs`).

## Utilitários GNU no Windows (opcional)

O pacman do msys2 também provê `head`, `tail`, `sed`, `grep`, `awk`... no
repositório **msys** (não.confundir com o ucrt64):

```powershell
& "C:\msys64\usr\bin\pacman.exe" -S --noconfirm --needed coreutils sed grep gawk diffutils findutils
```

Útil para rodar os scripts do repo fora do WSL. **Não** coloque
`C:\msys64\usr\bin` no PATH global do sistema (sombra comandos do Windows).