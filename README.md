# XeMonitor &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp; [🇧🇷 Português](README.pt-BR.md)

> **Barcode scanner → virtual keyboard.** Turns any USB-Serial barcode scanner (e.g. Honeywell Granit 1900) into a USB keyboard wedge on Windows and Linux.

A **Zig** application that reads barcodes from a scanner (e.g. Honeywell 1900 / Granit) and injects the received content as keyboard input into the operating system — effectively turning it into a "virtual keyboard" usable in any program.

*Keywords: barcode scanner software, Honeywell 1900, Honeywell Granit, USB serial barcode scanner, CH340, USB to serial adapter, keyboard wedge, scan to keyboard, code barre.*

## Supported hardware

Works with any device that outputs text over a **serial/COM port** (default `115200 8N1`, configurable) terminated by `\r`/`\n`:

- **Honeywell Granit 1900 / 1980 / 1990** (via CH340 USB-Serial adapter) — the reference hardware
- **Honeywell Xenon 1900 / 1902 / 1950**, **Voyager / Orbit / Solaris** serial models
- Any **USB-Serial barcode scanner** using a CH340, CP210x or FTDI adapter
- **RFID / badge readers, OBD readers** and other serial devices that emit text lines

If your scanner enumerates as a **serial/COM port** (not a USB-HID keyboard), XeMonitor can read it. USB-HID scanners already act as a native keyboard and need no software.

## How it works

### Windows (active flow — broken CH340 driver)

The CH340 driver on Windows is corrupted (error 31 / AccessDenied), so serial access is done through a **TCP bridge in WSL2** (default distro **Alpine**/OpenRC; Arch/systemd kept as fallback):

```
Scanner USB-Serial (CH340) → WSL2 (Alpine) reads /dev/ttyUSB0 → bridge TCP :9000
        → xemonitor-gui.exe (main app: window + tray)
            → xemonitor.exe --tcp 127.0.0.1:9000 → SendInput (native Win32) → Enter
```

`xemonitor-gui.exe` is the **main Windows app**: it reads
`%APPDATA%\xemonitor\xemonitor-gui.conf` (`server_mode=wsl`, `auto_start=true`) and
starts the bridge (via `bridge_ctl.bat`) + the client automatically.

### Linux

The bridge can run locally and `xemonitor` injects via a **native `/dev/uinput` virtual keyboard** (default, no extra tools), falling back to `ydotool` (Wayland) or `xdotool` (X11) when unavailable (`--inject uinput|ydotool|xdotool`).

## Features

- **Serial reading** (`--port`, `-p`, bare port) at `115200 8N1` with no handshake, with auto-detection of Honeywell/Xenon scanners.
- **TCP mode** (`--tcp HOST:PORT`) to read from the network (e.g. WSL2 bridge) — reconnects every 2s.
- **stdin mode** (`--stdin`) for piping from other sources.
- **Keyboard injection**:
  - Windows: native `SendInput` (Win32) with `KEYEVENTF_UNICODE` — no PowerShell/clipboard.
  - Linux: native `/dev/uinput` virtual keyboard (default) — no ydotool/xdotool needed;
    automatic fallback to `ydotool` (Wayland) / `xdotool` (X11), override with `--inject`.
- Sends `Enter` (`VK_RETURN`) right after the injected text.
- Automatic reconnection on disconnect (serial or TCP).
- **Central config/log folder**: `~/.config/xemonitor` (Linux) / `%APPDATA%\xemonitor`
  (Windows) — **date-stamped logs** `xemonitor-YYYY-MM-DD.log` (a new file each day,
  checked on every write), PID files and `xemonitor-gui.conf` all live there
  (`XEMONITOR_CONFIG_DIR` overrides; falls back to the working directory).
- **GUI** (`xemonitor-gui`, DVUI+SDL3): window + tray + bridge/client control.
  **Main Windows app** (wsl mode via `bridge_ctl.bat`); on Linux with window icon
  (X11 via `SDL_SetWindowIcon`, Wayland via `.desktop`), tray (opt-in `--tray`,
  off by default). Config `xemonitor-gui.conf` in the central folder, `auto_start`
  on login.

## Installation

### Linux

Official installer (downloads the binary from the latest GitHub Release and configures everything — CH340 udev rule, `uucp/dialout/input` groups, the `uinput` module/udev rule, GUI runtime deps via apt on Debian/Ubuntu, and the bridge auto-start/service):

```bash
curl -LsSf https://raw.githubusercontent.com/isaacangello/XeMonitor/main/install.sh | bash
```

