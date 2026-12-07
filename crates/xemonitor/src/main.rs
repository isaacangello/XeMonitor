//! XeMonitor cliente — porta Rust de `src/main.zig` (fase Linux).
//!
//! Fontes: serial direta (termios + DTR/RTS obrigatórios), TCP do bridge
//! (reconecta a cada 2s) ou stdin. Cada linha vira texto + Enter no alvo
//! focado (uinput/ydotool/xdotool; `--inject none` desliga o hardware).
//!
//! Windows (SendInput nativo) chega na fase 2 da migração.

mod inject;
#[cfg(target_os = "linux")]
mod uinput;

use std::io::Read;
use std::net::TcpStream;
use std::time::Duration;

use inject::{Environment, Injector};
use xemonitor_core::paths;
#[cfg(unix)]
use xemonitor_core::serial::{self, SerialError};
use xemonitor_core::{logf, logx};

const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);
const DEFAULT_PORT_NAME: &str = "/dev/ttyUSB0";
const APP_VERSION: &str = env!("XEMONITOR_VERSION");

// ---------------------------------------------------------------- CLI

#[derive(Debug, Default)]
struct CliOptions {
    port_override: Option<String>,
    use_winapi: bool,
    tcp_addr: Option<String>,
    use_stdin: bool,
    tray: bool,
    kill_existing: bool,
    inject: Option<String>,
}

enum CliError {
    HelpRequested,
    MissingValue(&'static str),
    Duplicate(&'static str),
    Invalid,
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::HelpRequested => write!(f, "HelpRequested"),
            CliError::MissingValue(what) => write!(f, "Missing{}Value", what),
            CliError::Duplicate(what) => write!(f, "Duplicate{}Argument", what),
            CliError::Invalid => write!(f, "InvalidArgument"),
        }
    }
}

fn print_usage() {
    logf!(
        r#"Usage:
  xemonitor [--port <PORT>]
  xemonitor [-p <PORT>]
  xemonitor <PORT>
  xemonitor --winapi      (use native Win32 serial API on Windows)
  xemonitor --tcp <HOST:PORT>  (read from TCP instead of serial)
  xemonitor --stdin           (read from stdin)
  xemonitor --tray            (enable system tray icon; off by default)
  xemonitor --kill            (terminate a running instance)
  xemonitor --version         (print version and exit)
  xemonitor --inject <none|uinput|ydotool|xdotool>  (keyboard injector; none disables hardware)

Examples:
  xemonitor --port COM4
  xemonitor COM4
  xemonitor --winapi
  xemonitor --tcp 127.0.0.1:9000
  wsl python3 src/bridge.py | xemonitor --stdin

"#
    );
}

fn parse_cli_options(args: &[String]) -> Result<CliOptions, CliError> {
    let mut options = CliOptions::default();
    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => {
                print_usage();
                return Err(CliError::HelpRequested);
            }
            "--version" | "-v" => {
                logf!("xemonitor {}\n", APP_VERSION);
                return Err(CliError::HelpRequested);
            }
            "--winapi" => {
                if !cfg!(windows) {
                    logf!("[error] --winapi is only supported on Windows.\n");
                    return Err(CliError::Invalid);
                }
                options.use_winapi = true;
            }
            "--tcp" => {
                i += 1;
                let Some(v) = args.get(i) else { return Err(CliError::MissingValue("Tcp")) };
                if options.tcp_addr.is_some() {
                    return Err(CliError::Duplicate("Tcp"));
                }
                options.tcp_addr = Some(v.clone());
            }
            "--stdin" => options.use_stdin = true,
            "--inject" => {
                i += 1;
                let Some(v) = args.get(i) else { return Err(CliError::Invalid) };
                if !matches!(v.as_str(), "none" | "uinput" | "ydotool" | "xdotool") {
                    logf!("[error] --inject espera 'none', 'uinput', 'ydotool' ou 'xdotool'.\n");
                    return Err(CliError::Invalid);
                }
                options.inject = Some(v.clone());
            }
            "--tray" => options.tray = true,
            "--kill" => options.kill_existing = true,
            "-p" | "--port" => {
                i += 1;
                let Some(v) = args.get(i) else { return Err(CliError::MissingValue("Port")) };
                if options.port_override.is_some() {
                    return Err(CliError::Duplicate("Port"));
                }
                options.port_override = Some(v.trim().to_string());
            }
            _ => {
                if arg.starts_with('-') {
                    return Err(CliError::Invalid);
                }
                if options.port_override.is_some() {
                    return Err(CliError::Duplicate("Port"));
                }
                options.port_override = Some(arg.trim().to_string());
            }
        }
        i += 1;
    }
    Ok(options)
}

