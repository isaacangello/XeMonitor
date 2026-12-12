# XeMonitor Debug Session - 2026-09-10
## Session Tracker Metadata
- **Exported:** 2026-09-10 20:58:00
- **Target:** xemonitor-bridge diagnostic on Alpine WSL
- **Bridge Version:** 0.8.16.039
- **Primary Issue:** Device não lendo códigos (stopped/exit 1) apesar de serviço started

## Core Diagnosis Summary
1. **Device NULL** - /dev/ttyUSB0 inexistente no Alpine WSL
2. **CH340 non-attached** - usbipd não anexou device serial
3. **Service status** - GUI reports "stopped (exit 1)" embora rc-service diga started
4. **Bridge bind failure** - Porta 9001 ocupada pelo serviço ativo

## Known Issues Cross-Reference
| # | Issue Title | Relevance |
|---|------------|-----------|
| 1 | Serial — DTR/RTS obrigatório (Honeywell 1900) | Fix já aplicado em bridge.zig (TIOCMBIS + 200ms sleep) |
| 3 | WSL Alpine — udev não roda, /dev/serial/by-id/ nunca existe | CONFIRMED: /dev/serial/by-id/ não existe |
| 16 | Instalador — log intercalado | Não é causa atual |
| 34 | Bridge "não escaneia": open() travado no DCD | open() sem O_NONBLOCK + O_NONBLOCK fixado |

## Current System State (Read-Only Verification)

### File System
- `/etc/xemonitor/device` → `DEVICE=/dev/ttyUSB0`
- `/etc/conf.d/xemonitor-bridge` → `device=/dev/ttyUSB0`
- `/dev/serial/by-id/` → NÃO EXISTE (confirma ISSUE #3)
- `/dev/ttyUSB0` → NÃO EXISTE
- Bridge binary → `/usr/local/bin/xemonitor-bridge` (0.8.16.039)
- Init script → `/etc/init.d/xemonitor-bridge`

### OpenRC `start_pre()` Detection Flow
1. ✅ Tenta ler `/etc/xemonitor/device` → found `DEVICE=/dev/ttyUSB0`
2. ❌ `[ -e "${DEVICE}" ]` → **FAIL** (device não existe)
3. ✅ Auto-detecta via `/dev/serial/by-id/usb-1a86*` → **FAIL** (pasta não existe)
4. ✅ Varre `/dev/ttyUSB*` → **FAIL** (ninguém)
5. ✅ Fallback `/dev/ttyUSB0` se existir → **FAIL**
6. ➡️ **Resultado:** `command_args="--http --device /dev/ttyUSB0"` (hardcoded)
7. ❌ Bridge tenta abrir `/dev/ttyUSB0` → fail (device inexistente)

### Service Status Check
- `rc-service xemonitor-bridge status` → não funciona (openRC não fez boot)
- `ps aux | grep xemonitor-bridge` → nothing found
- Portas LISTENING: apenas DNS 53 ativo
- Bridge process: NOT RUNNING

## Root Cause Analysis
**CH340 não está anexado ao WSL Alpine via usbipd-win.**

Sem o device físico no `/dev/ttyUSB0`:
- Todas as estratégias de detecção falham
- Bridge fica travado no `open("/dev/ttyUSB0")`
- Mesmo com `O_NONBLOCK`, sem fd não há o que ler
- GUI continua mostrando `stopped (exit 1)` (embora rc-service possa dizer started antes do restart)

## Recommended Fix Path

### Step 1: Anexar CH340 persistente (Windows PowerShell)
```powershell
# Identificar busid primeiro:
usbipd list | findstr /i "1a86:7523"

# Anexar persistentemente (uma única vez):
usbipd wsl attach --buspid <BUSID> --persistent
```

### Step 2: Validar device no Alpine
```bash
wsl -d Alpine -u root -- ls /dev/ttyUSB*
# Deve aparecer /dev/ttyUSB0 agora
```

### Step 3: Reiniciar o bridge
```bash
wsl -d Alpine -u root -- rc-service xemonitor-bridge restart
```

### Step 4: Verificar portas e leitura
```bash
wsl -d Alpine -u root -- ss -tlnp | grep ':9000\|:9001'
wsl -d Alpine -u root -- /usr/local/bin/xemonitor-bridge --http --device /dev/ttyUSB0 --verbose
# Testar scan físico do Honeywell 1900
```

### Step 5: Validar GUI
- Deve mostrar service started + portas listening
- Scanner codes devem aparecer no painel

## What NOT to Modify (Known_Issues guards)
- **NÃO remover** `ioctl(TIOCMBIS)` nem `sleepNs(200ms)` de `src/bridge.zig`
- **NÃO trocar** `TIOCM_BIS` de `0x5416` para `0x5417` (é TIOCMBIC/clear)
- **NÃO usar** `/dev/serial/by-id/` como device fixo no WSL (KNOWN_ISSUES #3)
- O device **deve estar anexado via usbipd** antes que o bridge tente abrir

## Session Exports
- Full diagnostic exported to: `sessions/session-20260910-2058.md`
- This file: `sessions/xemonitor-debug-20260910.md` (current)

## Next Actions (if proceeding)
1. Execute `usbipd wsl attach --buspid <id> --persistent` on Windows host
2. Verify `/dev/ttyUSB0` appears in Alpine
3. Restart bridge and test scanner
4. Report back: does GUI show active? Are codes being read?