- Installs `xemonitor`, `xemonitor-bridge`, `xemonitor-gui` and the **control console
  `run_xemonitor`** (`start|stop|status`) into `/usr/local/bin`.
- Creates the `99-ch340.rules` udev rule (`MODE="0666"`) and the `99-xemonitor-uinput.rules`
  rule (`GROUP="input"`, `MODE="0660"`), plus `/etc/modules-load.d/xemonitor-uinput.conf`
  so the native `/dev/uinput` injector works out of the box.
- Adds the user to the `uucp`, `dialout` and `input` groups.
- **Default (v1.5.0+) — bridge as a systemd USER unit** (`~/.config/systemd/user/xemonitor-bridge.service`,
  run via `sg`, **no sudo at runtime**): the bridge starts at login (user `default.target`),
  and the GUI (XDG autostart, `server_mode=systemd-user`, `auto_start=true`) starts with it.
  For manual control: `run_xemonitor start|stop|status`.
  Pass **`--system`** to install a **system service** instead (root, survives logout /
  headless boot); OpenRC (Alpine WSL) and headless systemd sessions keep the system
  service automatically.
- Installs the app `.desktop` entry, the XDG **autostart** entry (GUI starts at login)
  and a default `~/.config/xemonitor/xemonitor-gui.conf` (`auto_start=true`).
- Also installs an optional systemd user unit (`/etc/systemd/user/xemonitor-gui.service`)
  for those who prefer starting the GUI itself via systemd instead of autostart:
  `systemctl --user enable xemonitor-gui.service`.
- Requires `sudo` (or running as root).

**Supported distros**: the release GUI (`xemonitor-gui`) is built on Ubuntu 22.04
(glibc 2.35) and runs on **Ubuntu 22.04+ / Debian 12+** and derivatives; the musl
`xemonitor` and `xemonitor-bridge` binaries run on any distro. The installer
auto-detects apt on Debian/Ubuntu to install the GUI runtime deps
(`libdbus-1-3`, `libsystemd0`).

**Uninstalling** (keeps your config and logs) — installed by `install.sh` as a
system command, no CDN round-trip needed:

```bash
xemonitor-uninstall           # removes binaries, services, udev rules, desktop/autostart, icon
xemonitor-uninstall --purge   # also removes ~/.config/xemonitor (config, logs, pids)
```

(Developer/repo alternative: `./uninstall.sh`.)

Local alternative (developer): `zig build gui` + `zig-out/bin/xemonitor-gui` (see `run_xemonitor.sh`).

### Windows

1. Build: `zig build` (produces `zig-out\bin\xemonitor.exe` and `xemonitor-gui.exe`).
2. Set up WSL2 (**Alpine**/OpenRC default; Arch/systemd fallback) with the bridge:
   `setup_usb.bat` (attach CH340 via usbipd) + `scripts/install_bridge_service.sh`
   (detects the init and installs the service).
3. Run `run_bridge.bat` (USB attach → bridge service → `xemonitor-gui.exe`), or just
   `xemonitor-gui.exe` with `server_mode=wsl` + `auto_start=true` in the config.

**Windows installer (next-next-finish wizard)**: `packaging/windows/xemonitor.iss`
(Inno Setup) + `packaging/windows/install_windows.bat` install everything (WSL2,
usbipd, Alpine, bridge, binaries into `%ProgramFiles%\XeMonitor`, GUI config,
scheduled tasks) and start the flow. Guide: [docs/windows-installer.md](docs/windows-installer.md).

## Build

With the repo checked out, either **`make`** (wraps Zig) or **`zig`** directly:

```bash
make                    # all three binaries, ReleaseSafe (xemonitor + bridge + gui)
make test               # app tests
zig build test-bridge   # bridge tests (Linux-only)
make install            # build ReleaseSafe + install the 3 binaries into /usr/local/bin (sudo on copy only)
make only-install       # copy what is already in zig-out/bin (no rebuild)
make install-gui        # GUI only: build + install
make install-bridge     # bridge only: build + install  (name: /usr/local/bin/xemonitor-bridge)
make uninstall          # remove the 3 binaries from /usr/local/bin
make clean              # remove zig-out + .zig-cache
```

Or directly with Zig:

```bash
zig build              # xemonitor (Linux binary) — Windows builds the exe instead
zig build gui          # xemonitor-gui (glibc, SDL3 + dvui)
zig build bridge       # xemonitor-bridge (musl static)
zig build test         # app tests
```

### Dependencies