// ---------------------------------------------------------------- PID / instância

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

fn write_client_pid_file() {
    let path = paths::config_dir().join(paths::CLIENT_PID_FILE);
    let pid = std::process::id();
    if let Err(err) = std::fs::write(&path, format!("{}\n", pid)) {
        logf!("[warn] could not write client PID file: {}\n", err);
    }
}

#[cfg(unix)]
fn linux_instance_running() -> bool {
    let Ok(data) = std::fs::read_to_string(paths::config_dir().join(paths::CLIENT_PID_FILE)) else {
        return false;
    };
    let pid: u32 = data.trim().parse().unwrap_or(0);
    pid_alive(pid)
}

// ---------------------------------------------------------------- Tray (yad, fase 1)

struct TrayIcon {
    child: Option<std::process::Child>,
}

impl TrayIcon {
    fn start(&mut self) {
        #[cfg(target_os = "linux")]
        {
            let have_yad = std::process::Command::new("which")
                .arg("yad")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !have_yad {
                logf!("[warn] tray icon disabled: install 'yad' to enable tray support on Linux.\n");
                return;
            }
            match std::process::Command::new("yad")
                .args(["--notification", "--image=input-keyboard", "--text=XeMonitor running"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                Ok(child) => {
                    self.child = Some(child);
                    logf!("[info] tray icon enabled (linux/yad).\n");
                }
                Err(_) => logf!("[warn] could not start yad tray.\n"),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            logf!("[warn] tray icon disabled: unsupported OS.\n");
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(paths::config_dir().join(paths::TRAY_PID_FILE));
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------- Seleção de porta
// (unix/termios; no Windows o fluxo é --tcp via bridge WSL ou --stdin)

#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PortSource {
    Cli,
    Auto,
    Env,
    Default,
}

#[cfg(unix)]
impl PortSource {
    fn label(self) -> &'static str {
        match self {
            PortSource::Cli => "cli-arg",
            PortSource::Auto => "auto-detect",
            PortSource::Env => "XEMONITOR_PORT",
            PortSource::Default => "default",
        }
    }
}

#[cfg(unix)]
struct PortChoice {
    name: String,
    source: PortSource,
}

#[cfg(unix)]
fn resolve_port_choice(cli_port: Option<&str>) -> PortChoice {
    if let Some(port) = cli_port {
        return PortChoice { name: port.to_string(), source: PortSource::Cli };
    }
    if let Ok(port) = std::env::var("XEMONITOR_PORT") {
        if !port.is_empty() {
            return PortChoice { name: port.trim().to_string(), source: PortSource::Env };
        }
    }
    // Nota: o Zig usava enumeração libserialport com scoring Honeywell/Xenon;
    // aqui a detecção é por filesystem (by-id/ttyUSB*/ttyACM*) — mesma ordem
    // do bridge, sem metadados USB.
    let auto = serial::auto_detect_serial();
    if auto != serial::SERIAL_DEFAULT {
        return PortChoice { name: auto, source: PortSource::Auto };
    }
    PortChoice { name: DEFAULT_PORT_NAME.to_string(), source: PortSource::Default }
}

// ---------------------------------------------------------------- Scan

/// Remove separador '3' intercalado (artefato de leitura CH340): porta de
/// stripInterleavedSeparator.
fn strip_interleaved_separator(raw: &[u8]) -> Vec<u8> {
    let as_is = || raw.to_vec();
    if raw.len() < 3 || raw.len() % 2 == 0 {
        return as_is();
    }
    let sep = raw[1];
    if !raw[0].is_ascii_digit() {
        return as_is();
    }
    for (i, &b) in raw.iter().enumerate() {
        if i % 2 == 0 {
            if !b.is_ascii_digit() {
                return as_is();
            }
        } else if b != sep {
            return as_is();
        }
    }
    if sep != b'3' {
        return as_is();
    }
    raw.iter().step_by(2).copied().collect()
}

/// Linha completa: normaliza, injeta e loga (paridade com os 3 loops Zig).
fn handle_scan_line(raw_payload: &[u8], injector: Injector, env: &Environment, normalized: &mut Vec<u8>) {
    normalized.clear();
    normalized.extend_from_slice(&strip_interleaved_separator(raw_payload));
    let payload: &[u8] = normalized.as_slice();
    let raw_len = raw_payload.len();
    if payload.len() != raw_len {
        logf!(
            "\n[info] interleaved '3' removed: '{}' -> '{}'\n",
            String::from_utf8_lossy(raw_payload),
            String::from_utf8_lossy(payload)
        );
    }
    if payload.is_empty() {
        return;
    }
    let payload_str = String::from_utf8_lossy(payload);
    logf!("\n[scan] '{}'\n", payload_str);
    match inject::simulate_keyboard_input(payload, injector, env) {
        Ok(()) => logf!("\n[info] injected '{}'\n", payload_str),
        Err(err) => logf!("\n[error] failed to inject text: {}\n", err),
    }
    match inject::simulate_enter(injector, env) {
        Ok(()) => logf!("\n[info] enter sent\n"),
        Err(err) => logf!("\n[error] failed to inject enter: {}\n", err),
    }
}

/// Acumulador de scan do cliente (512 bytes; filtra não-printáveis).
struct ScanBuffer {
    buf: [u8; 512],
    len: usize,
}

impl ScanBuffer {
    fn new() -> ScanBuffer {
        ScanBuffer { buf: [0; 512], len: 0 }
    }

    /// Alimenta 1 byte; retorna Some(linha) quando fecha em \r ou \n.
    fn feed(&mut self, b: u8) -> Option<&[u8]> {
        if b == b'\r' || b == b'\n' {
            if self.len > 0 {
                let line = &self.buf[..self.len];
                self.len = 0;
                return Some(line);
            }
            return None;
        }
        // Filtra control chars, DEL e não-ASCII (paridade com o Zig).
        if b < 0x20 || b == 0x7f || b >= 0x80 {
            return None;
        }
        if self.len >= self.buf.len() {
            logf!("\n[warn] scanner payload too long, buffer reset\n");
            self.len = 0;
            return None;
        }
        self.buf[self.len] = b;
        self.len += 1;
        None
    }
}

// ---------------------------------------------------------------- Modos

fn run_stdin_mode(injector: Injector, env: &Environment) -> u8 {
    logf!("[info] stdin mode: reading from standard input.\n");
    let mut scan = ScanBuffer::new();
    let mut normalized = Vec::with_capacity(512);
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    let mut chunk = [0u8; 64];
    loop {
        match lock.read(&mut chunk) {
            Ok(0) => {
                logf!("[info] stdin closed.\n");
                return 0;
            }
            Ok(n) => {
                for &b in &chunk[..n] {
                    if let Some(line) = scan.feed(b) {
                        handle_scan_line(line, injector, env, &mut normalized);
                    }
                }
            }
            Err(err) => {
                logf!("\n[warn] stdin read failed: {}\n", err);
                return 1;
            }
        }
    }
}

fn run_tcp_mode(addr: &str, injector: Injector, env: &Environment) -> u8 {
    logf!("[info] TCP mode: connecting to {}\n", addr);
    let mut scan = ScanBuffer::new();
    let mut normalized = Vec::with_capacity(512);
    loop {
        let mut stream: TcpStream = match to_socket_addrs_connect(&format!(
            "{}:{}",
            addr_host(addr),
            addr_port(addr)
        )) {
            Ok(s) => {
                logf!("[info] connected to TCP {}\n", addr);
                s
            }
            Err(err) => {
                logf!("[warn] TCP connect failed: {}. retrying in 2s...\n", err);
                std::thread::sleep(RECONNECT_INTERVAL);
                continue;
            }
        };

        let mut chunk = [0u8; 1];
        loop {
            match stream.read(&mut chunk) {
                Ok(1) => {
                    if let Some(line) = scan.feed(chunk[0]) {
                        handle_scan_line(line, injector, env, &mut normalized);
                    }
                }
                Ok(_) => {
                    logf!("[warn] TCP read failed: EndOfStream. reconnecting...\n");
                    break;
                }
                Err(err) => {
                    logf!("[warn] TCP read failed: {}. reconnecting...\n", err);
                    break;
                }
            }
        }

        drop(stream);
        std::thread::sleep(RECONNECT_INTERVAL);
    }
}

/// "host:port" -> resolve e conecta (aceita nomes; o Zig usava parseLiteral).
fn to_socket_addrs_connect(addr: &str) -> std::io::Result<TcpStream> {
    use std::net::ToSocketAddrs;
    let mut last_err = None;
    for sockaddr in addr.to_socket_addrs()? {
        match TcpStream::connect(sockaddr) {
            Ok(s) => return Ok(s),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no address")))
}

fn addr_host(addr: &str) -> &str {
    match addr.rfind(':') {
        Some(pos) => &addr[..pos],
        None => addr,
    }
}

fn addr_port(addr: &str) -> &str {
    match addr.rfind(':') {
        Some(pos) => &addr[pos + 1..],
        None => "9000",
    }
}

#[cfg(unix)]
fn run_serial_mode(baud_rate: u32, cli_port: Option<&str>, injector: Injector, env: &Environment) -> u8 {
    let mut did_report_missing_port = false;
    let mut last_selected: Option<(String, PortSource)> = None;
    let mut scan = ScanBuffer::new();
    let mut normalized = Vec::with_capacity(512);

    loop {
        let port_choice = resolve_port_choice(cli_port);
        let selection_changed = match &last_selected {
            None => true,
            Some((name, source)) => *source != port_choice.source || *name != port_choice.name,
        };
        if selection_changed {
            last_selected = Some((port_choice.name.clone(), port_choice.source));
            did_report_missing_port = false;
            logf!(
                "the serial port '{}' selected (source={}).\n",
                port_choice.name,
                port_choice.source.label()
            );
        }

        let port = match serial::open_serial(&port_choice.name, baud_rate, true) {
            Ok(p) => p,
            Err(SerialError::NotFound) => {
                if !did_report_missing_port {
                    logf!(
                        "[warn] serial port '{}' (source={}) not found. retrying selection every 2s...\n",
                        port_choice.name,
                        port_choice.source.label()
                    );
                    did_report_missing_port = true;
                }
                std::thread::sleep(RECONNECT_INTERVAL);
                continue;
            }
            Err(err) => {
                logf!(
                    "[warn] failed to open/configure serial port '{}' (source={}, baud={}): {}. retrying in 2s...\n",
                    port_choice.name,
                    port_choice.source.label(),
                    baud_rate,
                    err
                );
                std::thread::sleep(RECONNECT_INTERVAL);
                continue;
            }
        };

        if did_report_missing_port {
            logf!("[info] serial port '{}' is now available.\n", port_choice.name);
            did_report_missing_port = false;
        }

        loop {
            match port.read_byte() {
                Ok(b) => {
                    if let Some(line) = scan.feed(b) {
                        handle_scan_line(line, injector, env, &mut normalized);
                    }
                }
                Err(err) => {
                    logf!("[warn] serial read failed on '{}': {}. reconnecting...\n", port_choice.name, err);
                    break;
                }
            }
        }

        drop(port);
        std::thread::sleep(RECONNECT_INTERVAL);
    }
}

// ---------------------------------------------------------------- Main

fn main() {
    // Logger primeiro (resolve XEMONITOR_CONFIG_DIR e abre o log datado).
    let log_path = logx::init();
    logf!("[info] log file: {}\n", log_path);

    let args: Vec<String> = std::env::args().collect();
    let cli = match parse_cli_options(&args) {
        Ok(c) => c,
        Err(CliError::HelpRequested) => return,
        Err(err) => {
            logf!("[error] invalid arguments: {}\n", err);
            print_usage();
            std::process::exit(2);
        }
    };

    #[allow(unused_mut, unused_assignments)]
    let mut baud_rate: u32 = 115_200;
    #[cfg(unix)]
    let baud_rate = match std::env::var("XEMONITOR_BAUD") {
        Ok(v) => v.parse().unwrap_or_else(|_| {
            logf!("[warn] invalid XEMONITOR_BAUD='{}', using default 115200.\n", v);
            115_200
        }),
        Err(_) => 115_200,
    };

    let env = Environment::detect();
    let injector: Injector = match cli.inject.as_deref() {
        Some("none") => Injector::None,
        Some("ydotool") => Injector::LinuxWaylandYdotool,
        Some("xdotool") => Injector::LinuxX11Xdotool,
        Some("uinput") => Injector::LinuxUinput,
        Some(_) | None if cfg!(windows) => Injector::WindowsSendInput,
        _ => Injector::LinuxUinput,
    };

    if cli.kill_existing {
        #[cfg(target_os = "linux")]
        {
            logf!("[info] killing running xemonitor instances...\n");
            let _ = std::process::Command::new("pkill")
                .args(["-9", "xemonitor"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/IM", "xemonitor.exe"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            logf!("[info] xemonitor.exe encerrado (taskkill)\n");
        }
        return;
    }

    // Instância única.
    if cfg!(windows) {
        // Fase 2: mutex Global\XeMonitor.
    } else if cfg!(target_os = "linux") {
        #[cfg(target_os = "linux")]
        if linux_instance_running() {
            logf!(
                "[error] another instance of xemonitor is already running (see {}).\n",
                paths::CLIENT_PID_FILE
            );
            std::process::exit(1);
        }
        write_client_pid_file();
    }

    if cfg!(unix) {
        logf!("serial baud rate={}\n", baud_rate);
    }
    if cfg!(windows) && cli.use_winapi {
        logf!("serial backend=winapi (native)\n");
    } else if cfg!(windows) {
        logf!("serial backend=libserialport\n");
    }
    logf!(
        "platform={}, keyboard injector={}\n",
        if cfg!(windows) {
            "windows"
        } else if env.is_wayland {
            "linux-wayland"
        } else {
            "linux-x11/unknown"
        },
        injector.label()
    );

    let mut tray = TrayIcon { child: None };
    if cli.tray {
        tray.start();
    }

    let exit_code = if cli.use_stdin {
        run_stdin_mode(injector, &env)
    } else if let Some(addr) = &cli.tcp_addr {
        run_tcp_mode(addr, injector, &env)
    } else if cfg!(unix) {
        #[cfg(unix)]
        {
            run_serial_mode(baud_rate, cli.port_override.as_deref(), injector, &env)
        }
        #[cfg(not(unix))]
        {
            let _ = (baud_rate, cli.port_override);
            logf!("[error] serial direta não suportada nesta plataforma; use --tcp.\n");
            2
        }
    } else {
        logf!("[error] no Windows use --tcp <host:porta> (bridge WSL) ou --stdin.\n");
        2
    };

    if matches!(injector, Injector::LinuxUinput) {
        #[cfg(target_os = "linux")]
        uinput::deinit();
    }
    tray.stop();
    std::process::exit(exit_code as i32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_separator_no_change() {
        assert_eq!(strip_interleaved_separator(b"7898773920105"), b"7898773920105");
        assert_eq!(strip_interleaved_separator(b""), b"");
        assert_eq!(strip_interleaved_separator(b"ab"), b"ab");
        assert_eq!(strip_interleaved_separator(b"abcd"), b"abcd"); // len par
        assert_eq!(strip_interleaved_separator(b"x3y"), b"x3y"); // primeiro não dígito
        // Quirk legado (paridade com o Zig): "13133" casa o padrão
        // (dígito,sep='3',dígito,sep='3',dígito) e vira "113".
        assert_eq!(strip_interleaved_separator(b"13133"), b"113");
    }

    #[test]
    fn strip_separator_removes_interleaved_3() {
        // len par -> as-is.
        assert_eq!(strip_interleaved_separator(b"132334"), b"132334");
        // "1323333": pares (dígito) 1,2,3,3 -> "1233".
        assert_eq!(strip_interleaved_separator(b"1323333"), b"1233");
    }

    #[test]
    fn strip_separator_requires_sep_3() {
        // sep = raw[1] = '7' ≠ '3' -> as-is.
        assert_eq!(strip_interleaved_separator(b"1717171"), b"1717171");
    }

    #[test]
    fn scan_buffer_filters_control_and_high() {
        let mut s = ScanBuffer::new();
        assert!(s.feed(0x01).is_none());
        assert!(s.feed(0x7f).is_none());
        assert!(s.feed(0xc3).is_none());
        assert_eq!(s.feed(b'a'), None);
        assert_eq!(s.feed(b'b'), None);
        assert_eq!(s.feed(b'\r').unwrap(), b"ab");
    }

    #[test]
    fn addr_split() {
        assert_eq!(addr_host("127.0.0.1:9000"), "127.0.0.1");
        assert_eq!(addr_port("127.0.0.1:9000"), "9000");
    }
}
