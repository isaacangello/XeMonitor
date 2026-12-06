//! XeMonitor GUI — GTK4 (porta de src/gui.zig; substitui o SDL3+dvui instável).
//!
//! Fase 2 (MVP funcional): status do bridge/cliente, histórico via SSE do
//! bridge com backup xemonitor-scans-YYYY-MM-DD.log, controle do cliente.
//! A conf é SOMENTE LEITURA — o entrypoint é dono da configuração
//! (KNOWN_ISSUES #37: GUI não edita porta/modo).

use std::io::{Read, Write};
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;

use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow, Box, Button, Label, Orientation, ScrolledWindow, TextView};

const APP_ID: &str = "io.github.isaacangello.XeMonitor";
const APP_VERSION: &str = env!("XEMONITOR_VERSION");

struct Conf {
    tcp_host: String,
    tcp_port: u16,
    http_port: u16,
    client_path: String,
    auto_start: bool,
}

fn read_conf() -> Conf {
    let dir = xemonitor_core::paths::config_dir();
    let raw = std::fs::read_to_string(dir.join("xemonitor-gui.conf")).unwrap_or_default();
    let mut c = Conf {
        tcp_host: "127.0.0.1".into(),
        tcp_port: 9000,
        http_port: 9001,
        client_path: "/usr/local/bin/xemonitor".into(),
        auto_start: true,
    };
    for line in raw.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().to_string();
        match k {
            "tcp_host" => c.tcp_host = v,
            "tcp_port" => c.tcp_port = v.parse().unwrap_or(9000),
            "http_port" => c.http_port = v.parse().unwrap_or(9001),
            "client_path" => c.client_path = v,
            "auto_start" => c.auto_start = v == "true" || v == "1",
            _ => {} // chaves desconhecidas são ignoradas (nunca descartadas: GUI não reescreve)
        }
    }
    c
}

fn scans_backup_path() -> std::path::PathBuf {
    let date = xemonitor_core::timefmt::today_date();
    xemonitor_core::paths::config_dir().join(format!("xemonitor-scans-{}.log", date))
}

fn append_scans_backup(code: &str, ts_ms: i64) {
    let secs = ts_ms / 1000;
    let hms = format!("{:02}:{:02}:{:02}", (secs % 86400) / 3600, (secs % 3600) / 60, secs % 60);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(scans_backup_path()) {
        let _ = writeln!(f, "[{}] {}", hms, code);
    }
}

