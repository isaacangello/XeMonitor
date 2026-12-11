//! XeMonitor Bridge — porta Rust de `src/bridge.zig`.
//!
//! Modos:
//! - TCP raw (default, porta 9000): multiplexa o último scan para N clientes.
//! - HTTP/SSE (`-s <url>` standalone ou `--http` híbrido): /stream, /latest,
//!   /health e / (dashboard embutido), com CORS *.
//! - Fonte: serial (termios + DTR/RTS obrigatórios) ou --fake-scan (nunca
//!   toca na serial).
//!
//! Porta HTTP: padrão 9001 (TCP+1); fallback 9002..9010 somente quando o
//! default não foi fixado por --http-port. Use --http-port para fixar.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use xemonitor_core::serial::{self, LineAssembler};
use xemonitor_core::{logf, timefmt};

const TCP_PORT: u16 = 9000;
const HTTP_PORT_DEFAULT: u16 = TCP_PORT + 1;
const HTTP_PORT_FALLBACK_END: u16 = 9010;
const CONFIG_PATH: &str = "/etc/xemonitor/bridge.conf";
const CODE_MAX: usize = 256;

const BRIDGE_VERSION: &str = env!("XEMONITOR_BRIDGE_VERSION");
const BRIDGE_BUILD: &str = env!("XEMONITOR_BRIDGE_BUILD");
const BRIDGE_ARCH: &str = env!("XEMONITOR_BRIDGE_ARCH");

const INDEX_HTML: &str = include_str!("../index.html");

// ---------------------------------------------------------------- SharedState

struct Inner {
    code: [u8; CODE_MAX],
    len: usize,
    seq: u64,
}

/// Último scan compartilhado entre fonte (serial/fake) e consumidores
/// (TCP/SSE). Porta de SharedState do Zig — semânticas idênticas.
struct SharedState {
    inner: Mutex<Inner>,
}

impl SharedState {
    fn new() -> SharedState {
        SharedState {
            inner: Mutex::new(Inner { code: [0; CODE_MAX], len: 0, seq: 0 }),
        }
    }

    fn update(&self, data: &[u8]) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let n = data.len().min(CODE_MAX);
        inner.code[..n].copy_from_slice(&data[..n]);
        inner.len = n;
        inner.seq = inner.seq.wrapping_add(1);
    }

    fn current_seq(&self) -> u64 {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).seq
    }

    /// Novo scan desde `last_seq` (para o TCP: cliente conectado recebe só
    /// scans futuros, inclusive repetidos).
    fn read_since(&self, last_seq: &mut u64) -> Option<Vec<u8>> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.len == 0 || inner.seq == *last_seq {
            return None;
        }
        *last_seq = inner.seq;
        Some(inner.code[..inner.len].to_vec())
    }

    /// Último scan, se existir (para /latest).
    fn get(&self) -> Option<Vec<u8>> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.len == 0 {
            None
        } else {
            Some(inner.code[..inner.len].to_vec())
        }
    }

    /// Scan diferente do anterior (semântica antiga do SSE; hoje o /stream
    /// usa `read_since` — replays no (re)connect duplicavam o último scan no
    /// histórico/backup do usuário). Mantido com `#[cfg(test)]` para os
    /// testes que documentam a semântica.
    #[cfg(test)]
    fn read_new(&self, prev: &mut Vec<u8>) -> Option<Vec<u8>> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.len == 0 {
            return None;
        }
        if *prev == inner.code[..inner.len] {
            return None;
        }
        *prev = inner.code[..inner.len].to_vec();
        Some(prev.clone())
    }
}

// ---------------------------------------------------------------- Serial/fake

