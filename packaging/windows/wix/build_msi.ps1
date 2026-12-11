# build_msi.ps1 — gera o MSI do XeMonitor (WiX v5, sem nenhum .cmd).
#
# Uso:  pwsh -File packaging\windows\wix\build_msi.ps1 [-NoBuild]
#   -NoBuild  nao recompila o cliente Rust (usa o target\release existente)
#
# A versao vem do arquivo VERSION (raiz do repo) — fonte unica, igual ao
# build.rs. Saida: packaging\windows\dist\XeMonitor-<ver>-setup.msi
param(
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\..\.."
$wixDir = $PSScriptRoot

# ---- versao (fonte unica) ----
$version = (Get-Content "$root\VERSION" -Raw).Trim()
if ([string]::IsNullOrWhiteSpace($version)) { throw "VERSION vazio" }
Write-Host "[wix] versao (VERSION): $version"

# ---- 1. cliente + GUI Rust (docs/windows-build.md) ----
if (-not $NoBuild) {
    $env:Path = "C:\msys64\ucrt64\bin;" + $env:Path
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "C:\msys64\ucrt64\bin\gcc.exe"
    $env:PKG_CONFIG = "C:\msys64\ucrt64\bin\pkgconf.exe"
    $env:PKG_CONFIG_PATH = "C:\msys64\ucrt64\lib\pkgconfig"
    Write-Host "[wix] compilando cliente + GUI (cargo build --release -p xemonitor -p xemonitor-gui)..."
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release -p xemonitor -p xemonitor-gui
    if ($LASTEXITCODE -ne 0) { throw "cargo build falhou ($LASTEXITCODE)" }
}
$exe = "$root\target\release\xemonitor.exe"
$guiExe = "$root\target\release\xemonitor-gui.exe"
if (-not (Test-Path $exe)) { throw "cliente nao encontrado: $exe" }
if (-not (Test-Path $guiExe)) { throw "GUI nao encontrada: $guiExe" }
Write-Host "[wix] cliente: $((Get-Item $exe).Length) bytes, GUI: $((Get-Item $guiExe).Length) bytes"

# ---- 1b. runtime GTK4 (fecho de DLLs do msys2 ucrt64) ----
$gtkDir = "$wixDir\gtk"
New-Item -ItemType Directory -Force -Path $gtkDir | Out-Null
$gtkDlls = @("libbrotlicommon.dll","libbrotlidec.dll","libbz2-1.dll","libcairo-2.dll","libcairo-gobject-2.dll","libcairo-script-interpreter-2.dll","libdatrie-1.dll","libdeflate.dll","libepoxy-0.dll","libexpat-1.dll","libffi-8.dll","libfontconfig-1.dll","libfreetype-6.dll","libfribidi-0.dll","libgcc_s_seh-1.dll","libgdk_pixbuf-2.0-0.dll","libgio-2.0-0.dll","libglib-2.0-0.dll","libgmodule-2.0-0.dll","libgobject-2.0-0.dll","libgraphene-1.0-0.dll","libgraphite2.dll","libgstallocators-1.0-0.dll","libgstaudio-1.0-0.dll","libgstbase-1.0-0.dll","libgstd3d12-1.0-0.dll","libgstd3dshader-1.0-0.dll","libgstgl-1.0-0.dll","libgstpbutils-1.0-0.dll","libgstplay-1.0-0.dll","libgstreamer-1.0-0.dll","libgsttag-1.0-0.dll","libgstvideo-1.0-0.dll","libgtk-4-1.dll","libharfbuzz-0.dll","libharfbuzz-subset-0.dll","libiconv-2.dll","libintl-8.dll","libjbig-0.dll","libjpeg-8.dll","libLerc.dll","liblzma-5.dll","liblzo2-2.dll","liborc-0.4-0.dll","libpango-1.0-0.dll","libpangocairo-1.0-0.dll","libpangoft2-1.0-0.dll","libpangowin32-1.0-0.dll","libpcre2-8-0.dll","libpixman-1-0.dll","libpng16-16.dll","libsharpyuv-0.dll","libstdc++-6.dll","libthai-0.dll","libtiff-6.dll","libwebp-7.dll","libwinpthread-1.dll","libz-1.dll","libzstd.dll","zlib1.dll")
$missing = @()
foreach ($dll in $gtkDlls) {
    $src = "C:\msys64\ucrt64\bin\$dll"
    if (Test-Path $src) {
        Copy-Item $src "$gtkDir\$dll" -Force
    } else {
        $missing += $dll
    }
}
if ($missing.Count -gt 0) { throw "DLLs GTK nao encontradas: $($missing -join ', ')" }
Write-Host "[wix] runtime GTK4: $($gtkDlls.Count) DLLs copiadas para gtk\"

# ---- 2. miniroot versionado (gate P0 do checklist) ----
# Identidade: alpine-bridge-<VERSION>.<BRIDGE_BUILD>-x86_64.tar.gz.
# Recusar MSI se nao houver tarball da versao atual — foi assim que um
# bridge 0.8.16 entrou num MSI 0.8.20 (docs/windows-installer-checklist.md).
$miniroots = "$root\packaging\windows\miniroots"
$current = "$miniroots\alpine-bridge-current.tar.gz"
$rx = '^alpine-bridge-(\d+\.\d+\.\d+)\.(\d+)-x86_64\.tar\.gz$'
$chosen = $null
$bridgeFullVersion = $null
Get-ChildItem $miniroots -Filter "alpine-bridge-*.tar.gz" -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match $rx -and $Matches[1] -eq $version } |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1 | ForEach-Object { $chosen = $_ }
if (-not $chosen) {
    throw "nenhum miniroot alpine-bridge-$version.<build>-x86_64.tar.gz em packaging\windows\miniroots\ — gere e valide antes (scripts/build_miniroot_rust.sh; checklist P0)"
}
if ($chosen.Name -match $rx) { $bridgeFullVersion = "$($Matches[1]).$($Matches[2])" }
Copy-Item $chosen.FullName $current -Force
Write-Host "[wix] miniroot: $($chosen.Name) (bridge $bridgeFullVersion) -> alpine-bridge-current.tar.gz"
Write-Host "[wix] miniroot: $((Get-Item $current).Length) bytes"