/// Extrai code/ts de uma linha SSE `data: {"code":"...","ts":...}`.
fn parse_sse(line: &[u8]) -> Option<(String, i64)> {
    let s = std::str::from_utf8(line).ok()?;
    let rest = s.strip_prefix("data: ")?.trim();
    let code_start = rest.find("\"code\":\"")? + 8;
    let code_end = rest[code_start..].find('"')? + code_start;
    let code = rest[code_start..code_end].to_string();
    let ts: i64 = rest
        .split("\"ts\":")
        .nth(1)
        .and_then(|v| v.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    Some((code, ts))
}

fn bridge_status_str(conf: &Conf) -> String {
    // /health vai para a porta HTTP (9001); a TCP (9000) é cru e não fala HTTP.
    let tcp_ok = std::net::TcpStream::connect((conf.tcp_host.as_str(), conf.tcp_port)).is_ok();
    let http_ok = match std::net::TcpStream::connect((conf.tcp_host.as_str(), conf.http_port)) {
        Ok(mut s) => {
            let req = format!(
                "GET /health HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                conf.tcp_host
            );
            if s.write_all(req.as_bytes()).is_err() {
                false
            } else {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut buf = String::new();
                let _ = s.read_to_string(&mut buf);
                buf.contains("200 OK")
            }
        }
        Err(_) => false,
    };
    match (tcp_ok, http_ok) {
        (true, true) => {
            format!("Bridge: rodando (TCP {} + HTTP {})", conf.tcp_port, conf.http_port)
        }
        (true, false) => "Bridge: parcial (TCP aberto, HTTP falhou)".into(),
        (false, _) => "Bridge: PARADO".into(),
    }
}

fn kill_stale_client() {
    let _ = std::process::Command::new("pkill").args(["-9", "-x", "xemonitor"]).status();
}

fn spawn_client(conf: &Conf) -> Option<std::process::Child> {
    kill_stale_client();
    std::process::Command::new(&conf.client_path)
        .arg("--tcp")
        .arg(format!("{}:{}", conf.tcp_host, conf.tcp_port))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
}

enum Msg {
    Scan(String, i64),
    Status(String),
    ClientRunning,
    ClientGone,
}

fn main() {
    let log_path = xemonitor_core::logx::init();
    eprintln!("[info] log file: {log_path}");
    eprintln!("[info] xemonitor-gui {} (GTK4)", APP_VERSION);

    let app = Application::builder().application_id(APP_ID).build();
    // O entrypoint executa com --replace --bridge-ready: registra (e ignora)
    // para o GApplication não abortar com "Opção desconhecida".
    use gtk4::glib::OptionArg;
    app.add_main_option(
        "replace",
        b'r'.into(),
        gtk4::glib::OptionFlags::NONE,
        OptionArg::None,
        "Replace running instance (compat entrypoint)",
        None,
    );
    app.add_main_option(
        "bridge-ready",
        0.into(),
        gtk4::glib::OptionFlags::NONE,
        OptionArg::None,
        "Bridge already validated (compat entrypoint)",
        None,
    );
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
    let conf = Arc::new(read_conf());
    let window = ApplicationWindow::builder()
        .application(app)
        .title(format!("XeMonitor {APP_VERSION} — GTK4"))
        .default_width(560)
        .default_height(520)
        .build();

    let status = Label::new(Some("Bridge: verificando..."));
    let client_lbl = Label::new(Some("Cliente: —"));
    let hist = TextView::new();
    hist.set_editable(false);
    hist.set_monospace(true);
    let scroll = ScrolledWindow::builder()
        .child(&hist)
        .vexpand(true)
        .build();

    let btn_row = Box::new(Orientation::Horizontal, 8);
    let btn_client = Button::with_label("Iniciar cliente");
    let btn_backup = Button::with_label("Abrir backup");
    btn_row.append(&btn_client);
    btn_row.append(&btn_backup);

    let vbox = Box::new(Orientation::Vertical, 8);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);
    vbox.append(&status);
    vbox.append(&client_lbl);
    vbox.append(&scroll);
    vbox.append(&btn_row);
    let ver = Label::new(Some(&format!(
        "v{APP_VERSION} · fonte da conf: entrypoint (só leitura) · {}",
        conf.client_path
    )));
    vbox.append(&ver);

    window.set_child(Some(&vbox));
    window.present();

    // ---- canal UI <- threads (std mpsc + dreno por timeout na thread de UI)
    let (tx, rx) = std::sync::mpsc::channel::<Msg>();
    let hist_buf = hist.buffer();
    let mut end = hist_buf.end_iter();

    // backfill do backup de hoje (o arquivo é a fonte persistente)
    if let Ok(data) = std::fs::read_to_string(scans_backup_path()) {
        for line in data.lines().rev().take(200).collect::<Vec<_>>().into_iter().rev() {
            hist_buf.insert(&mut end, &format!("{line}\n"));
        }
    }

    // ---- worker SSE (histórico; reconecta a cada 2s)
    {
        let conf = Arc::clone(&conf);
        let tx = tx.clone();
        std::thread::spawn(move || {
            loop {
                let addr = format!("{}:{}", conf.tcp_host, conf.http_port);
                let req = format!(
                    "GET /stream HTTP/1.1\r\nHost: {addr}\r\nAccept: text/event-stream\r\n\r\n"
                );
                if let Ok(mut s) = std::net::TcpStream::connect(&addr) {
                    if s.write_all(req.as_bytes()).is_ok() {
                        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(30)));
                        let mut buf = [0u8; 4096];
                        let mut acc: Vec<u8> = Vec::new();
                        loop {
                            match s.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    acc.extend_from_slice(&buf[..n]);
                                    while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
                                        let line: Vec<u8> = acc.drain(..=pos).collect();
                                        if let Some((code, ts)) = parse_sse(&line) {
                                            let _ = tx.send(Msg::Scan(code, ts));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = tx.send(Msg::Status("SSE: reconectando em 2s...".into()));
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });
    }

    // ---- worker status (bridge + cliente, 2s)
    {
        let conf = Arc::clone(&conf);
        let tx = tx.clone();
        std::thread::spawn(move || loop {
            let _ = tx.send(Msg::Status(bridge_status_str(&conf)));
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }

    // ---- cliente: spawn + monitor com backoff (2s/5s/10s)
    {
        let conf = Arc::clone(&conf);
        let tx = tx.clone();
        std::thread::spawn(move || {
            if !conf.auto_start {
                let _ = tx.send(Msg::ClientGone);
                return;
            }
            let mut backoff = 2u64;
            loop {
                match spawn_client(&conf) {
                    Some(mut child) => {
                        let _ = tx.send(Msg::ClientRunning);
                        let _ = child.wait();
                    }
                    None => {}
                }
                let _ = tx.send(Msg::ClientGone);
                std::thread::sleep(std::time::Duration::from_secs(backoff));
                backoff = (backoff * 2).min(10);
            }
        });
    }

    // ---- dreno das mensagens na thread de UI (50ms)
    let status_c = status.clone();
    let client_c = client_lbl.clone();
    let buf_c = hist_buf.clone();
    let view_c = hist.clone();
    let client_target = format!("{} --tcp {}:{}", conf.client_path, conf.tcp_host, conf.tcp_port);
    gtk4::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
        loop {
            match rx.try_recv() {
                Ok(Msg::Scan(code, ts)) => {
                    append_scans_backup(&code, ts);
                    let secs = ts / 1000;
                    let hms = format!(
                        "[{:02}:{:02}:{:02}]",
                        (secs % 86400) / 3600,
                        (secs % 3600) / 60,
                        secs % 60
                    );
                    let mut e = buf_c.end_iter();
                    buf_c.insert(&mut e, &format!("{hms} {code}\n"));
                    view_c.scroll_to_iter(&mut buf_c.end_iter(), 0.0, true, 0.0, 1.0);
                }
                Ok(Msg::Status(s)) => status_c.set_text(&s),
                Ok(Msg::ClientRunning) => {
                    client_c.set_text(&format!("Cliente: rodando ({client_target})"))
                }
                Ok(Msg::ClientGone) => {
                    client_c.set_text("Cliente: parado (reiniciando com backoff...)")
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        gtk4::glib::ControlFlow::Continue
    });

    // ---- botões
    {
        let conf = Arc::clone(&conf);
        let tx = tx.clone();
        btn_client.connect_clicked(move |_| {
            kill_stale_client();
            if spawn_client(&conf).is_some() {
                let _ = tx.send(Msg::Status("Cliente iniciado manualmente".into()));
            }
        });
    }
    {
        btn_backup.connect_clicked(move |_| {
            let _ = std::process::Command::new("xdg-open")
                .arg(scans_backup_path())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        });
    }
}
