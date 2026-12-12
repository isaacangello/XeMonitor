<#
.SYNOPSIS
  XeMonitor - instala/verifica os pre-requisitos do instalador MSI.
.DESCRIPTION
  O MSI do XeMonitor NAO instala dependencias: ele apenas as verifica
  (PreflightChecks) e aborta se faltarem. Este script e o passo anterior:
  prepara a maquina e pode ser rodado antes do MSI.

  Cuida de, nesta ordem:
    1. winget  (App Installer)
    2. WSL2    (wsl --install --no-distribution; pode exigir reboot)
    3. usbipd-win (via winget) + servico usbipd Automatic/Running

  Idempotente: rodar de novo apos reboot ou apos instalar pela Loja
  continua de onde parou. Nao instala a distro Alpine nem o XeMonitor:
  isso e papel do MSI.

  Uso normal (auto-eleva via UAC):
    pwsh -ExecutionPolicy Bypass -File .\install_prerequisites.ps1
  Somente verificacao (nao instala nada, nao pede elevacao):
    pwsh -ExecutionPolicy Bypass -File .\install_prerequisites.ps1 -NoElevate

  Codigo de saida: 0 = tudo pronto | 1 = algo faltando/falhou |
  2 = acao manual pendente (reboot ou instalar pela Microsoft Store).
#>
param(
    [switch]$NoElevate
)

$ErrorActionPreference = "Continue"
$Results = [ordered]@{}
$script:ManualPending = $false

function Test-IsAdmin {
    $p = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
    return $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

# Auto-elevacao: instalar recurso/WSL/usbipd exige admin.
if (-not $NoElevate -and -not (Test-IsAdmin)) {
    Write-Host "[privilegio] nao elevado - solicitando elevacao (UAC)..."
    $argList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"")
    $proc = Start-Process pwsh -ArgumentList $argList -Verb RunAs -Wait -PassThru
    exit $proc.ExitCode
}

function Mark($Name, $Status) {
    $Results[$Name] = $Status
    $mark = switch ($Status) { "PASS" { "[OK]    " } "MANUAL" { "[MANUAL]" } default { "[FALTA] " } }
    Write-Host ("{0} {1}" -f $mark, $Name)
}

function Test-Winget {
    $cmd = Get-Command winget -ErrorAction SilentlyContinue
    $exe = $null
    if ($cmd) { $exe = $cmd.Source }
    else {
        $alias = Join-Path $env:LOCALAPPDATA "Microsoft\WindowsApps\winget.exe"
        if (Test-Path $alias) { $exe = $alias }
    }
    if (-not $exe) { return $null }
    try {
        # Sem pipeline aqui: com cmdlet no pipe, $LASTEXITCODE nao e
        # atualizado pelo comando nativo (fica vazio) e o teste falha.
        $out = & $exe --version 2>$null
        if ($LASTEXITCODE -eq 0 -and $out) { return (($out | Select-Object -First 1).Trim()) }
    } catch { }
    return $null
}

function Ensure-Winget {
    Write-Host ""
    Write-Host "[1/3] winget (App Installer)"
    $v = Test-Winget
    if ($v) { Write-Host "      presente: winget $v"; return $true }
    Write-Host "      nao encontrado."
    if ($NoElevate) {
        Write-Host "      (-NoElevate: nada instalado; rode elevado ou instale o App Installer)"
        return $false
    }
    # Tentativa 1: pacote atual via aka.ms (resolve dependencias da Loja).
    try {
        Write-Host "      tentando Add-AppxPackage https://aka.ms/getwinget ..."
        Add-AppxPackage -Path "https://aka.ms/getwinget" -ErrorAction Stop
    } catch { Write-Host "      tentativa 1 falhou: $($_.Exception.Message)" }
    $v = Test-Winget
    if ($v) { Write-Host "      instalado: winget $v"; return $true }
    # Tentativa 2 (receita do instalador legado): registrar pacote ja staged.
    try {
        Write-Host "      tentando registrar Microsoft.DesktopAppInstaller staged ..."
        Add-AppxPackage -RegisterByFamilyName -MainPackage Microsoft.DesktopAppInstaller_8wekyb3d8bbwe -ErrorAction Stop
    } catch { Write-Host "      tentativa 2 falhou: $($_.Exception.Message)" }
    $v = Test-Winget
    if ($v) { Write-Host "      instalado: winget $v"; return $true }
    # Ultimo recurso: pagina do App Installer na Microsoft Store (clique do usuario).
    Write-Host "      abrindo a Microsoft Store: instale o 'App Installer' e rode este script de novo."
    try { Start-Process "ms-windows-store://pdp/?productid=9NBLGGH4NNS1" } catch { }
    $script:ManualPending = $true
    return $false
}

function Test-Wsl {
    try {
        & wsl.exe --status *> $null
        return ($LASTEXITCODE -eq 0)
    } catch { return $false }
}

function Test-PendingReboot {
    return (Test-Path "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending") -or
           (Test-Path "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired")
}

