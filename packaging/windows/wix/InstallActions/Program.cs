using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;

/// <summary>
/// Acoes do instalador MSI do XeMonitor como EXE console .NET Framework 4.8.
///
/// Por que exe (e nao DTF/SFXCA): o stub SFXCA do WiX usa o shim CLR v2 para
/// enumerar runtimes e FALHA com 0x80131700 ("Failed to get requested CLR
/// info") em maquinas sem o .NET 3.5 (padrao no Windows 10/11 limpo), mesmo
/// com o 4.8 presente — confirmado em issues reais (wixtoolset #2477/#4018,
/// CouchDB, KB2887822). Um exe net48 com supportedRuntime no proprio header
/// bind o CLR4 pelo caminho normal, sem depender do 3.5.
///
/// Uso (via CustomAction type-38 do MSI):
///   XeMonitor.InstallActions.exe &lt;Acao&gt; &lt;caminho-de-xemonitor.exe&gt; [REMOVEWSLDATA]
/// O caminho de xemonitor.exe serve apenas para derivar INSTALLFOLDER
/// (Path.GetDirectoryName) — o arquivo nao precisa existir ainda.
/// Exit code 0 = sucesso; 1 = falha (so para acoes criticas).
/// </summary>
internal static class Program
{
    private static string _logPath;
    private static string _installFolder = @"C:\Program Files\XeMonitor";
    private static string _expectedBridgeVersion = "";

    private static void Log(string msg)
    {
        string line = string.Format("[{0}] {1}", DateTime.Now.ToString("HH:mm:ss"), msg);
        Console.Error.WriteLine(line);
        try
        {
            if (_logPath != null) File.AppendAllText(_logPath, line + "\r\n");
        }
        catch { }
    }

