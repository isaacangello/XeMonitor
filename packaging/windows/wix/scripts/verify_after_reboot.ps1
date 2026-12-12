<#
.SYNOPSIS
  XeMonitor - verificacao pre/pos-reinicio (protocolo docs/restart-test-protocol.md).
  -Phase Pre:  snapshot do estado bom (tarefas, servico, conf, processos, health).
  -Phase Post: confere a cadeia pos-logon (gatilhos, processos, health, distro,
                pidfile, usbipd) e imprime PASS/FAIL por item.
  ASCII puro de proposito (parse seguro em qualquer codepage).
#>
param(
    [Parameter(Mandatory = $true)][ValidateSet("Pre", "Post")][string]$Phase
)

$ErrorActionPreference = "Continue"
$Results = @()
function Check($Name, $Ok, $Detail) {
    $script:Results += [pscustomobject]@{ Item = $Name; Ok = [bool]$Ok; Detail = $Detail }
    $mark = if ($Ok) { "PASS" } else { "FAIL" }
    Write-Host ("[{0}] {1} -- {2}" -f $mark, $Name, $Detail)
}

$confPath = Join-Path $env:APPDATA "xemonitor\xemonitor-gui.conf"
$conf = @{}
if (Test-Path $confPath) {
    Get-Content $confPath | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { $conf[$Matches[1].Trim()] = $Matches[2].Trim() }
    }
}
$health = $null
try {
    $health = (Invoke-WebRequest -UseBasicParsing -Uri "http://127.0.0.1:9001/health" -TimeoutSec 5).StatusCode
} catch { $health = "recusada" }

$gui = Get-Process xemonitor-gui -ErrorAction SilentlyContinue
$cli = Get-Process xemonitor -ErrorAction SilentlyContinue
$usbipdSvc = Get-Service usbipd -ErrorAction SilentlyContinue
$usbipdExe = "C:\Program Files\usbipd-win\usbipd.exe"
$attached = $false
if (Test-Path $usbipdExe) {
    $attached = [bool](& $usbipdExe list 2>&1 | Select-String "1a86:7523.*Attached")
}
$bridgeVer = $null
$bridgePids = $null
try {
    $bridgeVer = (wsl -d Alpine -u root -- /usr/local/bin/xemonitor-bridge --print-version 2>$null)
    $bridgePids = (wsl -d Alpine -u root -- pidof xemonitor-bridge 2>$null)
} catch { }
# Ground truth da serial DENTRO da Alpine: health 200 + bridge no ar nao
# bastam (bridge deviceless passou assim num reboot com attach falho).
$ttyOk = $false
try {
    & wsl -d Alpine -u root -- test -e /dev/ttyUSB0 2>$null
    $ttyOk = ($LASTEXITCODE -eq 0)
} catch { }