function Ensure-Wsl {
    Write-Host ""
    Write-Host "[2/3] WSL2"
    if (Test-Wsl) { Write-Host "      presente (wsl --status OK)."; return $true }
    Write-Host "      nao funcional (wsl --status falhou)."
    if ($NoElevate) {
        Write-Host "      (-NoElevate: nada instalado; rode elevado)"
        return $false
    }
    Write-Host "      tentando: wsl --install --no-distribution ..."
    try { & wsl.exe --install --no-distribution 2>&1 | Out-String | Write-Host } catch { Write-Host "      $($_.Exception.Message)" }
    if (Test-Wsl) { Write-Host "      WSL instalado e funcional."; return $true }
    # Fallback pre-wsl.exe moderno (Win10 antigo): habilitar features via DISM.
    Write-Host "      fallback: habilitando features do Windows via DISM (sem reiniciar agora)..."
    & dism.exe /online /enable-feature /featurename:Microsoft-Windows-Subsystem-Linux /all /norestart 2>&1 | Select-Object -Last 3 | Out-String | Write-Host
    & dism.exe /online /enable-feature /featurename:VirtualMachinePlatform /all /norestart 2>&1 | Select-Object -Last 3 | Out-String | Write-Host
    if (Test-Wsl) { Write-Host "      WSL funcional apos habilitar features."; return $true }
    $script:ManualPending = $true
    if (Test-PendingReboot) {
        Write-Host "      reinicio pendente: REINICIE o Windows e rode este script de novo."
    } else {
        Write-Host "      apos a instalacao, o WSL geralmente exige REINICIAR: reinicie e rode de novo."
    }
    return $false
}

function Find-Usbipd {
    foreach ($c in @("C:\Program Files\usbipd-win\usbipd.exe", "C:\Program Files (x86)\usbipd-win\usbipd.exe")) {
        if (Test-Path $c) { return $c }
    }
    return $null
}

function Ensure-UsbipdService {
    $svc = Get-Service usbipd -ErrorAction SilentlyContinue
    if (-not $svc) { return }
    if ($NoElevate) {
        Write-Host "      servico usbipd: $($svc.Status) ($($svc.StartType)) [NoElevate: nao ajustado]"
        return
    }
    try {
        if ($svc.StartType -ne "Automatic") { Set-Service usbipd -StartupType Automatic -ErrorAction Stop }
        if ($svc.Status -ne "Running") { Start-Service usbipd -ErrorAction Stop }
        Write-Host "      servico usbipd: $($svc.Status) (Automatic)"
    } catch {
        Write-Host "      servico usbipd: nao ajustado ($($_.Exception.Message))"
    }
}

function Ensure-Usbipd {
    Write-Host ""
    Write-Host "[3/3] usbipd-win"
    $exe = Find-Usbipd
    if ($exe) {
        Write-Host "      presente: $exe"
        Ensure-UsbipdService
        return $true
    }
    Write-Host "      nao encontrado."
    if ($NoElevate) {
        Write-Host "      (-NoElevate: nada instalado; rode elevado)"
        return $false
    }
    if (Test-Winget) {
        Write-Host "      instalando via winget (id: usbipd) ..."
        & winget install usbipd --accept-package-agreements --accept-source-agreements 2>&1 | Out-String | Write-Host
        $exe = Find-Usbipd
        if ($exe) {
            Write-Host "      instalado: $exe"
            Ensure-UsbipdService
            return $true
        }
        Write-Host "      winget terminou mas usbipd.exe nao apareceu nos caminhos esperados."
    } else {
        Write-Host "      winget indisponivel (passo 1), nao da para instalar o usbipd agora."
    }
    Write-Host "      instalacao manual: https://github.com/dorssel/usbipd-win/releases"
    $script:ManualPending = $true
    return $false
}

Write-Host "=========================================================="
Write-Host " XeMonitor - pre-requisitos (winget / WSL2 / usbipd-win)"
Write-Host "=========================================================="
if ($NoElevate) { Write-Host "[modo] -NoElevate (somente verificacao)" }
elseif (Test-IsAdmin) { Write-Host "[modo] elevado (admin)" }

$okWinget = Ensure-Winget
Mark "winget" $(if ($okWinget) { "PASS" } elseif ($script:ManualPending) { "MANUAL" } else { "FALTA" })

$okWsl = Ensure-Wsl
Mark "WSL2" $(if ($okWsl) { "PASS" } elseif ($script:ManualPending) { "MANUAL" } else { "FALTA" })

$okUsbipd = Ensure-Usbipd
Mark "usbipd-win" $(if ($okUsbipd) { "PASS" } elseif ($script:ManualPending) { "MANUAL" } else { "FALTA" })

Write-Host ""
Write-Host "=========================================================="
if ($okWinget -and $okWsl -and $okUsbipd) {
    Write-Host " RESULTADO: PASS - pre-requisitos prontos."
    Write-Host " Proximo passo: instale o XeMonitor com o MSI"
    Write-Host " (XeMonitor-<versao>-setup.msi) - duplo clique + UAC."
    exit 0
}
if ($script:ManualPending) {
    Write-Host " RESULTADO: acao manual pendente (reboot ou Microsoft Store)."
    Write-Host " Faca o passo indicado acima e rode este script de novo."
    exit 2
}
Write-Host " RESULTADO: FALTA dependencia(s) - veja as linhas [FALTA] acima."
exit 1