    private static int Main(string[] args)
    {
        try
        {
            string logDir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
                "XeMonitor");
            try { Directory.CreateDirectory(logDir); } catch { }
            _logPath = Path.Combine(logDir, "install-actions.log");

            if (args.Length >= 2 && !string.IsNullOrEmpty(args[1]))
            {
                string dir = Path.GetDirectoryName(args[1]);
                if (!string.IsNullOrEmpty(dir)) _installFolder = dir.TrimEnd('\\');
            }

            string action = args.Length >= 1 ? args[0] : "";
            string removeWslData = args.Length >= 3 ? args[2] : "0";
            if (args.Length >= 4 && !string.IsNullOrEmpty(args[3]))
                _expectedBridgeVersion = args[3].Trim();
            Log("InstallActions: acao=" + action + ", installFolder=" + _installFolder);

            switch (action)
            {
                case "PreflightChecks":        return Preflight() ? 0 : 1;
                case "DetectAndRemoveInno":    return DetectAndRemoveInno() ? 0 : 0;
                case "ReadExistingConf":       return ReadExistingConf() ? 0 : 1;
                case "DetectSerialHardware":   return DetectSerialHardware() ? 0 : 1;
                case "ImportWSLDistro":        return ImportWSLDistro() ? 0 : 1;
                case "AttachUsbNow":           return AttachUsbNow() ? 0 : 0;
                case "ScheduleUsbAttach":      return ScheduleUsbAttach() ? 0 : 1;
                case "ScheduleApp":            return ScheduleApp() ? 0 : 1;
                case "WriteConf":              return WriteConf() ? 0 : 1;
                case "RemoveAll":              return RemoveAll(removeWslData) ? 0 : 0;
                default:
                    Log("Acao desconhecida: " + action);
                    return 0;
            }
        }
        catch (Exception ex)
        {
            Log("ERRO nao tratado: " + ex.Message);
            Log(ex.ToString());
            return 1;
        }
    }

    // ==================== acoes ====================

    // Pre-voo SOMENTE LEITURA: roda ANTES de remover a instalacao anterior.
    // Falha aqui aborta o MSI com o sistema intacto (checklist Fase 0).
    private static bool Preflight()
    {
        bool ok = true;

        Log("[Preflight] OS64=" + Environment.Is64BitOperatingSystem);
        if (!Environment.Is64BitOperatingSystem)
        {
            Log("[Preflight] FALHA: sistema operacional nao e 64 bits");
            ok = false;
        }

        try
        {
            using (var baseKey = Microsoft.Win32.RegistryKey.OpenBaseKey(
                       Microsoft.Win32.RegistryHive.LocalMachine,
                       Microsoft.Win32.RegistryView.Registry64))
            using (var k = baseKey.OpenSubKey(@"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full"))
            {
                int rel = k != null ? Convert.ToInt32(k.GetValue("Release") ?? 0) : 0;
                Log("[Preflight] .NET Framework 4.x Release=" + rel);
                if (rel < 528040)
                {
                    Log("[Preflight] FALHA: .NET Framework 4.8 nao detectado (Release>=528040)");
                    ok = false;
                }
            }
        }
        catch (Exception ex)
        {
            Log("[Preflight] FALHA ao checar .NET: " + ex.Message);
            ok = false;
        }

        RunProcess("wsl.exe", "--status", 20000, out int wexit, out string werr);
        Log("[Preflight] wsl --status exit=" + wexit);
        if (wexit != 0)
        {
            Log("[Preflight] FALHA: WSL nao funcional: " + werr);
            ok = false;
        }

        string usbipd = FindUsbipd();
        Log("[Preflight] usbipd=" + (usbipd ?? "NAO ENCONTRADO"));
        if (usbipd == null)
        {
            Log("[Preflight] FALHA: usbipd-win nao encontrado (necessario p/ attach do CH340)");
            ok = false;
        }

        try
        {
            string sysDrive = Path.GetPathRoot(Environment.SystemDirectory);
            var di = new DriveInfo(sysDrive);
            Log("[Preflight] disco livre em " + sysDrive + ": " + di.AvailableFreeSpace + " bytes");
            if (di.AvailableFreeSpace < 1073741824L)
            {
                Log("[Preflight] FALHA: menos de 1 GB livre (VHDX do WSL precisa de espaco)");
                ok = false;
            }
        }
        catch (Exception ex)
        {
            Log("[Preflight] FALHA ao checar disco: " + ex.Message);
            ok = false;
        }

        Log("[Preflight] resultado: " + (ok ? "OK" : "FALHAS — instalacao abortada antes de tocar no sistema"));
        return ok;
    }

    // Attach imediato do CH340 (Fase 5): nao-bloqueante. A tarefa de
    // logon XeMonitor-USB-Attach garante os proximos logins.
    private static bool AttachUsbNow()
    {
        try
        {
            // So executa se modo USB
            if (GetDetectProp("SerialMode") != "usb")
            {
                Log("[AttachUsbNow] Modo nao e USB — pulando attach");
                return true;
            }

            string usbipd = FindUsbipd();
            if (usbipd == null)
            {
                Log("[AttachUsbNow] usbipd nao encontrado (ignorado)");
                return true;
            }
            string outp = RunProcess(usbipd, "attach --wsl --hardware-id 1a86:7523",
                60000, out int exit, out string err);
            Log("[AttachUsbNow] exit=" + exit + " out=" + (outp ?? "").Trim() + " err=" + (err ?? "").Trim());
            string tty = RunWsl("Alpine", "ls /dev/ttyUSB* 2>/dev/null");
            Log("[AttachUsbNow] ttyUSB na distro: " + tty);
            return true;
        }
        catch (Exception ex)
        {
            Log("[AttachUsbNow] Erro (ignorado): " + ex.Message);
            return true;
        }
    }

    private static bool DetectAndRemoveInno()
    {
        try
        {
            string programFiles = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "XeMonitor");

            string[] candidates =
            {
                Path.Combine(programFiles, "unins000.exe"),
                Path.Combine(programFiles, "unins001.exe"),
                Path.Combine(_installFolder, "unins000.exe"),
                Path.Combine(_installFolder, "unins001.exe")
            };

            foreach (string path in candidates)
            {
                if (File.Exists(path))
                {
                    Log("[DetectAndRemoveInno] Inno encontrado: " + path);
                    var psi = new ProcessStartInfo
                    {
                        FileName = path,
                        Arguments = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART",
                        UseShellExecute = true,
                        CreateNoWindow = true
                    };
                    Process p = Process.Start(psi);
                    if (p != null) { p.WaitForExit(60000); Log("[DetectAndRemoveInno] Inno removido, exit: " + p.ExitCode); }
                    // O desinstalador do Inno costuma SOBREVIVER a propria
                    // remocao (ele nao apaga a si mesmo em uso). Sem limpar
                    // a sobra, o unins000.exe fica residuo em {app} apos o
                    // install (observado no E2E 2026-12-11).
                    foreach (string leftover in candidates)
                    {
                        try
                        {
                            if (File.Exists(leftover))
                            {
                                File.Delete(leftover);
                                Log("[DetectAndRemoveInno] residuo removido: " + leftover);
                            }
                        }
                        catch (Exception ex2)
                        {
                            Log("[DetectAndRemoveInno] residuo nao removido (" + leftover + "): " + ex2.Message);
                        }
                    }
                    break;
                }
            }

            RemoveScheduledTask("XeMonitor-USB-Attach");
            RemoveScheduledTask("XeMonitor-Bridge");
            RemoveScheduledTask("XeMonitor-App");
            RemoveScheduledTask("XeMonitor-Bridge-Watchdog");
            return true;
        }
        catch (Exception ex)
        {
            Log("[DetectAndRemoveInno] Erro (ignorado): " + ex.Message);
            return true;
        }
    }

    // Le conf existente (upgrade) para preservar modo atual
    private static bool ReadExistingConf()
    {
        try
        {
            string configDir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "xemonitor");
            string confPath = Path.Combine(configDir, "xemonitor-gui.conf");
            if (!File.Exists(confPath))
            {
                Log("[ReadExistingConf] conf nao existe (install limpo)");
                return true;
            }

            foreach (string line in File.ReadAllLines(confPath))
            {
                int eq = line.IndexOf('=');
                if (eq > 0)
                {
                    string key = line.Substring(0, eq).Trim();
                    string val = line.Substring(eq + 1).Trim();
                    if (key == "server_mode")
                    {
                        if (val == "wsl")
                        {
                            Log("[ReadExistingConf] modo existente: usb (server_mode=wsl)");
                            SetDetectProp("UpgradePreserveMode", "1");
                            SetDetectProp("SerialMode", "usb");
                        }
                        else if (val == "direct")
                        {
                            Log("[ReadExistingConf] modo existente: native (server_mode=direct)");
                            SetDetectProp("UpgradePreserveMode", "1");
                            SetDetectProp("SerialMode", "com_port");
                        }
                    }
                    else if (key == "port" && val.StartsWith("COM", StringComparison.OrdinalIgnoreCase))
                    {
                        SetDetectProp("NativePort", val.ToUpperInvariant());
                        Log("[ReadExistingConf] porta nativa existente: " + val);
                    }
                }
            }
            return true;
        }
        catch (Exception ex)
        {
            Log("[ReadExistingConf] Erro (ignorado): " + ex.Message);
            return true;
        }
    }

    // Detecta hardware serial: CH340 (1a86:7523) + portas COM nativas
    private static bool DetectSerialHardware()
    {
        try
        {
            // 1. Enumera portas COM nativas via WMI (Win32_SerialPort)
            string comPorts = DetectComPorts();
            if (!string.IsNullOrEmpty(comPorts))
            {
                SetDetectProp("DetectedComPorts", comPorts);
                SetDetectProp("DetectedComPortsText", "Detectadas: " + comPorts.Replace(";", ", "));
                Log("[DetectSerialHardware] COM detectadas: " + comPorts);
            }
            else
            {
                SetDetectProp("DetectedComPorts", "");
                SetDetectProp("DetectedComPortsText", "Nenhuma porta COM nativa detectada");
                Log("[DetectSerialHardware] nenhuma COM nativa detectada");
            }

            // 2. Verifica CH340 via usbipd (se instalado) ou SetupAPI
            bool hasCh340 = DetectCh340();
            SetDetectProp("DetectedCh340", hasCh340 ? "1" : "0");
            SetDetectProp("DetectedCh340Status", hasCh340
                ? "CH340 detectado: SIM (usbipd/SetupAPI)"
                : "CH340 detectado: NAO");
            Log("[DetectSerialHardware] CH340: " + (hasCh340 ? "SIM" : "NAO"));

            // 3. Default inteligente (so se nao for upgrade preservando modo)
            string preserve = GetDetectProp("UpgradePreserveMode");
            if (preserve != "1")
            {
                if (hasCh340 && string.IsNullOrEmpty(comPorts))
                {
                    SetDetectProp("SerialMode", "usb");
                    Log("[DetectSerialHardware] default -> usb (so CH340)");
                }
                else if (!hasCh340 && !string.IsNullOrEmpty(comPorts))
                {
                    SetDetectProp("SerialMode", "com_port");
                    string firstCom = comPorts.Split(';')[0];
                    SetDetectProp("NativePort", firstCom);
                    Log("[DetectSerialHardware] default -> com_port (porta " + firstCom + ")");
                }
                else if (hasCh340 && !string.IsNullOrEmpty(comPorts))
                {
                    // Ambos: default usb (compat), mas dialog mostra os dois
                    SetDetectProp("SerialMode", "usb");
                    string firstCom = comPorts.Split(';')[0];
                    SetDetectProp("NativePort", firstCom);
                    Log("[DetectSerialHardware] default -> usb (ambos presentes)");
                }
                else
                {
                    // Nenhum: default usb (instala WSL/Alpine para caso futuro)
                    SetDetectProp("SerialMode", "usb");
                    Log("[DetectSerialHardware] default -> usb (nenhum detectado)");
                }
            }
            return true;
        }
        catch (Exception ex)
        {
            Log("[DetectSerialHardware] Erro: " + ex.Message);
            Log(ex.ToString());
            return false;
        }
    }

    // Helpers para detectar hardware
    private static string DetectComPorts()
    {
        try
        {
            // Usa WMI Win32_SerialPort para enumerar portas seriais fisicas
            // Filtra: Status OK, PNPDeviceID nao contem "VCP" / "USB" (heuristica)
            using (var searcher = new System.Management.ManagementObjectSearcher(
                "SELECT DeviceID, PNPDeviceID, Status FROM Win32_SerialPort WHERE Status='OK'"))
            {
                var ports = new System.Collections.Generic.List<string>();
                foreach (System.Management.ManagementObject mo in searcher.Get())
                {
                    string deviceId = mo["DeviceID"]?.ToString() ?? "";
                    string pnpId = mo["PNPDeviceID"]?.ToString() ?? "";
                    if (deviceId.StartsWith("COM", StringComparison.OrdinalIgnoreCase))
                    {
                        bool isVirtual = pnpId.IndexOf("VCP", StringComparison.OrdinalIgnoreCase) >= 0 ||
                                         pnpId.IndexOf("USB", StringComparison.OrdinalIgnoreCase) >= 0;
                        if (!isVirtual)
                        {
                            ports.Add(deviceId.ToUpperInvariant());
                        }
                    }
                }
                ports.Sort((a, b) =>
                {
                    int na = int.TryParse(a.Substring(3), out na) ? na : 999;
                    int nb = int.TryParse(b.Substring(3), out nb) ? nb : 999;
                    return na.CompareTo(nb);
                });
                return string.Join(";", ports);
            }
        }
        catch
        {
            // Fallback: tenta enumerar via Registry (HKEY_LOCAL_MACHINE\HARDWARE\DEVICEMAP\SERIALCOMM)
            try
            {
                using (var key = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(@"HARDWARE\DEVICEMAP\SERIALCOMM"))
                {
                    if (key != null)
                    {
                        var ports = new System.Collections.Generic.List<string>();
                        foreach (string name in key.GetValueNames())
                        {
                            string val = key.GetValue(name)?.ToString() ?? "";
                            if (val.StartsWith("COM", StringComparison.OrdinalIgnoreCase))
                            {
                                ports.Add(val.ToUpperInvariant());
                            }
                        }
                        ports.Sort((a, b) =>
                        {
                            int na = int.TryParse(a.Substring(3), out na) ? na : 999;
                            int nb = int.TryParse(b.Substring(3), out nb) ? nb : 999;
                            return na.CompareTo(nb);
                        });
                        return string.Join(";", ports);
                    }
                }
            }
            catch { }
        }
        return "";
    }

    private static bool DetectCh340()
    {
        // 1. Tenta via usbipd (se instalado e servico rodando)
        try
        {
            string usbipd = FindUsbipd();
            if (usbipd != null)
            {
                string outp = RunProcess(usbipd, "list --format json", 10000, out int exit, out string err);
                if (exit == 0 && !string.IsNullOrEmpty(outp))
                {
                    // Parse JSON simples: procura "1a86:7523" ou "VID_1A86&PID_7523"
                    if (outp.IndexOf("1a86:7523", StringComparison.OrdinalIgnoreCase) >= 0 ||
                        outp.IndexOf("VID_1A86&PID_7523", StringComparison.OrdinalIgnoreCase) >= 0)
                    {
                        return true;
                    }
                }
            }
        }
        catch { }

        // 2. Fallback: SetupAPI via WMI (Win32_PnPEntity) - procura USB\VID_1A86&PID_7523
        try
        {
            using (var searcher = new System.Management.ManagementObjectSearcher(
                "SELECT DeviceID FROM Win32_PnPEntity WHERE DeviceID LIKE '%VID_1A86&PID_7523%'"))
            {
                foreach (var mo in searcher.Get())
                {
                    if (mo["DeviceID"] != null) return true;
                }
            }
        }
        catch { }

        // 3. Registry fallback
        try
        {
            using (var key = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Enum\USB"))
            {
                if (key != null)
                {
                    foreach (string subKeyName in key.GetSubKeyNames())
                    {
                        if (subKeyName.IndexOf("VID_1A86", StringComparison.OrdinalIgnoreCase) >= 0 &&
                            subKeyName.IndexOf("PID_7523", StringComparison.OrdinalIgnoreCase) >= 0)
                        {
                            return true;
                        }
                    }
                }
            }
        }
        catch { }

        return false;
    }

    // Arquivo de estado de deteccao (formato simples key=value, uma por linha)
    private static string DetectionStateFile => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
        "XeMonitor", "detect-state.txt");

    private static void SaveDetectionState(Dictionary<string, string> state)
    {
        try
        {
            string dir = Path.GetDirectoryName(DetectionStateFile);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            var lines = new List<string>();
            foreach (var kv in state)
            {
                lines.Add(kv.Key + "=" + kv.Value);
            }
            File.WriteAllLines(DetectionStateFile, lines);
            Log("[DetectState] Salvo: " + string.Join(", ", lines));
        }
        catch (Exception ex)
        {
            Log("[DetectState] Erro ao salvar: " + ex.Message);
        }
    }

    private static Dictionary<string, string> LoadDetectionState()
    {
        var state = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            ["SerialMode"] = "usb",
            ["NativePort"] = "COM1",
            ["DetectedComPorts"] = "",
            ["DetectedComPortsText"] = "",
            ["DetectedCh340"] = "0",
            ["DetectedCh340Status"] = "",
            ["UpgradePreserveMode"] = "0"
        };
        try
        {
            if (File.Exists(DetectionStateFile))
            {
                foreach (string line in File.ReadAllLines(DetectionStateFile))
                {
                    int eq = line.IndexOf('=');
                    if (eq > 0)
                    {
                        string key = line.Substring(0, eq).Trim();
                        string val = line.Substring(eq + 1).Trim();
                        state[key] = val;
                    }
                }
                Log("[DetectState] Carregado: " + string.Join(", ", state.Select(kv => kv.Key + "=" + kv.Value)));
            }
        }
        catch (Exception ex)
        {
            Log("[DetectState] Erro ao carregar: " + ex.Message);
        }
        return state;
    }

    // Helpers para ler/escrever propriedades via arquivo de estado
    private static void SetDetectProp(string name, string value)
    {
        var state = LoadDetectionState();
        state[name] = value;
        SaveDetectionState(state);
        Log("[DetectProp] " + name + "=" + value);
    }

    private static string GetDetectProp(string name)
    {
        var state = LoadDetectionState();
        return state.TryGetValue(name, out string val) ? val : "";
    }

    private static bool ImportWSLDistro()
    {
        try
        {
            // So executa se modo USB
            if (GetDetectProp("SerialMode") != "usb")
            {
                Log("[ImportWSLDistro] Modo nao e USB (SerialMode=" + GetDetectProp("SerialMode") + ") — pulando import WSL");
                return true;
            }

            string minirootPath = Path.Combine(_installFolder, "miniroots", "alpine-bridge-current.tar.gz");
            if (!File.Exists(minirootPath))
            {
                // Fallback: instalacoes antigas colocavam na raiz de {app}.
                string alt = Path.Combine(_installFolder, "alpine-bridge-current.tar.gz");
                if (File.Exists(alt)) minirootPath = alt;
            }
            // O WSL registra distros POR USUARIO: a raiz vai para o LocalAppData
            // do usuario instalante (as CA rodam impersonadas, nunca SYSTEM).
            string wslPath = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "XeMonitor", "wsl");
            Directory.CreateDirectory(wslPath);

            string distroList = (RunProcess("wsl.exe", "--list --quiet", 30000, out _, out _) ?? "")
                .Replace("\0", "");
            bool exists = distroList.IndexOf("Alpine", StringComparison.OrdinalIgnoreCase) >= 0;

            // Politica: distro gerenciada pelo instalador. Se o bridge
            // dentro dela diverge da identidade embutida no MSI
            // (<VERSION>.<build>), reimporta o miniroot validado.
            if (exists && !string.IsNullOrEmpty(_expectedBridgeVersion))
            {
                string inDistro = (RunWsl("Alpine", "/usr/local/bin/xemonitor-bridge --print-version") ?? "")
                    .Replace("\0", "").Trim();
                Log("[ImportWSLDistro] Bridge na distro: '" + inDistro +
                    "' (esperado '" + _expectedBridgeVersion + "')");
                if (!string.Equals(inDistro, _expectedBridgeVersion, StringComparison.OrdinalIgnoreCase))
                {
                    Log("[ImportWSLDistro] Versao divergente — reimportando miniroot");
                    KillProcess("xemonitor");
                    KillProcess("xemonitor-gui");
                    RunProcess("wsl.exe", "--unregister Alpine", 60000, out _, out _);
                    exists = false;
                }
            }

            if (exists)
            {
                Log("[ImportWSLDistro] Distro Alpine ja existe");
            }
            else
            {
                if (!File.Exists(minirootPath))
                {
                    Log("[ImportWSLDistro] miniroot nao encontrado: " + minirootPath);
                    return false;
                }
                Log("[ImportWSLDistro] Importando " + minirootPath);
                string importOut = RunProcess("wsl.exe",
                    "--import Alpine \"" + wslPath + "\" \"" + minirootPath + "\"",
                    180000, out int exit, out string err);
                if (exit != 0)
                {
                    Log("[ImportWSLDistro] Falha no import (exit " + exit + ") stdout=" + importOut + " stderr=" + err);
                    return false;
                }
            }

            // Init OpenRC + script de autostart para dentro da distro
            // (caminhos derivados de _installFolder, nunca fixos).
            string initSrc = Path.Combine(_installFolder, "xemonitor-bridge");
            if (File.Exists(initSrc))
            {
                string mnt = ToWslMountPath(initSrc);
                // Aspas SIMPLES: aspas duplas dentro do sh -c quebram o
                // parsing de argumentos do wsl.exe quando o caminho tem
                // espacos (Program Files) — o cp falhava em silencio.
                RunWsl("Alpine", "cp '" + mnt + "' /etc/init.d/xemonitor-bridge && chmod +x /etc/init.d/xemonitor-bridge");
            }

            string autostartSrc = Path.Combine(_installFolder, "scripts", "xemonitor-bridge-autostart.sh");
            if (File.Exists(autostartSrc))
            {
                string mnt = ToWslMountPath(autostartSrc);
                RunWsl("Alpine", "cp '" + mnt + "' /usr/local/bin/xemonitor-bridge-autostart.sh && chmod +x /usr/local/bin/xemonitor-bridge-autostart.sh");
            }
            string prepSrc = Path.Combine(_installFolder, "scripts", "xemonitor-bridge-prep.sh");
            if (File.Exists(prepSrc))
            {
                string mnt = ToWslMountPath(prepSrc);
                RunWsl("Alpine", "cp '" + mnt + "' /usr/local/bin/xemonitor-bridge-prep.sh && chmod +x /usr/local/bin/xemonitor-bridge-prep.sh");
            }
            RunWsl("Alpine", "rc-update add xemonitor-bridge default 2>/dev/null || true");

            // Modo DIRETO (padrao do instalador): NENHUM daemon de boot.
            // Quem lanca o bridge e a GUI, via pipe
            // `wsl.exe -d Alpine -- bridge --stdio --http`; a sessao wsl
            // viva ancora a VM (KNOWN_ISSUES #42) e um daemon paralelo
            // disputaria os bytes da serial com o bridge do pipe.
            // O [boot] command so prepara o kernel (modprobes do CH340).
            // O autostart-daemon continua disponivel p/ o fallback TCP
            // manual (transport=tcp na conf + rodar o script na distro).
            RunWsl("Alpine", "printf '[boot]\\ncommand = /usr/local/bin/xemonitor-bridge-prep.sh\\n' > /etc/wsl.conf");

            // Modprobes ja agora (nao espera reboot da distro).
            RunWsl("Alpine", "/usr/local/bin/xemonitor-bridge-prep.sh 2>/dev/null || true");
            Log("[ImportWSLDistro] modo direto: bridge sobe pelo pipe da GUI (sem daemon)");
            if (!string.IsNullOrEmpty(_expectedBridgeVersion))
            {
                string finalVer = (RunWsl("Alpine", "/usr/local/bin/xemonitor-bridge --print-version") ?? "")
                    .Replace("\0", "").Trim();
                Log("[ImportWSLDistro] Bridge final: '" + finalVer +
                    "' (esperado '" + _expectedBridgeVersion + "')");
            }

            Log("[ImportWSLDistro] OK");
            return true;
        }
        catch (Exception ex)
        {
            Log("[ImportWSLDistro] Erro: " + ex.Message);
            Log(ex.ToString());
            return false;
        }
    }

    private static bool ScheduleUsbAttach()
    {
        try
        {
            // So executa se modo USB
            if (GetDetectProp("SerialMode") != "usb")
            {
                Log("[ScheduleUsbAttach] Modo nao e USB — pulando agendamento de attach USB");
                return true;
            }

            string usbipd = FindUsbipd();
            if (usbipd == null)
            {
                // Sem a tarefa de attach o scanner nao volta apos o reboot;
                // falhar alto aqui (Return=check no WXS) e melhor que um
                // install "OK" silenciosamente quebrado.
                Log("[ScheduleUsbAttach] FALHA: usbipd.exe nao encontrado; tarefa nao criada");
                return false;
            }
            RemoveScheduledTask("XeMonitor-USB-Attach");
            string wslExe = Path.Combine(Environment.SystemDirectory, "wsl.exe");
            if (!File.Exists(wslExe)) wslExe = "wsl.exe";
            // Acao 1 aquece a Alpine (sobe a VM explicitamente na distro do
            // bridge); acao 2 anexa o CH340. Sequenciais na mesma tarefa:
            // sem depender da ordem entre tarefas nem da distro padrao.
            // RunLevel 0 (Limited), NAO 1 (Highest): as CAs deferred sao
            // impersonadas e herdam o token de quem lancou o MSI — numa
            // instalacao interativa (duplo clique) esse token NAO esta
            // elevado, e registrar tarefa Highest falha com E_ACCESSDENIED
            // (0x80070005), abortando o install (bug visto em 2026-12-12
            // apos o reboot do clean-room; so aparecia no caminho
            // interativo porque os testes anteriores lancavam elevado).
            // Limited basta: o AttachUsbNow, no mesmo token impersonado,
            // anexa o CH340 com exit 0 (o servico usbipd faz a parte
            // privilegiada); a acao de aquecimento e um wsl.exe comum.
            CreateLogonTask("XeMonitor-USB-Attach",
                "XeMonitor - Attach CH340 USB ao WSL (Alpine)",
                usbipd, "attach --wsl --hardware-id 1a86:7523", null, 0,
                wslExe, "-d Alpine -u root -- true");
            Log("[ScheduleUsbAttach] Tarefa criada");
            return true;
        }
        catch (Exception ex)
        {
            Log("[ScheduleUsbAttach] FALHA: " + ex.Message + " (instalacao abortada)");
            Log(ex.ToString());
            return false;
        }
    }

    private static bool ScheduleApp()
    {
        try
        {
            string guiPath = Path.Combine(_installFolder, "xemonitor-gui.exe");
            if (!File.Exists(guiPath))
            {
                Log("[ScheduleApp] FALHA: GUI nao encontrada: " + guiPath);
                return false;
            }
            RemoveScheduledTask("XeMonitor-App");
            // RunLevel 0 = Limited (UIPI: /rl LIMITED) — GUI nao elevada injeta teclas.
            CreateLogonTask("XeMonitor-App",
                "XeMonitor GUI - inicia no logon",
                guiPath, "", _installFolder, 0);
            Log("[ScheduleApp] Tarefa criada");
            return true;
        }
        catch (Exception ex)
        {
            Log("[ScheduleApp] FALHA: " + ex.Message + " (instalacao abortada)");
            Log(ex.ToString());
            return false;
        }
    }

    private static bool WriteConf()
    {
        try
        {
            string configDir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "xemonitor");
            Directory.CreateDirectory(configDir);
            string confPath = Path.Combine(configDir, "xemonitor-gui.conf");

            var settings = new System.Collections.Generic.Dictionary<string, string>();
            bool confExisted = File.Exists(confPath);
            if (confExisted)
            {
                foreach (string line in File.ReadAllLines(confPath))
                {
                    int eq = line.IndexOf('=');
                    if (eq > 0)
                    {
                        settings[line.Substring(0, eq).Trim()] = line.Substring(eq + 1).Trim();
                    }
                }
            }

            if (!settings.ContainsKey("lang") || string.IsNullOrWhiteSpace(settings["lang"]))
            {
                settings["lang"] = CultureInfo.CurrentUICulture.Name
                    .StartsWith("pt", StringComparison.OrdinalIgnoreCase) ? "pt_br" : "us";
            }

            // Le properties do arquivo de estado de deteccao
            string serialMode = GetDetectProp("SerialMode") ?? "usb";
            string nativePort = GetDetectProp("NativePort") ?? "COM1";

            settings["tcp_host"] = "127.0.0.1";
            settings["tcp_port"] = "9000";
            settings["http_port"] = "9001";
            settings["client_path"] = Path.Combine(_installFolder, "xemonitor.exe");
            settings["auto_start"] = "true";
            settings["transport"] = "direct";
            settings["wsl_distro"] = "Alpine";
            settings["bridge_path"] = "/usr/local/bin/xemonitor-bridge";
            settings["wsl_user"] = "root";

            if (serialMode == "com_port")
            {
                settings["server_mode"] = "direct";
                settings["port"] = nativePort;          // ex: COM1
                settings["serial_device"] = nativePort; // cliente direto abre esta porta
                Log("[WriteConf] modo COM_PORT: port=" + nativePort);
            }
            else
            {
                // usb (padrao) ou qualquer outro valor -> modo WSL/bridge
                settings["server_mode"] = "wsl";
                settings["port"] = "auto";
                settings["serial_device"] = "/dev/ttyUSB0";
                Log("[WriteConf] modo USB/WSL: server_mode=wsl, port=auto");
            }

            var lines = new System.Collections.Generic.List<string>();
            foreach (var kv in settings) lines.Add(kv.Key + "=" + kv.Value);
            lines.Sort();

            File.WriteAllLines(confPath, lines);
            Log("[WriteConf] " + confPath + ": " + string.Join(", ", lines));

            // Cria readers.conf com 2 presets na PRIMEIRA instalacao (nao em upgrade)
            string readersConfPath = Path.Combine(configDir, "readers.conf");
            if (!confExisted && !File.Exists(readersConfPath))
            {
                CreateReadersConf(readersConfPath, nativePort);
                Log("[WriteConf] readers.conf criado com presets usb-ch340 e native-com1");
            }
            else if (confExisted)
            {
                Log("[WriteConf] upgrade detectado — readers.conf preservado");
            }

            return true;
        }
        catch (Exception ex)
        {
            Log("[WriteConf] Erro: " + ex.Message);
            Log(ex.ToString());
            return false;
        }
    }

    private static void CreateReadersConf(string path, string nativePort)
    {
        // nativePort vem do MSI (ex: COM1, COM2); se vier COM1 default, usa como esta
        string presetUsb = "[preset]\n" +
            "id=usb-ch340\n" +
            "label=Honeywell 1900 (CH340/WSL)\n" +
            "server_mode=wsl\n" +
            "port=auto\n" +
            "device=/dev/ttyUSB0\n" +
            "baud=115200\n" +
            "dtr_rts=true\n" +
            "enter=true\n";

        string presetNative = "[preset]\n" +
            "id=native-com1\n" +
            "label=Serial Nativa (" + nativePort + ")\n" +
            "server_mode=direct\n" +
            "port=" + nativePort + "\n" +
            "device=" + nativePort + "\n" +
            "baud=115200\n" +
            "dtr_rts=false\n" +
            "enter=true\n";

        string content = presetUsb + "\n" + presetNative + "\n" +
            "active=usb-ch340\n"; // default ativo; sera sobrescrito pelo modo escolhido se native

        // Se modo com_port, marca o preset nativo como ativo
        string serialMode = GetDetectProp("SerialMode") ?? "usb";
        if (serialMode == "com_port")
        {
            content = content.Replace("active=usb-ch340", "active=native-com1");
        }

        File.WriteAllText(path, content);
    }

    private static bool RemoveAll(string removeWslData)
    {
        try
        {
            KillProcess("xemonitor");
            KillProcess("xemonitor-gui");

            RemoveScheduledTask("XeMonitor-USB-Attach");
            RemoveScheduledTask("XeMonitor-Bridge");
            RemoveScheduledTask("XeMonitor-App");
            RemoveScheduledTask("XeMonitor-Bridge-Watchdog");

            // Encerra as sessoes da distro: sem isto, um wsl.exe orfao do
            // pipe (GUI morta) manteria a VM e o bridge ociosos de pe.
            // A distro em si e preservada (so o --unregister abaixo a apaga).
            try
            {
                RunProcess("wsl.exe", "--terminate Alpine", 30000, out _, out _);
                Log("[RemoveAll] distro Alpine encerrada (sessoes encerradas)");
            }
            catch { }

            if (removeWslData == "1")
            {
                Log("[RemoveAll] Removendo distro WSL Alpine");
                RunProcess("wsl.exe", "--unregister Alpine", 60000, out _, out _);
            }

            Log("[RemoveAll] OK");
            return true;
        }
        catch (Exception ex)
        {
            Log("[RemoveAll] Erro (ignorado): " + ex.Message);
            return true;
        }
    }

    // ==================== helpers ====================

    private static string RunProcess(string file, string args, int timeoutMs, out int exitCode, out string stderr)
    {
        exitCode = -1;
        stderr = "";
        try
        {
            var psi = new ProcessStartInfo
            {
                FileName = file,
                Arguments = args,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                UseShellExecute = false,
                CreateNoWindow = true
            };
            // Leitura por BYTES crus + decode heuristico (DecodeAuto):
            // forcar StandardOutputEncoding=Unicode quebra quando a saida
            // do wsl.exe vem em UTF-8 (a saida de um comando DA DISTRO,
            // ex. `--print-version`, nao e a saida do executavel wsl.exe):
            // pares de bytes ASCII viram caracteres CJK/'?' e a comparacao
            // de versao lia '' / '?????' (bug real do E2E 2026-12-11).
            using (Process p = Process.Start(psi))
            {
                // Leitura async dos dois pipes: ler um ate o fim antes do
                // outro pode deadlockar se o filho encher o buffer do stderr.
                var tOut = ReadAllBytesAsync(p.StandardOutput.BaseStream);
                var tErr = ReadAllBytesAsync(p.StandardError.BaseStream);
                p.WaitForExit(timeoutMs);
                exitCode = p.ExitCode;
                stderr = DecodeAuto(tErr.Result ?? new byte[0]);
                return DecodeAuto(tOut.Result ?? new byte[0]);
            }
        }
        catch (Exception ex)
        {
            stderr = ex.Message;
            return "";
        }
    }

    private static System.Threading.Tasks.Task<byte[]> ReadAllBytesAsync(Stream s)
    {
        return System.Threading.Tasks.Task.Run(() =>
        {
            using (var ms = new MemoryStream())
            {
                s.CopyTo(ms);
                return ms.ToArray();
            }
        });
    }

    // Decode heuristico da saida de wsl.exe/usbipd: BOM UTF-16 -> Unicode;
    // padrao UTF-16LE sem BOM (metade dos bytes em zero nas posicoes
    // impares) -> Unicode; resto -> UTF-8. Nunca devolve NULs entre letras.
    private static string DecodeAuto(byte[] bytes)
    {
        if (bytes == null || bytes.Length == 0) return "";
        try
        {
            if (bytes.Length >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE)
                return System.Text.Encoding.Unicode.GetString(bytes);
            if (bytes.Length >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF)
                return System.Text.Encoding.BigEndianUnicode.GetString(bytes);
            int pairs = Math.Min(bytes.Length / 2, 256);
            if (pairs >= 4)
            {
                int zerosOdd = 0, zerosEven = 0;
                for (int i = 0; i < pairs; i++)
                {
                    if (bytes[i * 2 + 1] == 0) zerosOdd++;
                    if (bytes[i * 2] == 0) zerosEven++;
                }
                // UTF-16LE de texto ASCII: impares quase todos zero,
                // pares quase nunca. UTF-8 de texto: zeros raros nos dois.
                if (zerosOdd > pairs * 3 / 4 && zerosEven < pairs / 4)
                    return System.Text.Encoding.Unicode.GetString(bytes);
            }
            return System.Text.Encoding.UTF8.GetString(bytes);
        }
        catch
        {
            return System.Text.Encoding.UTF8.GetString(bytes ?? new byte[0]);
        }
    }

    // C:\Program Files\XeMonitor\x -> /mnt/c/Program Files/XeMonitor/x
    private static string ToWslMountPath(string windowsPath)
    {
        string root = Path.GetPathRoot(windowsPath) ?? "C:\\";
        char drive = char.ToLowerInvariant(root[0]);
        string rest = windowsPath.Substring(root.Length).Replace('\\', '/');
        return "/mnt/" + drive + "/" + rest;
    }

    private static string RunWsl(string distro, string command)
    {
        string outp = RunProcess("wsl.exe",
            "-d " + distro + " -u root -- sh -c \"" + command + "\"",
            60000, out _, out _);
        return (outp ?? "").Replace("\0", "").Trim();
    }

    private static void RemoveScheduledTask(string name)
    {
        try
        {
            Type schType = Type.GetTypeFromProgID("Schedule.Service");
            dynamic sch = Activator.CreateInstance(schType);
            sch.Connect(null, null, null, null);
            dynamic root = sch.GetFolder("\\");
            dynamic task = root.GetTask(name);
            if (task != null)
            {
                root.DeleteTask(name, 0);
                Log("Tarefa removida: " + name);
            }
        }
        catch { /* nao existe */ }
    }

    private static void CreateLogonTask(string name, string description, string path,
        string arguments, string workingDir, int runLevel,
        string firstPath = null, string firstArguments = null)
    {
        Type schType = Type.GetTypeFromProgID("Schedule.Service");
        dynamic sch = Activator.CreateInstance(schType);
        sch.Connect(null, null, null, null);

        dynamic taskDef = sch.NewTask(0);
        taskDef.RegistrationInfo.Description = description;

        // TASK_TRIGGER_LOGON = 9. (O valor 1 e TASK_TRIGGER_TIME: com
        // StartBoundary no passado a tarefa NUNCA disparava no logon —
        // bug pego no pre-voo do teste de reinicializacao: as tarefas so
        // rodavam via `schtasks /run` manual.)
        dynamic trigger = taskDef.Triggers.Create(9); // LogonTrigger
        trigger.Enabled = true;
        try { trigger.UserId = System.Security.Principal.WindowsIdentity.GetCurrent().User.Value; }
        catch { }

        // Acao opcional ANTES da principal (dependencia sequencial dentro da
        // mesma tarefa — o Agendador executa as acoes em ordem): na tarefa
        // USB, "wsl -d Alpine -- true" aquece a VM/Alpine antes do attach,
        // eliminando a corrida do boot a frio (attach falhava Result=1 com
        // a distro padrao parada; verificado em 2026-12-12).
        if (!string.IsNullOrEmpty(firstPath))
        {
            dynamic first = taskDef.Actions.Create(0); // ExecAction
            first.Path = firstPath;
            if (!string.IsNullOrEmpty(firstArguments)) first.Arguments = firstArguments;
        }

        dynamic action = taskDef.Actions.Create(0); // ExecAction
        action.Path = path;
        if (!string.IsNullOrEmpty(arguments)) action.Arguments = arguments;
        if (!string.IsNullOrEmpty(workingDir)) action.WorkingDirectory = workingDir;

        taskDef.Principal.LogonType = 3;      // Interactive
        taskDef.Principal.RunLevel = runLevel; // 0=Limited, 1=Highest

        // Sobreviver ao boot: dispara mesmo se o logon foi perdido
        // (StartWhenAvailable), tenta de novo em falha, nunca morre por
        // bateria nem pelo ExecutionTimeLimit padrao de 3 dias (a GUI
        // roda sem fim; PT0S = sem limite).
        try
        {
            dynamic settings = taskDef.Settings;
            settings.StartWhenAvailable = true;
            settings.RestartCount = 3;
            settings.RestartInterval = "PT1M";
            settings.DisallowStartIfOnBatteries = false;
            settings.StopIfGoingOnBatteries = false;
            settings.ExecutionTimeLimit = "PT0S";
            settings.MultipleInstancesPolicy = 2; // IgnoreNew
            settings.Enabled = true;
        }
        catch { }

        dynamic root = sch.GetFolder("\\");
        root.RegisterTaskDefinition(name, taskDef, 6, null, null, 3, null); // CREATE_OR_UPDATE
        // Pos-condicao assertiva: "nao lancou" nao basta — a tarefa tem que
        // existir de verdade (bug: install terminava OK sem a tarefa USB).
        dynamic check = root.GetTask(name);
        if (check == null)
            throw new InvalidOperationException("tarefa nao registrada: " + name);
    }

    private static string FindUsbipd()
    {
        string[] candidates =
        {
            @"C:\Program Files\usbipd-win\usbipd.exe",
            @"C:\Program Files (x86)\usbipd-win\usbipd.exe"
        };
        foreach (string c in candidates) if (File.Exists(c)) return c;
        return null;
    }

    private static void KillProcess(string name)
    {
        try
        {
            foreach (Process p in Process.GetProcessesByName(name))
            {
                p.Kill();
                p.WaitForExit(5000);
            }
        }
        catch { }
    }
}