- **Zig 0.16.0** (Windows: `C:\zig\zig-x86_64-windows-0.16.0\`; WSL/CachyOS: 0.16.0).
- **`libserialport`** for the serial driver. Windows: `C:\msys64\ucrt64\`
  (MSYS2/ucrt64); Linux: distro package (`libserialport`), or built by Zig.
- **`libdbus-1-dev`** (Linux, GUI tray SNI) — CI installs it via apt; needed when
  compiling `xemonitor-gui`.
- Zig deps pinned via `build.zig.zon`: `serial` (ZigEmbeddedGroup) and
  `dvui` (SDK3/SDL3 UI) — resolved with `zig build --fetch`.
- Runtime injectors (Linux): none required by default (native `/dev/uinput`);
  optional `ydotool` (Wayland) / `xdotool` (X11) as fallbacks.

## Usage

```
xemonitor [--port <PORT>]
xemonitor [-p <PORT>]
xemonitor <PORT>
xemonitor --winapi      (use native Win32 serial API on Windows)
xemonitor --tcp <HOST:PORT>  (read from TCP instead of serial)
xemonitor --stdin           (read from stdin)
xemonitor --tray            (enable system tray icon; off by default)
xemonitor --kill            (terminate a running instance)
xemonitor --inject <uinput|ydotool|xdotool>  (Linux keyboard injector; default uinput)
```

Examples:

```bash
./zig-out/bin/xemonitor --port COM4
./zig-out/bin/xemonitor --winapi
./zig-out/bin/xemonitor --tcp 127.0.0.1:9000
wsl python3 src/bridge.py | xemonitor --stdin
```

### Bridge

```
bridge                  raw TCP server (default port 9000)
bridge -s <url>         HTTP server (e.g. http://0.0.0.0:8080)
bridge -h               help
```

The TCP mode accepts multiple connections (the `xemonitor` client reconnects every 2s).

### Port selection (order)

1. CLI argument (`--port`/bare).
2. `XEMONITOR_PORT` environment variable.
3. Auto-detection (Honeywell/Xenon scanners).
4. Default: `COM1` (Windows) or `/dev/ttyUSB0` (Linux).

Baud rate configurable via `XEMONITOR_BAUD` (default: `115200`), serial `8N1` with no handshake.

### Hardware-free integration tests

```bash
make test-integration  # direct serial via PTY + isolated systemd-user/TCP
make test-vm           # disposable Debian VM: user/system + two real reboots
```

### Rust port (in progress)

The bridge and client are being ported to Rust (`crates/`, only dependency:
`libc`) with identical CLI, protocol and log output:

```bash
make rust       # cargo build --release -> target/release/{xemonitor,xemonitor-bridge}
make test-rust  # unit + integration tests against the Rust binaries
```

The entrypoint persists its source and service mode. Use
`run_xemonitor start --source serial --device /dev/ttyUSB0` for direct serial,
`--source tcp --user|--system|--external` for TCP, and `--no-enable`/`--enable`
to control boot persistence. `--inject none` validates scans without typing.

## Release / versioning

- **Versioning**: SemVer `v0.<feature>.<fix>` — a new feature bumps the middle number (`v0.1.0 → v0.2.0`); a fix bumps the last (`v0.2.0 → v0.2.1`).
- Tags `v*` trigger the `.github/workflows/release.yml` workflow, which builds **static musl** binaries (x86_64-linux, ReleaseSafe) and publishes `xemonitor-linux-x86_64.tar.gz` to the GitHub Release.
- The static musl binary runs on both glibc (Arch/CachyOS/Debian) and musl (Alpine) systems — a single artifact for the Linux host and WSL Alpine.
- Releases: https://github.com/isaacangello/XeMonitor/releases

## Project structure

```
src/main.zig          → main app (serial/TCP/stdin + keyboard injection)
src/bridge.zig        → Linux/WSL2 bridge (raw TCP :9000 and HTTP :8080)
src/gui.zig           → GUI (SDL3 + dvui): window + config + bridge/client control (Windows: main app)
src/tray.zig          → tray (SNI/D-Bus on Linux; native Win32 on Windows)
src/icon.zig          → procedural tray icon (24x24 barcode)
src/i18n.zig          → i18n (us/pt_br) + t(comptime key) + formatInto
src/uinput.zig        → native /dev/uinput Linux keyboard injector
src/paths.zig         → central config dir resolution (Linux ~/.config, Windows %APPDATA%)
src/bridge.py         → legacy Python bridge (stdlib-only)
src/index.html        → embedded page for the bridge HTTP mode
assets/xemonitor.desktop → desktop entry (window/menu icon, Wayland)
build.zig             → build script (exe + bridge + gui + tests)
Makefile              → make all/install/only-install/uninstall/clean (wraps Zig)
install.sh            → Linux installer (curl | bash; v1.5.0: default systemd-user)
uninstall.sh          → Linux uninstaller source; bundled into the release as
                        /usr/local/bin/xemonitor-uninstall (--purge removes config+logs)
diagnose_xemonitor.sh → Linux host diagnostics / self-recovery (--check, --fix, --test-serial)
.github/workflows/release.yml → CI/CD: v* tags → musl build + gui (ubuntu-22.04) → GitHub Release
run_xemonitor         → (Linux) control console: run_xemonitor start|stop|status (installed)
run_xemonitor.sh      → (Linux) entrypoint: direct serial or TCP (user/system/external) + GUI
stop_xemonitor.sh     → (Linux) stops GUI + client + bridge
status_xemonitor.sh   → (Linux) status of service/GUI/client/serial + config dir
run_bridge.bat        → USB attach + bridge (Alpine/Arch) + xemonitor + Notepad
stop_bridge.bat       → stops bridge + xemonitor
status_bridge.bat     → bridge service + xemonitor status
setup_usb.bat         → attach CH340 to WSL via usbipd (auto-elevates)
setup_wsl.sh          → udev + usbip modules + wsl.conf setup (detects Alpine/Arch)
scripts/bridge_ctl.bat → controls the bridge service in WSL (Alpine/OpenRC + Arch/systemd)
scripts/install_bridge_service.sh → installs the bridge service (detects init: systemd/OpenRC)
scripts/install_autostart.bat     → scheduled tasks (USB/bridge/GUI)
scripts/uninstall_autostart.bat   → removes scheduled tasks
systemd/xemonitor-bridge.service  → bridge systemd unit (system)
systemd/xemonitor-gui.service     → optional GUI systemd user unit
openrc/xemonitor-bridge            → OpenRC init script for the bridge (default on Alpine WSL)
packaging/windows/                → Windows installer: xemonitor.iss + install_windows.bat + start_*.cmd
docs/windows-installer.md → Windows installer guide (next-next-finish wizard)
TODO.md / AGENTS.md / CHANGELOG.md → plan / context / changelog
```

## Expected logs

On scan, the **date-stamped** log shows (Linux `~/.config/xemonitor/xemonitor-YYYY-MM-DD.log`,
Windows `%APPDATA%\xemonitor\xemonitor-YYYY-MM-DD.log`; a new file is created when the
day changes — checked on every write):

- `[scan] '7898121840147'` — content read (complete, no stray bytes).
- `[info] injected '...'` — `SendInput` success.
- `[info] enter sent` — `Enter` sent.

## Troubleshooting

### Serial port not found
The program retries every 2s. Specify the port: `xemonitor --port COM3` or `export XEMONITOR_PORT=COM3`.

### Broken CH340 driver on Windows (error 31 / AccessDenied)
Use the WSL2 TCP bridge flow (`run_bridge.bat`). Driver diagnosis: reinstall/diagnose the CH340.

### UIPI blocking injection on Windows
`SendInput` works Medium→Medium; it returns 0 if the target has higher integrity. Run `xemonitor` and the target editor **non-elevated**.

### No injection on Linux
- The default injector uses `/dev/uinput` — make sure the device exists and your user
  is in the `input` group (`MODE="0660"` rule or `usermod -aG input $USER`, then re-login).
- If uinput fails it falls back to `ydotool` (Wayland) / `xdotool` (X11); force one with
  `--inject <uinput|ydotool|xdotool>`.
- Wayland: make sure the `/run/user/.../.ydotool_socket` socket exists when using ydotool.
- Text is typed where the focus is — the `injected` log does not guarantee editor focus.

### Bridge cannot open `/dev/ttyUSB0`
A newly added group (`uucp`) only takes effect after a new login — use `sg uucp -c '...'` in the current session, or let the systemd service run (root opens the serial). The `MODE="0666"` udev rule also grants access to any user.

## Roadmap

- [x] Virtual keyboard on Windows (`SendInput`, validated with a **real physical scan** in v0.5.0) and Linux (`uinput`/`ydotool`/`xdotool`, validated).
- [x] Linux installer + Release workflow (v0.1.0; tags v0.1.0–v0.5.0 published).
- [x] Windows installer (next-next-finish wizard) — `packaging/windows/` (Inno Setup + install_windows.bat); validated end-to-end in v0.5.1 (real UAC, windowed GUI, USB-Serial feedback).
- [x] Migrate the WSL bridge from Arch/systemd → **Alpine/OpenRC** (v0.5.0; the static musl binary runs on both).
- [x] Physical scan on Windows revalidated (v0.5.0, 2026-08-15) — root cause: bridge did not assert DTR/RTS; fixed (`src/bridge.zig`).