fn serial_reader_task(state: Arc<SharedState>, verbose: Arc<AtomicBool>, device: String, baud: u32) {
    loop {
        logf!("[bridge] opening {}...\n", device);
        let port = match serial::open_serial(&device, baud, false) {
            Ok(p) => {
                logf!("[bridge] configuring serial {} 8N1...\n", baud);
                p
            }
            Err(_) => {
                logf!("[bridge] failed to open serial\n");
                logf!("[bridge] serial unavailable, retrying in 2s...\n");
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };

        let mut asm = LineAssembler::new();
        let mut chunk = [0u8; 4096];
        let mut lines: Vec<Vec<u8>> = Vec::new();
        #[allow(unused_assignments)] // false inicial nunca lido (loop infinito)
        let mut failed = false;
        loop {
            let n = unsafe {
                libc::read(port.as_raw_fd(), chunk.as_mut_ptr() as *mut libc::c_void, chunk.len())
            };
            if n < 0 {
                logf!("[bridge] serial read error\n");
                failed = true;
                break;
            }
            if n == 0 {
                // VTIME expirou sem dados. DTR/RTS ficam firmes no kernel;
                // NÃO reafirmar via TIOCMBIS aqui (engole o frame seguinte —
                // KNOWN_ISSUES #5). O keep-alive é obsoleto (udev rule desativa
                // o autosuspend do CH340).
                continue;
            }
            let data = &chunk[..n as usize];
            if verbose.load(Ordering::Relaxed) {
                logf!("[bridge] serial read {} bytes: '{}'\n", data.len(), printable_sum(data));
                logf!("[bridge] serial read hex: {}\n", hex_dump(data));
            }
            lines.clear();
            asm.feed(data, &mut lines);
            for line in lines.drain(..) {
                state.update(&line);
            }
        }
        drop(port);
        if failed {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

fn fake_scan_task(state: Arc<SharedState>, interval_ms: u64) {
    let mut n: u64 = 0;
    loop {
        n = n.wrapping_add(1);
        let code = format!("TEST{}\r\n", n);
        logf!("[bridge] fake-scan: {}", code);
        state.update(code.as_bytes());
        std::thread::sleep(Duration::from_millis(interval_ms));
    }
}

fn spawn_source_tasks(state: Arc<SharedState>, fake_scan_ms: Option<u64>, verbose: Arc<AtomicBool>, device: String, baud: u32) {
    match fake_scan_ms {
        Some(ms) => {
            logf!("[bridge] fake-scan mode enabled (interval {} ms)\n", ms);
            std::thread::spawn(move || fake_scan_task(state, ms));
        }
        None => {
            std::thread::spawn(move || serial_reader_task(state, verbose, device, baud));
        }
    }
}

// ---------------------------------------------------------------- TCP (raw)

/// Listener com SO_REUSEADDR (std não seta; o bridge rebinda após restart do
/// systemd — sem isso o bind falha com TIME_WAIT).
fn listen_on(host: &str, port: u16) -> std::io::Result<TcpListener> {
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let listener = unsafe { TcpListener::from_raw_fd(fd) };

    let opt: libc::c_int = 1;
    unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_REUSEADDR,
            &opt as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        );
    }

    let addr = parse_ipv4(host, port)?;
    let bound = unsafe {
        libc::bind(
            fd,
            &addr as *const libc::sockaddr_in as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
        )
    };
    if bound < 0 {
        let err = std::io::Error::last_os_error();
        drop(listener);
        return Err(err);
    }
    if unsafe { libc::listen(fd, 128) } < 0 {
        let err = std::io::Error::last_os_error();
        drop(listener);
        return Err(err);
    }
    Ok(listener)
}

fn parse_ipv4(host: &str, port: u16) -> std::io::Result<libc::sockaddr_in> {
    let mut addr = libc::sockaddr_in {
        sin_family: libc::AF_INET as u16,
        sin_port: port.to_be(), // htons
        sin_addr: libc::in_addr { s_addr: 0 }, // INADDR_ANY
        sin_zero: [0; 8],
    };
    if !host.is_empty() && host != "0.0.0.0" {
        let ip: std::net::Ipv4Addr = host
            .parse()
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid host"))?;
        // s_addr em network byte order (equivale a htonl(u32::from(ip))).
        addr.sin_addr.s_addr = u32::from_be_bytes(ip.octets()).to_be();
    }
    Ok(addr)
}

/// Poll do fd do peer: detecta fechamento (POLLHUP/EOF) mesmo quando nada
/// é escrito — sem isso, conexões idle vazam socket+thread até EMFILE
/// (KNOWN_ISSUES #39: o probe de status da GUI conecta/fecha a cada 2s).
/// Retorna false quando a conexão acabou.
fn peer_alive(fd: std::os::fd::RawFd, timeout_ms: i32, stream: Option<&mut TcpStream>) -> bool {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN | libc::POLLHUP | libc::POLLERR,
        revents: 0,
    };
    let r = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
    if r <= 0 {
        return true; // timeout/interrompido: segue vivo
    }
    if (pfd.revents & (libc::POLLHUP | libc::POLLERR)) != 0 {
        return false;
    }
    if (pfd.revents & libc::POLLIN) != 0 {
        // o peer não envia nada neste protocolo; 0 bytes/erro = fechou
        if let Some(s) = stream {
            let mut b = [0u8; 1];
            match s.read(&mut b) {
                Ok(0) | Err(_) => return false,
                Ok(_) => {}
            }
        } else {
            return false;
        }
    }
    true
}

fn handle_tcp_connection(mut stream: TcpStream, state: Arc<SharedState>) {
    let mut last_seq = state.current_seq();
    loop {
        if let Some(data) = state.read_since(&mut last_seq) {
            if stream.write_all(&data).is_err() {
                break;
            }
        }
        if !peer_alive(stream.as_raw_fd(), 20, Some(&mut stream)) {
            break;
        }
    }
}

fn tcp_accept_loop(listener: TcpListener, state: Arc<SharedState>) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                logf!("[bridge] client connected\n");
                let st = Arc::clone(&state);
                std::thread::spawn(move || handle_tcp_connection(stream, st));
            }
            Err(_) => {
                logf!("[bridge] accept error\n");
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

fn run_tcp_mode(port: u16, fake_scan_ms: Option<u64>, verbose: Arc<AtomicBool>, device: String, baud: u32) {
    logf!("[bridge] starting TCP server on 0.0.0.0:{}...\n", port);
    let listener = match listen_on("0.0.0.0", port) {
        Ok(l) => l,
        Err(_) => {
            logf!("[bridge] could not bind TCP port {}\n", port);
            std::process::exit(1);
        }
    };
    let state = Arc::new(SharedState::new());
    spawn_source_tasks(Arc::clone(&state), fake_scan_ms, verbose, device, baud);
    tcp_accept_loop(listener, state);
}

// ---------------------------------------------------------------- stdio

/// Fonte do modo stdio (serial ou fake-scan): envia cada frame pelo canal
/// para o escritor de stdout. Se `state` for Some (--stdio --http), o mesmo
/// frame é publicado no SharedState para o servidor HTTP/SSE — **uma única
/// leitura serial** alimenta o pipe e o HTTP (dois leitores disputariam bytes).
fn stdio_source_task(fake_scan_ms: Option<u64>, device: String, baud: u32, tx: std::sync::mpsc::Sender<Vec<u8>>, state: Option<Arc<SharedState>>) {
    match fake_scan_ms {
        Some(ms) => {
            logf!("[bridge] stdio fake-scan mode enabled (interval {} ms)\n", ms);
            let mut n: u64 = 0;
            loop {
                n = n.wrapping_add(1);
                let code = format!("TEST{}\r\n", n);
                logf!("[bridge] fake-scan: {}", code);
                let bytes = code.into_bytes();
                if let Some(s) = &state {
                    s.update(&bytes);
                }
                if tx.send(bytes).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(ms));
            }
        }
        None => {
            let mut asm = LineAssembler::new();
            let mut chunk = [0u8; 4096];
            loop {
                logf!("[bridge] opening {}...\n", device);
                let port = match serial::open_serial(&device, baud, false) {
                    Ok(p) => {
                        logf!("[bridge] configuring serial {} 8N1...\n", baud);
                        p
                    }
                    Err(_) => {
                        logf!("[bridge] serial unavailable, retrying in 2s...\n");
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    }
                };
                loop {
                    // Poll antes do read: hangup do tty (device re-enumerou,
                    // KNOWN_ISSUES #38/#39) não retorna erro no read —
                    // POLLHUP garante o reopen em vez de loop cego em n==0.
                    let mut pfd = libc::pollfd {
                        fd: port.as_raw_fd(),
                        events: libc::POLLIN | libc::POLLHUP | libc::POLLERR,
                        revents: 0,
                    };
                    let r = unsafe { libc::poll(&mut pfd, 1, 100) };
                    if r > 0 && (pfd.revents & (libc::POLLHUP | libc::POLLERR)) != 0 {
                        logf!("[bridge] serial device hangup, reopening...\n");
                        break;
                    }
                    if r == 0 {
                        continue; // sem dados (idle normal)
                    }
                    let n = unsafe {
                        libc::read(port.as_raw_fd(), chunk.as_mut_ptr() as *mut libc::c_void, chunk.len())
                    };
                    if n < 0 {
                        logf!("[bridge] serial read error\n");
                        break;
                    }
                    if n == 0 {
                        continue;
                    }
                    let mut lines: Vec<Vec<u8>> = Vec::new();
                    asm.feed(&chunk[..n as usize], &mut lines);
                    let mut closed = false;
                    for line in lines.drain(..) {
                        if let Some(s) = &state {
                            s.update(&line);
                        }
                        if tx.send(line).is_err() {
                            closed = true;
                            break;
                        }
                    }
                    if closed {
                        return;
                    }
                }
                drop(port);
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
}

/// Modo stdio: SEM listener TCP. Cada frame lido é escrito cru no
/// stdout com flush por linha (dados no stdout, logs no stderr). Consumidor
/// natural: `xemonitor --stdin` via pipe — ex. no deploy Windows/WSL:
///   wsl.exe -d Alpine -- /usr/local/bin/xemonitor-bridge --stdio | xemonitor --stdin
/// stdout fechado (EPIPE) = consumidor morreu: sai limpo para o pai religar.
///
/// Com `--http`, sobe também o servidor HTTP/SSE (porta 9001) alimentado
/// pelo MESMO leitor serial/thread de fonte (deploy Windows direto: o pipe
/// ancora a sessão WSL e o HTTP serve o histórico da GUI):
///   wsl.exe -d Alpine -- /usr/local/bin/xemonitor-bridge --stdio --http
fn run_stdio_mode(fake_scan_ms: Option<u64>, device: String, baud: u32, http_port: Option<u16>) -> std::io::Result<()> {
    use std::io::Write;
    logf!("[bridge] stdio mode: frames -> stdout (logs -> stderr), device {}\n", device);
    // --http junto: servidor HTTP/SSE na thread, alimentado pelo SharedState
    // que a task stdio publica a cada frame.
    let state = http_port.map(|port| {
        let st = Arc::new(SharedState::new());
        let effective = Arc::new(AtomicU16::new(HTTP_PORT_DEFAULT));
        let st_http = Arc::clone(&st);
        std::thread::spawn(move || {
            if let Err(err) = http_accept_loop("0.0.0.0", port, st_http, effective) {
                logf!("[bridge] HTTP thread failed: {}\n", err);
            }
        });
        logf!("[bridge] stdio+http mode: HTTP server on port {}\n", port);
        st
    });
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    {
        let (device, tx) = (device, tx);
        std::thread::spawn(move || stdio_source_task(fake_scan_ms, device, baud, tx, state));
    }
    // Watchdog do stdout: se o consumidor (GUI/cliente) morrer com o pipe
    // ocioso, o EPIPE no write só apareceria no próximo frame — o bridge
    // ficaria vivo segurando a VM WSL e a serial como órfão. Com stdout =
    // pipe/socket, poll(POLLERR|POLLHUP) acorda na hora da queda do
    // leitor e saímos limpo. Stdout p/ arquivo/terminal: watchdog pula
    // (o comportamento clássico de EPIPE no frame seguinte permanece).
    std::thread::spawn(|| {
        let is_pipe_or_sock = unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            libc::fstat(1, &mut st) == 0
                && matches!(st.st_mode & libc::S_IFMT, libc::S_IFIFO | libc::S_IFSOCK)
        };
        if !is_pipe_or_sock {
            return;
        }
        loop {
            let mut pfd = libc::pollfd {
                fd: 1,
                events: libc::POLLERR | libc::POLLHUP,
                revents: 0,
            };
            let r = unsafe { libc::poll(&mut pfd, 1, -1) };
            if r > 0 && (pfd.revents & (libc::POLLERR | libc::POLLHUP)) != 0 {
                logf!("[bridge] stdio: consumidor saiu (stdout fechado), encerrando\n");
                std::process::exit(0);
            }
            if r < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                break;
            }
        }
    });
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in rx {
        out.write_all(&line)?;
        out.flush()?;
    }
    Ok(())
}

// ---------------------------------------------------------------- HTTP/SSE

fn send_http_ok(stream: &mut TcpStream, content_type: &str, body: &[u8]) {
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        body.len(),
        content_type
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(body);
}

fn send_http_no_content(stream: &mut TcpStream) {
    let _ = stream.write_all(
        b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
    );
}

fn json_escape(input: &[u8], out: &mut String) {
    const HEX: &[u8] = b"0123456789abcdef";
    for &ch in input {
        match ch {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x00..=0x1f => {
                out.push_str("\\u00");
                out.push(HEX[(ch >> 4) as usize] as char);
                out.push(HEX[(ch & 0xf) as usize] as char);
            }
            _ => out.push(ch as char),
        }
    }
}

fn handle_sse(mut stream: TcpStream, state: Arc<SharedState>) {
    let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n";
    if stream.write_all(header.as_bytes()).is_err() {
        return;
    }

    // Sem replay no (re)connect: o assinante nasce no seq atual e recebe só
    // scans NOVOS. Antes usava read_new com `prev` vazio, que reenviava o
    // último scan a cada idle-reconnect do leitor da GUI (timeout de 30s) —
    // o usuário via o mesmo código repetido no histórico/backup do dia.
    // `read_since` ainda entrega scans repetidos (cada leitura física conta).
    let mut seq = state.current_seq();
    let mut last_write = std::time::Instant::now();
    loop {
        if let Some(data) = state.read_since(&mut seq) {
            // Remove CR/LF final para o JSON ficar limpo.
            let mut end = data.len();
            while end > 0 && (data[end - 1] == b'\r' || data[end - 1] == b'\n') {
                end -= 1;
            }
            let mut escaped = String::new();
            json_escape(&data[..end], &mut escaped);
            let msg = format!("data: {{\"code\":\"{}\",\"ts\":{}}}\n\n", escaped, timefmt::now_millis());
            if stream.write_all(msg.as_bytes()).is_err() {
                break;
            }
            last_write = std::time::Instant::now();
        }
        // Heartbeat SSE (linha de comentário `:` — o leitor da GUI ignora).
        // Sem isso o stream idle estoura o read-timeout do leitor a cada 30s
        // e ele reconecta sem necessidade.
        if last_write.elapsed() >= Duration::from_secs(15) {
            if stream.write_all(b": ping\n\n").is_err() {
                break;
            }
            last_write = std::time::Instant::now();
        }
        // Poll: cliente SSE fechou → encerra (vazava fd+thread sem isso).
        if !peer_alive(stream.as_raw_fd(), 50, Some(&mut stream)) {
            break;
        }
    }
}

fn handle_latest(stream: &mut TcpStream, state: Arc<SharedState>) {
    match state.get() {
        Some(data) => send_http_ok(stream, "text/plain", &data),
        None => send_http_no_content(stream),
    }
}

/// Extrai o path da primeira linha "GET /path HTTP/1.1".
fn parse_http_path(request: &[u8]) -> Option<&[u8]> {
    let line_end = request.iter().position(|&b| b == b'\r')?;
    let first_line = &request[..line_end];
    let method_end = first_line.iter().position(|&b| b == b' ')?;
    let path_end = first_line[method_end + 1..].iter().position(|&b| b == b' ')? + method_end + 1;
    Some(&first_line[method_end + 1..path_end])
}

fn handle_http_connection(mut stream: TcpStream, state: Arc<SharedState>) {
    let mut buf = [0u8; 8192];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let Some(path) = parse_http_path(&buf[..n]) else { return };

    if path == b"/stream" {
        handle_sse(stream, state);
    } else if path == b"/latest" {
        handle_latest(&mut stream, state);
    } else if path == b"/health" {
        send_http_ok(&mut stream, "text/plain", b"OK");
    } else {
        send_http_ok(&mut stream, "text/html; charset=utf-8", INDEX_HTML.as_bytes());
    }
}

/// Accept loop HTTP/SSE. Com fallback de porta apenas quando o default
/// (9001) foi pedido sem --http-port (paridade com o Zig).
fn http_accept_loop(host: &str, port: u16, state: Arc<SharedState>, effective: Arc<AtomicU16>) -> std::io::Result<()> {
    let fallback_end = if port == HTTP_PORT_DEFAULT { HTTP_PORT_FALLBACK_END } else { port };
    let mut p = port;
    let listener = loop {
        match listen_on(host, p) {
            Ok(l) => break Some(l),
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                if p == fallback_end {
                    break None;
                }
                logf!("[bridge] HTTP port {} busy, trying {}...\n", p, p + 1);
                p += 1;
            }
            Err(err) => return Err(err),
        }
    };
    let Some(listener) = listener else {
        logf!("[bridge] no free HTTP port in range {}..{}\n", port, fallback_end);
        return Err(std::io::Error::new(std::io::ErrorKind::AddrInUse, "no free http port"));
    };

    effective.store(p, Ordering::SeqCst);
    logf!("[bridge] starting HTTP server on {}:{}...\n", host, p);

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let st = Arc::clone(&state);
                std::thread::spawn(move || handle_http_connection(stream, st));
            }
            Err(_) => {
                logf!("[bridge] accept error\n");
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    Ok(())
}

