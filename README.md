# XeMonitor &nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp; [🇧🇷 Português](README.pt-BR.md)

> **Barcode scanner → virtual keyboard.** Turns any USB-Serial barcode scanner (e.g. Honeywell Granit 1900) into a USB keyboard wedge on Windows and Linux.

A **Rust** application that reads barcodes from a scanner (e.g. Honeywell 1900 / Granit) and injects the received content as keyboard input into the operating system — effectively turning it into a "virtual keyboard" usable in any program.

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
- **GUI** (`xemonitor-gui`, GTK4 + ksni tray): window + tray + bridge/client control,
  history of the day's scans with **Copy / Export / Clear** (codes only, no timestamp),
  reader presets, repair/factory reset, selectable language (Portuguese/English,
  extras as `langs/<id>.ini`). **Main Windows app** (wsl mode via `bridge_ctl.bat`);
  on Linux the window icon comes from the `.desktop`/hicolor entry (app_id), tray via
  the StatusNotifierItem D-Bus. Config `xemonitor-gui.conf` in the central folder,
  `auto_start` on login.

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

Local alternative (developer): `cargo build --release` → `target/release/xemonitor-gui`
(see `run_xemonitor.sh`).

### Windows

> **Prerequisites (fresh machine, before the MSI):** run
> `packaging\windows\install_prerequisites.ps1` (elevated; `-NoElevate` to
> only check). It installs **winget**, **WSL2** and **usbipd-win** — the MSI
> only *verifies* these (`PreflightChecks`) and aborts if they are missing;
> importing the `Alpine` miniroot distro is the installer's own job. See
> [docs/windows-installer.md](docs/windows-installer.md).

1. Build the Windows client with the native MSVC toolchain:
   `cargo build --release -p xemonitor --target x86_64-pc-windows-msvc`
   (produces `target\x86_64-pc-windows-msvc\release\xemonitor.exe`; the GUI is
   distributed separately — GTK4 on Windows is still roadmap phase 2b).
2. Set up WSL2 (**Alpine**/OpenRC default; Arch/systemd fallback) with the bridge:
   `setup_usb.bat` (attach CH340 via usbipd) + `scripts/install_bridge_service.sh`
   (detects the init and installs the service).
3. Run `run_bridge.bat` (USB attach → bridge service → `xemonitor.exe`), or just
   `xemonitor.exe --tcp 127.0.0.1:9000`.

**Windows flow (transition)**: `packaging/windows/install_windows.bat` installs
everything (WSL2, usbipd, Alpine, bridge, binaries into `%ProgramFiles%\XeMonitor`,
GUI config, scheduled tasks). Guide: [docs/windows-installer.md](docs/windows-installer.md).
The official installer will be a **WiX v5 MSI with C# custom actions** (no `.cmd`
files) — plan and acceptance criteria in
[docs/windows-installer-wix-plan.md](docs/windows-installer-wix-plan.md).

> **WSL distro name is fixed: `Alpine`.** The MSI imports the miniroot under that
> name, and `usbipd attach --wsl` only ever attaches to the **default** distro
> (usbipd 5.x has no `--distribution`), so the name cannot be changed. Attach by
> hardware id (`--hardware-id 1a86:7523`), never by a persisted GUID. See
> [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md) #41.

## Build

The whole runtime is **Rust** (workspace in `crates/`; `xemonitor-core` is shared
code: paths, dated logger, raw serial via termios + DTR/RTS, language detection).
`make` wraps Cargo:

```bash
make                    # cargo build --release — client + bridge + GUI
make rust               # same (cargo build --release)
make gui                # GUI only (needs GTK4 dev packages)
make bridge             # bridge only
make test               # cargo test + entrypoint/serial/stdio integration tests
make test-rust          # unit + integration tests against the Rust binaries
make test-integration   # direct serial via PTY + isolated systemd-user/TCP
make test-vm            # disposable Debian VM: user/system + two real reboots
make install            # build + install into /usr/local/bin (sudo on copy only)
make install-gui        # GUI only: build + install
make install-bridge     # bridge only: build + install
make uninstall          # remove the binaries from /usr/local/bin
make clean              # remove target/
```

Or directly with Cargo:

```bash
cargo build --release                              # all three binaries (Linux/glibc)
cargo build --release -p xemonitor --target x86_64-pc-windows-msvc   # Windows client
cargo build --release --target x86_64-unknown-linux-musl -p xemonitor-bridge  # musl static (Alpine/WSL miniroot)
```

### Dependencies

- **Rust** stable (CI installs `rustup` stable; cross targets installed per need:
  `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-musl`).
- Serial I/O is native **termios** (in `xemonitor-core`) — no `libserialport`
  needed (the old Zig build required it).