if ($Phase -eq "Pre") {
    Check "conf auto_start/transport" ($conf["auto_start"] -eq "true" -and $conf["transport"] -eq "direct") `
        ("auto_start={0} transport={1} server_mode={2}" -f $conf["auto_start"], $conf["transport"], $conf["server_mode"])
    Check "health 9001" ($health -eq 200) "status=$health"
    Check "GUI+cliente de pe" ([bool]$gui -and [bool]$cli) `
        ("gui={0} cliente={1}" -f ($gui.Id -join ","), ($cli.Id -join ","))
    Check "servico usbipd" ($usbipdSvc -and $usbipdSvc.Status -eq "Running" -and $usbipdSvc.StartType -eq "Automatic") `
        ("status={0} start={1}" -f $usbipdSvc.Status, $usbipdSvc.StartType)
    Check "CH340 Attached" $attached "usbipd list 1a86:7523"
    Check "ttyUSB0 na Alpine" $ttyOk "test -e /dev/ttyUSB0"
    Check "bridge na distro (1 pid)" ((@($bridgePids -split '\s+' | Where-Object { $_ }).Count) -eq 1) `
        ("versao={0} pids={1}" -f $bridgeVer, $bridgePids)
    foreach ($tn in "XeMonitor-App", "XeMonitor-USB-Attach") {
        $xml = schtasks /query /TN $tn /xml 2>$null | Out-String
        Check "gatilho de logon $tn" ($xml -match "<LogonTrigger>") `
            $(if ($xml -match "<LogonTrigger>") { "LogonTrigger presente" } else { "AUSENTE - tarefa nao dispara no logon!" })
    }
    $snapDir = Join-Path $env:TEMP "xemonitor-reboot-check"
    New-Item -ItemType Directory -Force -Path $snapDir | Out-Null
    $snap = Join-Path $snapDir "pre-reboot.txt"
    "XeMonitor pre-reboot snapshot - $(Get-Date -Format o)" | Out-File -Encoding ascii $snap
    $Results | Format-Table -AutoSize | Out-String | Out-File -Encoding ascii -Append $snap
    ("conhost={0} boot={1}" -f (Get-Process conhost -ErrorAction SilentlyContinue).Count,
        (Get-CimInstance Win32_OperatingSystem).LastBootUpTime) | Out-File -Encoding ascii -Append $snap
    Write-Host ""
    Write-Host "Snapshot salvo em $snap"
    Write-Host "Pre-voo OK? Reinicie (Reiniciar, nao Desligar) e rode: verify_after_reboot.ps1 -Phase Post"
}
else {
    $boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
    $upMin = [int]((Get-Date) - $boot).TotalMinutes
    Check "sistema reiniciou ha pouco" ($upMin -lt 120) ("boot={0} (ha {1} min)" -f $boot, $upMin)
    foreach ($tn in "XeMonitor-App", "XeMonitor-USB-Attach") {
        $info = Get-ScheduledTaskInfo -TaskName $tn -ErrorAction SilentlyContinue
        $last = if ($info) { $info.LastRunTime } else { $null }
        $fresh = $last -and ($last -gt $boot.AddMinutes(-2))
        Check "tarefa $tn disparou pos-boot" $fresh ("ultima_execucao={0} resultado={1}" -f $last, $info.LastTaskResult)
    }
    Check "GUI+cliente de pe" ([bool]$gui -and [bool]$cli) `
        ("gui={0} cliente={1}" -f ($gui.Id -join ","), ($cli.Id -join ","))
    Check "health 9001 (bridge do pipe)" ($health -eq 200) "status=$health"
    Check "CH340 Attached" $attached "usbipd list 1a86:7523"
    Check "ttyUSB0 na Alpine" $ttyOk "test -e /dev/ttyUSB0"
    $npids = @($bridgePids -split '\s+' | Where-Object { $_ })
    Check "bridge unico na distro" ($npids.Count -eq 1) ("versao={0} pids={1}" -f $bridgeVer, $bridgePids)
    # pidfile deve apontar para os PIDs vivos do par
    $pidfile = Join-Path $env:APPDATA "xemonitor\xemonitor-pipe.pids"
    $filePids = @()
    if (Test-Path $pidfile) { $filePids = @(Get-Content $pidfile | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
    $liveOk = $cli -and ($filePids -contains [string]$cli.Id)
    Check "pidfile consistente" $liveOk ("arquivo=[{0}] cliente_vivo={1}" -f ($filePids -join ","), $cli.Id)
    Check "conf auto_start/transport" ($conf["auto_start"] -eq "true" -and $conf["transport"] -eq "direct") `
        ("auto_start={0} transport={1}" -f $conf["auto_start"], $conf["transport"])
    $fails = @($Results | Where-Object { -not $_.Ok }).Count
    Write-Host ""
    if ($fails -eq 0) {
        Write-Host "VEREDITO: PASS - cadeia de boot integra (USB attach + GUI + pipe + health)."
        Write-Host "Resta o teste fisico: Win+R notepad (NAO elevado) em foreground + escanear."
    } else {
        Write-Host "VEREDITO: FAIL ($fails item(ns)) - ver troubleshooting no protocolo."
    }
    exit $fails
}