fn run_http_mode(host: &str, port: u16, fake_scan_ms: Option<u64>, verbose: Arc<AtomicBool>, device: String, baud: u32) -> std::io::Result<()> {
    let state = Arc::new(SharedState::new());
    spawn_source_tasks(Arc::clone(&state), fake_scan_ms, verbose, device, baud);
    http_accept_loop(host, port, state, Arc::new(AtomicU16::new(HTTP_PORT_DEFAULT)))
}

// ---------------------------------------------------------------- CLI

struct ConfOverride {
    device: Option<String>,
    baud: Option<u32>,
    tcp_port: Option<u16>,
}

/// Carrega /etc/xemonitor/bridge.conf (chave=valor; CLI tem precedência).
fn load_config() -> ConfOverride {
    let mut conf = ConfOverride { device: None, baud: None, tcp_port: None };
    let Ok(raw) = std::fs::read_to_string(CONFIG_PATH) else {
        return conf;
    };
    logf!("[bridge] loaded config {}\n", CONFIG_PATH);
    for line_raw in raw.lines() {
        let line = line_raw.trim_matches(|c| c == ' ' || c == '\t' || c == '\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(eq) = line.find('=') else { continue };
        let key = line[..eq].trim_matches(|c| c == ' ' || c == '\t');
        let val = line[eq + 1..].trim_matches(|c| c == ' ' || c == '\t');
        match key {
            "device" => conf.device = Some(val.to_string()),
            "baud" => conf.baud = val.parse().ok(),
            "tcp_port" => conf.tcp_port = val.parse().ok(),
            _ => {}
        }
    }
    conf
}

fn usage() {
    eprint!(
        r#"XeMonitor Bridge

Usage:
  bridge                       raw TCP server (default port 9000)
  bridge --tcp-port <n>        raw TCP server on a custom port
  bridge --device <path>       serial device (default: autodetect)
  bridge --baud <rate>         serial baud rate (default: 115200)
  bridge --stdio [--http]      no TCP listener: frames to stdout (pipe into `xemonitor --stdin`); --http adds HTTP/SSE on 9001 from the same source
  bridge --http                also start HTTP/SSE server (GUI history)
  bridge --http-port <n>       HTTP/SSE port (default: 9001 = TCP+1)
  bridge -s <url>              HTTP server only (e.g. http://0.0.0.0:9001)
  bridge --fake-scan <ms>      push a fake 'TEST<n>' code every <ms> ms
  bridge --verbose              log every serial read (diagnostics)
  bridge --print-device         print autodetected serial path and exit
  bridge --print-http-port      print effective HTTP port and exit
  bridge -h                    show this help

Config file: /etc/xemonitor/bridge.conf (optional; CLI overrides)
  keys: device=..., baud=..., tcp_port=...

Examples:
  bridge
  bridge --tcp-port 9001
  bridge --device /dev/serial/by-id/usb-1a86_USB_Serial-if00-port0
  bridge --baud 9600
  bridge -s http://0.0.0.0:9001
  bridge --http --http-port 9001
  bridge --fake-scan 2000
  bridge --verbose

"#
    );
}

fn version_full() -> String {
    format!("{}.{}", BRIDGE_VERSION, BRIDGE_BUILD)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Config do arquivo antes do parse da CLI (CLI sobrescreve).
    let conf = load_config();
    let mut serial_baud: u32 = conf.baud.unwrap_or(serial::DEFAULT_BAUD);
    let mut tcp_port: u16 = conf.tcp_port.unwrap_or(TCP_PORT);
    let mut serial_device: String = conf.device.unwrap_or_else(|| serial::SERIAL_DEFAULT.to_string());

    let mut serve_mode = false;
    let mut serve_addr = String::from("http://0.0.0.0:9001");
    let mut http_enabled = false;
    let mut stdio_mode = false;
    let mut http_port: u16 = HTTP_PORT_DEFAULT;
    let mut fake_scan_ms: Option<u64> = None;
    let mut print_device_only = false;
    let mut print_http_port_only = false;
    let mut verbose = Arc::new(AtomicBool::new(false));

    // Flags de versão/print processados como primeiro argumento (paridade Zig).
    if args.len() >= 2 {
        match args[1].as_str() {
            "--print-device" => {
                println!("{}", serial::auto_detect_serial());
                return;
            }
            "--version" | "-v" => {
                println!("Xe. {} bridge {}", BRIDGE_VERSION, BRIDGE_BUILD);
                return;
            }
            "--print-version" => {
                println!("{}", version_full());
                return;
            }
            "--print-arch" => {
                println!("{}", BRIDGE_ARCH);
                return;
            }
            "--version-json" => {
                println!(
                    "{{\"version\":\"{}\",\"bridge_build\":\"{}\",\"arch\":\"{}\"}}",
                    BRIDGE_VERSION, BRIDGE_BUILD, BRIDGE_ARCH
                );
                return;
            }
            _ => {}
        }
    }

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => {
                usage();
                return;
            }
            "--print-device" => {
                print_device_only = true;
            }
            "--print-http-port" => {
                print_http_port_only = true;
            }
            "--fake-scan" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse().ok()) {
                    Some(v) => fake_scan_ms = Some(v),
                    None => {
                        eprintln!("[bridge] invalid fake-scan interval '{}'", args.get(i).map(String::as_str).unwrap_or(""));
                        usage();
                        std::process::exit(1);
                    }
                }
            }
            "--tcp-port" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse().ok()) {
                    Some(v) => tcp_port = v,
                    None => {
                        eprintln!("[bridge] invalid port '{}'", args.get(i).map(String::as_str).unwrap_or(""));
                        usage();
                        std::process::exit(1);
                    }
                }
            }
            "--http" => {
                http_enabled = true;
            }
            "--stdio" => {
                stdio_mode = true;
            }
            "--http-port" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse().ok()) {
                    Some(v) => http_port = v,
                    None => {
                        eprintln!("[bridge] invalid http port '{}'", args.get(i).map(String::as_str).unwrap_or(""));
                        usage();
                        std::process::exit(1);
                    }
                }
            }
            "--device" => {
                i += 1;
                match args.get(i) {
                    Some(v) => serial_device = v.clone(),
                    None => {
                        eprintln!("[bridge] --device requires a path");
                        usage();
                        std::process::exit(1);
                    }
                }
            }
            "--baud" => {
                i += 1;
                match args.get(i).and_then(|v| v.parse().ok()) {
                    Some(v) => serial_baud = v,
                    None => {
                        eprintln!("[bridge] invalid baud '{}'", args.get(i).map(String::as_str).unwrap_or(""));
                        usage();
                        std::process::exit(1);
                    }
                }
            }
            "--verbose" => {
                verbose = Arc::new(AtomicBool::new(true));
            }
            "-s" | "--serve" => {
                serve_mode = true;
                if let Some(v) = args.get(i + 1) {
                    i += 1;
                    serve_addr = v.clone();
                }
            }
            _ => {
                usage();
                std::process::exit(1);
            }
        }
        i += 1;
    }

    if print_device_only {
        println!("{}", serial::auto_detect_serial());
        return;
    }

    // --stdio exclui só o modo HTTP-standalone (-s): com --http ele combina
    // (frames no stdout + HTTP/SSE da mesma fonte — deploy direto Windows).
    if stdio_mode && serve_mode {
        eprintln!("[bridge] --stdio cannot be combined with -s");
        usage();
        std::process::exit(1);
    }

    // Sem --device e sem fake-scan: autodetecta (paridade com o Zig, que não
    // loga nada sobre device em modo fake-scan).
    if fake_scan_ms.is_none() {
        if serial_device == serial::SERIAL_DEFAULT {
            serial_device = serial::auto_detect_serial();
            logf!("[bridge] device: {} (autodetect)\n", serial_device);
        } else {
            logf!("[bridge] device: {} (--device)\n", serial_device);
        }
    }

    let effective_http_port = Arc::new(AtomicU16::new(HTTP_PORT_DEFAULT));

    if serve_mode {
        let addr_str = serve_addr
            .strip_prefix("http://")
            .or_else(|| serve_addr.strip_prefix("https://"))
            .unwrap_or(&serve_addr);
        let Some(colon) = addr_str.rfind(':') else {
            eprintln!("[bridge] invalid address '{}'; expected host:port", serve_addr);
            std::process::exit(1);
        };
        let host = &addr_str[..colon];
        let Ok(port) = addr_str[colon + 1..].parse::<u16>() else {
            eprintln!("[bridge] invalid port '{}'", &addr_str[colon + 1..]);
            std::process::exit(1);
        };
        if run_http_mode(host, port, fake_scan_ms, verbose, serial_device, serial_baud).is_err() {
            eprintln!("[bridge] could not start HTTP server on '{}'", host);
            std::process::exit(1);
        }
    } else if stdio_mode {
        match run_stdio_mode(fake_scan_ms, serial_device, serial_baud, if http_enabled { Some(http_port) } else { None }) {
            Ok(()) => {
                // stdout fechou (consumidor encerrou o pipe): saída limpa;
                // quem gerencia o ciclo (cliente/GUI/wsl interop) decide religar.
                logf!("[bridge] stdio stream closed, exiting\n");
            }
            Err(err) => {
                logf!("[bridge] stdio error: {}\n", err);
                std::process::exit(1);
            }
        }
    } else if http_enabled {
        // Híbrido: UM único leitor serial compartilhado entre TCP e HTTP
        // (dois leitores competiriam pelos bytes — scans perdidos ~50%).
        logf!("[bridge] hybrid mode: TCP {} + HTTP {}\n", tcp_port, http_port);
        let state = Arc::new(SharedState::new());
        spawn_source_tasks(Arc::clone(&state), fake_scan_ms, Arc::clone(&verbose), serial_device, serial_baud);

        {
            let state = Arc::clone(&state);
            let effective = Arc::clone(&effective_http_port);
            std::thread::spawn(move || {
                if let Err(err) = http_accept_loop("0.0.0.0", http_port, state, effective) {
                    logf!("[bridge] HTTP thread failed: {}\n", err);
                }
            });
        }
        // Pequeno delay para o HTTP bindar antes da GUI conectar.
        std::thread::sleep(Duration::from_millis(100));
        if print_http_port_only {
            println!("{}", effective_http_port.load(Ordering::SeqCst));
            return;
        }
        logf!("[bridge] starting TCP server on 0.0.0.0:{}...\n", tcp_port);
        let listener = match listen_on("0.0.0.0", tcp_port) {
            Ok(l) => l,
            Err(_) => {
                logf!("[bridge] could not bind TCP port {}\n", tcp_port);
                std::process::exit(1);
            }
        };
        tcp_accept_loop(listener, state);
    } else {
        if print_http_port_only {
            // Sem HTTP habilitado, reporta a porta padrão (não subiu servidor).
            println!("{}", effective_http_port.load(Ordering::SeqCst));
            return;
        }
        run_tcp_mode(tcp_port, fake_scan_ms, verbose, serial_device, serial_baud);
    }
}