- **GTK 4 dev packages** + **`libdbus-1-dev`** (Linux, GUI + tray/SNI) — CI installs
  them via apt; required when compiling `xemonitor-gui`.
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
xemonitor --port COM4                    # Windows serial
xemonitor --winapi                       # native Win32 serial API
xemonitor --tcp 127.0.0.1:9000           # read from TCP (WSL bridge)
xemonitor-bridge --stdio | xemonitor --stdin   # pipe mode, no TCP (WSL)
```

### Bridge

```
xemonitor-bridge                              # raw TCP server (default port 9000)
xemonitor-bridge --http [--http-port 9001]    # + HTTP/SSE (:9001, /stream, /latest, /health)
xemonitor-bridge --device /dev/ttyUSB0 --baud 115200
xemonitor-bridge --stdio                      # frames on stdout, logs on stderr (no listeners)
xemonitor-bridge --fake-scan 400              # simulated scans, never opens the serial
xemonitor-bridge -h                           # help
```

The TCP mode accepts multiple connections (the `xemonitor` client reconnects every 2s).
DTR+RTS are asserted on the serial port (required by the Honeywell 1900 in serial mode).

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

### Runtime (100% Rust since v0.8.17)

The Zig implementation was fully replaced by Rust (v0.8.17): identical CLI,
protocol and log output, with the leak-free `poll()` connection handlers,
SSE history and a GTK4 GUI.

```bash
make rust       # cargo build --release -> target/release/{xemonitor,xemonitor-bridge,xemonitor-gui}
make test-rust  # unit + integration tests against the Rust binaries
```

The entrypoint persists its source and service mode. Use
`run_xemonitor start --source serial --device /dev/ttyUSB0` for direct serial,
`--source tcp --user|--system|--external` for TCP, and `--no-enable`/`--enable`
to control boot persistence. `--inject none` validates scans without typing.
Bilingual diagnostics: `xemonitor-diagnose --check [--lang us|pt_br] --fix --test-serial`.

## Release / versioning

- **Versioning**: SemVer `v0.<feature>.<fix>` — a new feature bumps the middle number (`v0.1.0 → v0.2.0`); a fix bumps the last (`v0.2.0 → v0.2.1`).
- Tags `v*` trigger the `.github/workflows/release.yml` workflow, which builds the Rust
  release (Linux client + bridge + GUI on ubuntu-22.04; Windows client with MSVC) and
  publishes `xemonitor-linux-x86_64.tar.gz` + `xemonitor-windows-x86_64.zip` to the GitHub Release.
- The GUI needs glibc (built on Ubuntu 22.04); the bridge is also shipped as a **musl static** binary (`x86_64-unknown-linux-musl`) inside the Alpine miniroot for WSL.
- Releases: https://github.com/isaacangello/XeMonitor/releases

## Project structure

```
Cargo.toml            → Rust workspace (client + bridge + GUI + core)
crates/xemonitor-core/ → shared: paths, dated logger, raw serial (termios + DTR/RTS), language detect
crates/xemonitor/      → client: serial/TCP/stdin modes + uinput (Linux) / SendInput (Windows) injection
crates/xemonitor-bridge/ → bridge: raw TCP :9000 + HTTP/SSE (:9001) + --stdio + fake-scan + index.html
crates/xemonitor-gui/   → GUI (GTK4 + ksni tray): dark-amber theme, i18n, history w/ copy/export/clear,
                          reader presets, repair/factory, ports, app_id icon
VERSION               → single source of the version (build.rs injects it into every binary)
Makefile              → cargo wrappers: all/rust/gui/bridge/test/install/uninstall/clean
install.sh            → Linux installer (curl | bash; user systemd-unit default + linger)
uninstall.sh          → Linux uninstaller source; bundled into the release as
                         /usr/local/bin/xemonitor-uninstall (--purge removes config+logs)
assets/xemonitor.desktop → desktop entry (window/menu icon, Wayland)
assets/xemonitor.ico   → app icon (exe metadata + embedded in the GUI)
diagnose_xemonitor.sh  → Linux host diagnostics / self-recovery, bilingual (--check, --fix, --test-serial)
.github/workflows/release.yml → CI/CD: v* tags → build-linux + build-windows (Rust) → GitHub Release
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
scripts/build_miniroot_rust.sh → builds the Alpine miniroot w/ the musl-static Rust bridge (Docker)
scripts/install_autostart.bat     → scheduled tasks (USB/bridge/GUI)
scripts/uninstall_autostart.bat   → removes scheduled tasks
systemd/xemonitor-bridge.service  → bridge systemd unit (system)
systemd/xemonitor-gui.service     → optional GUI systemd user unit
openrc/xemonitor-bridge            → OpenRC init script for the bridge (default on Alpine WSL)
packaging/windows/                → transition flow: install_windows.bat + start_*.cmd + committed miniroot
docs/windows-installer.md         → transition installer guide
docs/windows-installer-wix-plan.md → planned WiX v5 MSI (C# custom actions, no .cmd)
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
- [x] Windows flow (wizard, `packaging/windows/`) validated end-to-end in v0.5.1 (real UAC, windowed GUI, USB-Serial feedback) — Inno Setup removed in v0.8.17; **WiX v5 MSI planned** (docs/windows-installer-wix-plan.md).
- [x] Migrate the WSL bridge from Arch/systemd → **Alpine/OpenRC** (v0.5.0; the static musl binary runs on both).
- [x] Physical scan on Windows revalidated (v0.5.0, 2026-08-15) — root cause: bridge did not assert DTR/RTS; fixed (bridge Rust, `crates/xemonitor-bridge`).
