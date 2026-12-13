# Versionamento (fonte única: arquivo VERSION)

Desde v0.8.1, a versão do XeMonitor tem **uma única fonte de verdade**: o
arquivo `VERSION` na raiz do repo (uma linha, ex. `0.8.20`). Todos os
binários e o instalador derivam a versão dele. Bumpar = editar `VERSION`
(e, no Windows, `assets/xemonitor.rc` para os metadados do PE).

## Fluxo da versão

```
VERSION (raiz)  ──►  build.rs de cada crate (lê ../../VERSION via rustc-env)
                        ├── xemonitor        (XEMONITOR_VERSION; --version)
                        ├── xemonitor-bridge (XEMONITOR_BRIDGE_VERSION + build)
                        └── xemonitor-gui    (título da janela)
                  ──►  .github/workflows/release.yml
                        ├── build-linux: cargo build (musl p/ bridge)
                        └── build-windows: cargo build + MSI WiX
                  ──►  packaging/windows/wix/build_msi.ps1
                        └── wix build -d Version=$(cat VERSION)
                                   -d BridgeFullVersion=<VERSION>.<build>
```

## Saídas

- `xemonitor --version` → `xemonitor 0.8.20`
- `bridge --version` → `Xe. 0.8.20 bridge 042` (human);
  `bridge --print-version` → `0.8.20.042` (machine);
  `bridge --version-json` → `{"version":"0.8.20","bridge_build":"042","arch":"..."}`.
- `xemonitor-gui` → título da janela `XeMonitor 0.8.20`.
- Instalador → `XeMonitor-0.8.20-setup.msi`.
- Miniroot → `alpine-bridge-0.8.20.042-x86_64.tar.gz` (ver abaixo).

## Bridge build (contador)

Independente do bump de versão, o `bridge` tem um contador de build
(`BRIDGE_BUILD`, 3+ dígitos) que **auto-incrementa a cada
`cargo build` do bridge**, persistido em `target/.bridge_build`
(gitignored). Resolução em `crates/xemonitor-bridge/build.rs`:
env `XM_BRIDGE_BUILD` (CI) → arquivo `target/.bridge_build` (+1).
Paridade com o antigo `build.zig` (`zig-out/.bridge_build`).

> **Atenção (multi-máquina)**: `target/.bridge_build` é estado local
> gitignored — **não** viaja entre máquinas (Linux ↔ Windows) e some
> com `cargo clean`/troca de `target/`. Antes de compilar numa máquina
> nova, semear o arquivo com o último valor conhecido (maior sufixo
> entre os tarballs de `packaging/windows/miniroots/` e este doc).
> Registro: a contagem no Linux estava em **041** em 2026-12-11
> (miniroot gerado lá, não comitado); a geração Windows seguinte é a
> **042**. Compilar a partir de `001` regrediria a identidade e
> bilhetaria o instalador (compara `--print-version` da distro).
> Gerações seguintes (nunca reutilizar número já usado): **043**
> consumida numa tentativa de build no host (sem miniroot); **044**
> bridge `--stdio --http` (validado no E2E do instalador); **045**
> watchdog de stdout do modo stdio (miniroot atual, validado 2026-12-11);
> **046** identidade `0.8.21.046` para o release estável 0.8.21 (código do
> bridge inalterado desde a 045 — a mudança funcional da release é no
> instalador Windows: tarefa USB `Limited`, ver KNOWN_ISSUES #43);
> **047** identidade `0.8.22.047` para o release 0.8.22 (seletor de modo
> serial USB/Nativo no instalador + presets pré-criados + GUI com troca
> de modo em runtime);
> **048** identidade `0.8.23.048` para o release 0.8.23 (presets completos
> com server_mode/port embutidos, CRUD de presets na GUI, remoção do
> radio de modo separado);
> **049** identidade `0.8.24.049` para o release 0.8.24 (janela "Leitores"
> reorganizada: card único "Preset" com o combo no topo + todos os campos
> do leitor + CRUD no rodapé; cards separados de TCP/HTTP e Idioma —
> código do bridge inalterado desde a 046).

A identidade completa do bridge é `<VERSION>.<BRIDGE_BUILD>` — é ela
que nomeia o miniroot e que o instalador confere dentro da distro
(`bridge --print-version`).

## Geração do miniroot

`scripts/build_miniroot_rust.sh` (bash + Docker, roda no Linux/WSL Arch;
substitui os antigos `build_miniroot.sh`/`build_miniroot_ci.sh` do bridge
Zig, removidos na v0.8.17):

1. Pré-requisito: bridge musl compilado
   (`cargo build --release --target x86_64-unknown-linux-musl -p xemonitor-bridge`)
   e `alpine-minirootfs-*.tar.gz` na raiz do repo.
2. Lê `<VERSION>.<build>` do próprio binário (`--print-version`) e exige
   que o prefixo seja o `VERSION` atual.
3. Monta o rootfs: openrc + init script + autostart (fallback TCP) +
   prep + bridge pre-baked. `/etc/wsl.conf`: `[boot] command` →
   `xemonitor-bridge-prep.sh` (só modprobes — no modo direto quem lança
   o bridge é a sessão-pipe da GUI, KNOWN_ISSUES #42).
4. Valida no container: `--print-version` == nome do tarball,
   fake-scan via stdio, via TCP+HTTP e via `--stdio --http`
   (health + `/stream` + stdout da **mesma** fonte).
5. Exporta `alpine-bridge-<version>.<build>-x86_64.tar.gz` em
   `packaging/windows/miniroots/`, rolling 10, e copia para o nome
   fixo `alpine-bridge-current.tar.gz` (o que o MSI empacota).

O miniroot **validado** (import sob nome temporário, soak TCP, boot via
`wsl.conf`) é pré-condição para testar o instalador — ver
`docs/windows-installer-checklist.md` (P0).

## Bump (passo a passo)

1. Editar `VERSION` (ex.: `0.8.20` → `0.8.21`) **e**
   `Cargo.toml` `[workspace.package] version` (o `build.rs` valida a
   igualdade e falha se divergir).
2. Editar `assets/xemonitor.rc` (4 valores: FILEVERSION, PRODUCTVERSION,
   FileVersion string, ProductVersion string).
3. Recompilar tudo (`cargo build --release`) — o contador do bridge
   incrementa sozinho a cada build dele.
4. Regerar o miniroot (`scripts/build_miniroot_rust.sh`) p/ o novo
   `VERSION.<build>` e validar (checklist P0).
5. `packaging\windows\wix\build_msi.ps1` → lê `VERSION` e gera
   `dist\XeMonitor-<ver>-setup.msi` (recusa miniroot de outra versão).
6. Commit + push (release via tag `v*` no CI).

## Convenções / avisos

- **Nunca** bumpar versão editando binários/bat/CI direto: são derivados
  do `VERSION`.
- `Cargo.toml` usa placeholder `0.0.0` na prática — o `build.rs` de cada
  crate guarda de sincronia contra o `VERSION` e falha se divergirem.
- Ao recompilar o Windows, mate `xemonitor.exe`/`xemonitor-gui.exe`
  antes (o arquivo fica locked e o link falha com AccessDenied/53).