# ---- 3. custom actions (exe auxiliar net48, sem .cmd) ----
# NAO usamos DTF/SFXCA: o stub SFXCA falha com 0x80131700 em maquinas sem
# .NET 3.5 (padrao no Windows 10/11 limpo). O exe bind o CLR4 normalmente.
$caDir = "$wixDir\InstallActions"
Write-Host "[wix] compilando InstallActions (dotnet build)..."
& "C:\Program Files\dotnet\dotnet.exe" build "$caDir\XeMonitor.InstallActions.csproj" -c Release -o "$caDir\build" --nologo -v q
if ($LASTEXITCODE -ne 0) { throw "build das InstallActions falhou ($LASTEXITCODE)" }

# ---- 4. MSI ----
$outDir = "$root\packaging\windows\dist"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$msi = "$outDir\XeMonitor-$version-setup.msi"
Remove-Item $msi -Force -ErrorAction SilentlyContinue

$env:Path = "$env:USERPROFILE\.dotnet\tools;" + $env:Path
$caBuildDir = "$caDir\build"
Push-Location $wixDir
try {
    & wix build XeMonitor.wxs `
        -o $msi `
        -d Version=$version `
        -d BridgeFullVersion=$bridgeFullVersion `
        -d "CaDir=$caBuildDir" `
        -arch x64 `
        -ext WixToolset.UI.wixext `
        -b "$root"
    if ($LASTEXITCODE -ne 0) { throw "wix build falhou ($LASTEXITCODE)" }
} finally {
    Pop-Location
}

Write-Host ""
Write-Host "[wix] OK -> $msi ($((Get-Item $msi).Length) bytes)"
Write-Host "[wix] instale com: msiexec /i `"$msi`" /l*v xm-install.log"