// ---------------------------------------------------------------- Debug dumps

fn printable_sum(buf: &[u8]) -> String {
    let mut out = String::new();
    for &ch in buf {
        match ch {
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            32..=126 => out.push(ch as char),
            _ => out.push('.'),
        }
    }
    out
}

fn hex_dump(buf: &[u8]) -> String {
    let mut out = String::new();
    for (i, b) in buf.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{:02x}", b));
    }
    out
}

// ---------------------------------------------------------------- Tests

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with(data: &[u8]) -> Arc<SharedState> {
        let s = Arc::new(SharedState::new());
        s.update(data);
        s
    }

    #[test]
    fn update_and_get() {
        let state = state_with(b"1234567890");
        assert_eq!(state.get().unwrap(), b"1234567890");
    }

    // Regressão (bug do usuário): a GUI viaja pelo /stream; ao reconectar
    // (timeout de 30s em stream idle) o bridge reenviava o último scan e o
    // backup do dia acumulava o MESMO código a cada ~32s, sem ninguém
    // escaneando. O assinante agora nasce no seq atual (só scans futuros).
    #[test]
    fn sse_subscribe_does_not_replay_last_scan() {
        let state = state_with(b"7898405966679");
        // Assinante novo: nenhum replay do último scan conhecido.
        let mut seq = state.current_seq();
        assert!(state.read_since(&mut seq).is_none());
        // Scan novo (inclusive repetido = nova leitura física) é entregue.
        state.update(b"7898405966679");
        assert_eq!(state.read_since(&mut seq).unwrap(), b"7898405966679");
        // Nada mais chega até a próxima atualização.
        assert!(state.read_since(&mut seq).is_none());
        // Heartbeat: seq estável enquanto o stream fica idle.
        assert_eq!(state.current_seq(), seq);
    }

    #[test]
    fn read_new_detects_changes() {
        let state = Arc::new(SharedState::new());
        let mut prev = Vec::new();
        state.update(b"first");
        assert_eq!(state.read_new(&mut prev).unwrap(), b"first");
        assert!(state.read_new(&mut prev).is_none());
        state.update(b"second");
        assert_eq!(state.read_new(&mut prev).unwrap(), b"second");
    }

    #[test]
    fn read_new_same_data_is_none() {
        let state = Arc::new(SharedState::new());
        let mut prev = Vec::new();
        state.update(b"abc");
        state.read_new(&mut prev).unwrap();
        state.update(b"abc");
        assert!(state.read_new(&mut prev).is_none());
    }

    #[test]
    fn empty_get_is_none() {
        let state = Arc::new(SharedState::new());
        assert!(state.get().is_none());
    }

    #[test]
    fn update_overwrites() {
        let state = Arc::new(SharedState::new());
        state.update(b"old");
        state.update(b"new");
        assert_eq!(state.get().unwrap(), b"new");
    }

    #[test]
    fn read_since_starts_from_current_seq() {
        let state = Arc::new(SharedState::new());
        state.update(b"before-connect");
        let mut last_seq = state.current_seq();
        assert!(state.read_since(&mut last_seq).is_none());
        state.update(b"after-connect");
        assert_eq!(state.read_since(&mut last_seq).unwrap(), b"after-connect");
    }

    #[test]
    fn read_since_delivers_identical_repeats() {
        let state = Arc::new(SharedState::new());
        let mut last_seq = state.current_seq();
        state.update(b"1111");
        assert_eq!(state.read_since(&mut last_seq).unwrap(), b"1111");
        state.update(b"1111");
        assert_eq!(state.read_since(&mut last_seq).unwrap(), b"1111");
    }

    #[test]
    fn read_since_empty_is_none() {
        let state = Arc::new(SharedState::new());
        let mut last_seq = state.current_seq();
        assert!(state.read_since(&mut last_seq).is_none());
    }

    #[test]
    fn parse_http_path_cases() {
        assert_eq!(parse_http_path(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"), Some(&b"/"[..]));
        assert_eq!(parse_http_path(b"GET /stream HTTP/1.1\r\n\r\n"), Some(&b"/stream"[..]));
        assert_eq!(parse_http_path(b"GET /latest?ts=123 HTTP/1.1\r\n\r\n"), Some(&b"/latest?ts=123"[..]));
        assert_eq!(parse_http_path(b"not-http"), None);
        assert_eq!(parse_http_path(b""), None);
        assert_eq!(parse_http_path(b"POST /data HTTP/1.1\r\nContent-Length: 0\r\n\r\n"), Some(&b"/data"[..]));
    }

    #[test]
    fn json_escape_controls() {
        let mut out = String::new();
        json_escape(b"a\"b\\c\nd\re\tf\x01", &mut out);
        assert_eq!(out, "a\\\"b\\\\c\\nd\\re\\tf\\u0001");
    }

    #[test]
    fn line_assembler_via_core() {
        let mut asm = LineAssembler::new();
        let mut lines = Vec::new();
        asm.feed(b"7898567704461\r\n", &mut lines);
        assert_eq!(lines, vec![b"7898567704461\r\n".to_vec()]);
    }
}
