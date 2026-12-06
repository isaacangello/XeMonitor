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
use gtk4::{
    Application, ApplicationWindow, Box, Button, CheckButton, ComboBoxText, Entry, Label,
    Orientation, ScrolledWindow, TextView,
};

const APP_ID: &str = "io.github.isaacangello.XeMonitor";
const APP_VERSION: &str = env!("XEMONITOR_VERSION");

// ---------------------------------------------------------------- presets

/// Preset de leitor (seção do readers.conf — arquivo dono da GUI).
#[derive(Clone)]
struct Preset {
    id: String,
    label: String,
    device: String,
    baud: String,
    dtr_rts: bool,
    enter: bool,
}

fn readers_conf_path() -> std::path::PathBuf {
    xemonitor_core::paths::config_dir().join("readers.conf")
}

/// Lê readers.conf; se não existir, semeia com o preset golden a partir da
/// conf atual (device + baud padrão do projeto).
fn load_presets(conf: &Conf) -> Vec<Preset> {
    let path = readers_conf_path();
    if !path.exists() {
        let golden = Preset {
            id: "golden-honeywell-1900".into(),
            label: "Honeywell 1900 (Granit)".into(),
            device: conf.serial_device.clone(),
            baud: conf.baud.clone(),
            dtr_rts: true,
            enter: true,
        };
        let _ = save_presets(&[golden.clone()]);
        return vec![golden];
    }
    let Ok(raw) = std::fs::read_to_string(&path) else { return Vec::new() };
    let mut out: Vec<Preset> = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            out.push(Preset {
                id: line[1..line.len() - 1].to_string(),
                label: String::new(),
                device: String::new(),
                baud: "115200".into(),
                dtr_rts: false,
                enter: true,
            });
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            match k.trim() {
                "label" => cur.label = v.to_string(),
                "device" => cur.device = v.to_string(),
                "baud" => cur.baud = v.to_string(),
                "dtr_rts" => cur.dtr_rts = v == "true" || v == "1",
                "enter" => cur.enter = v == "true" || v == "1",
                _ => {}
            }
        }
    }
    out
}

fn save_presets(presets: &[Preset]) -> std::io::Result<()> {
    let mut s = String::from("# readers.conf — presets de leitores (dono: GUI).\n");
    s.push_str("# Edição direta permitida; [id] = seção, label = nome exibido.\n");
    for p in presets {
        s.push_str(&format!(
            "\n[{p}]\nlabel = {l}\ndevice = {d}\nbaud = {b}\ndata_bits = 8\nparity = none\nstop_bits = 1\nflow = none\ndtr_rts = {dr}\nenter = {en}\n",
            p = p.id,
            l = p.label,
            d = p.device,
            b = p.baud,
            dr = if p.dtr_rts { "true" } else { "false" },
            en = if p.enter { "true" } else { "false" },
        ));
    }
    std::fs::write(readers_conf_path(), s)
}

/// Caminho do entrypoint instalado (fallback: junto ao cwd).
fn entrypoint_path() -> std::path::PathBuf {
    let p = std::path::PathBuf::from("/usr/local/bin/run_xemonitor.sh");
    if p.exists() { p } else { std::path::PathBuf::from("./run_xemonitor.sh") }
}

struct Conf {
    tcp_host: String,
    tcp_port: u16,
    http_port: u16,
    client_path: String,
    auto_start: bool,
    serial_device: String,
    baud: String,
    reader: String,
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
        serial_device: "/dev/ttyUSB0".into(),
        baud: "115200".into(),
        reader: String::new(),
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
            "serial_device" => c.serial_device = v,
            "baud" => c.baud = v,
            "reader" => c.reader = v,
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
    RepairDone(String),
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
    let btn_repair = Button::with_label("Reparar (LKG)");
    let btn_factory = Button::with_label("Restaurar fábrica");
    let btn_readers = Button::with_label("Leitores...");
    btn_row.append(&btn_client);
    btn_row.append(&btn_backup);
    btn_row.append(&btn_repair);
    btn_row.append(&btn_factory);
    btn_row.append(&btn_readers);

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
                Ok(Msg::RepairDone(s)) => status_c.set_text(&s),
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
    // Reparar (LKG) / Restaurar fábrica: roda o entrypoint --repair async.
    {
        let tx_r = tx.clone();
        btn_repair.connect_clicked(move |_| run_repair(false, tx_r.clone()));
        let tx_f = tx.clone();
        btn_factory.connect_clicked(move |_| run_repair(true, tx_f.clone()));
    }
    {
        let conf_c = Arc::clone(&conf);
        let tx_w = tx.clone();
        let app_c = app.clone();
        btn_readers.connect_clicked(move |_| {
            open_readers_window(&app_c, &conf_c, tx_w.clone());
        });
    }
}

/// Reparo de 1 clique: `run_xemonitor.sh --repair [--factory]` em thread;
/// o resultado chega via Msg::RepairDone (a GUI NÃO é tocada pelo repair).
fn run_repair(factory: bool, tx: std::sync::mpsc::Sender<Msg>) {
    let mut cmd = std::process::Command::new("bash");
    cmd.arg(entrypoint_path()).arg("--repair");
    if factory {
        cmd.arg("--factory");
    }
    let _ = tx.send(Msg::Status(if factory {
        "Reparo: restaurando FÁBRICA (golden)...".to_string()
    } else {
        "Reparo: restaurando LKG...".to_string()
    }));
    std::thread::spawn(move || {
        let ok = cmd
            .stdout(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let _ = tx.send(Msg::RepairDone(if ok {
            "[OK] Reparo completo (bridge validado, cliente religando)".into()
        } else {
            "[ERRO] Reparo falhou (ver ~/.config/xemonitor/console.log)".into()
        }));
    });
}

/// Aplica mudanças via entrypoint (--set ... --bridge-only) em thread;
/// o bridge é reconciliado/reiniciado e o health valida. Resultado via
/// Msg::RepairDone. Nunca escreve a conf direto (dono: entrypoint).
fn run_apply(args: &[&str], tx: std::sync::mpsc::Sender<Msg>) {
    let mut cmd = std::process::Command::new("bash");
    cmd.arg(entrypoint_path()).arg("--set");
    for a in args {
        cmd.arg(a);
    }
    cmd.arg("--bridge-only");
    let _ = tx.send(Msg::Status(format!("Aplicando: --set {} ...", args.join(" "))));
    std::thread::spawn(move || {
        let ok = cmd
            .stdout(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let _ = tx.send(Msg::RepairDone(if ok {
            "[OK] Configuração aplicada e validada".into()
        } else {
            "[ERRO] Falha ao aplicar (conf mantida; ver console.log)".into()
        }));
    });
}

/// Janela filha "Leitores": presets (readers.conf, dono: GUI) + portas.
fn open_readers_window(app: &Application, conf: &Conf, tx: std::sync::mpsc::Sender<Msg>) {
    let win = ApplicationWindow::builder()
        .application(app)
        .title("XeMonitor — Leitores e Conexão")
        .default_width(520)
        .default_height(420)
        .build();

    let presets = Arc::new(load_presets(conf));

    let combo = ComboBoxText::new();
    for p in presets.iter() {
        combo.append(Some(&p.id), &format!("{} ({})", p.label, p.id));
    }
    // seleciona o ativo (conf.reader) ou o primeiro
    let active_idx = presets
        .iter()
        .position(|p| p.id == conf.reader)
        .unwrap_or(0);
    combo.set_active(Some(active_idx as u32));

    let lbl = Entry::new();
    let dev = Entry::new();
    let baud = Entry::new();
    let dtr = CheckButton::with_label("DTR/RTS obrigatórios (Honeywell serial)");
    let ent = CheckButton::with_label("Enviar Enter após o código");
    let tcp = Entry::new();
    let http = Entry::new();

    let grid = gtk4::Grid::new();
    grid.set_row_spacing(6);
    grid.set_column_spacing(10);
    fn add_row<W: IsA<gtk4::Widget>>(g: &gtk4::Grid, r: i32, name: &str, w: &W) {
        g.attach(&Label::new(Some(name)), 0, r, 1, 1);
        g.attach(w, 1, r, 1, 1);
    }
    add_row(&grid, 0, "Preset:", &combo);
    add_row(&grid, 1, "Nome:", &lbl);
    add_row(&grid, 2, "Device:", &dev);
    add_row(&grid, 3, "Baud:", &baud);
    grid.attach(&dtr, 1, 4, 1, 1);
    grid.attach(&ent, 1, 5, 1, 1);
    add_row(&grid, 6, "TCP do bridge:", &tcp);
    add_row(&grid, 7, "HTTP/SSE (histórico):", &http);

    let presets_c = Arc::clone(&presets);
    let lbl_c = lbl.clone();
    let dev_c = dev.clone();
    let baud_c = baud.clone();
    let dtr_c = dtr.clone();
    let ent_c = ent.clone();
    combo.connect_changed(move |c| {
        if let Some(id) = c.active_id() {
            if let Some(p) = presets_c.iter().find(|p| p.id == id) {
                lbl_c.set_text(&p.label);
                dev_c.set_text(&p.device);
                baud_c.set_text(&p.baud);
                dtr_c.set_active(p.dtr_rts);
                ent_c.set_active(p.enter);
            }
        }
    });
    if let Some(p) = presets.get(active_idx) {
        lbl.set_text(&p.label);
        dev.set_text(&p.device);
        baud.set_text(&p.baud);
        dtr.set_active(p.dtr_rts);
        ent.set_active(p.enter);
    }
    tcp.set_text(&conf.tcp_port.to_string());
    http.set_text(&conf.http_port.to_string());

    let row = Box::new(Orientation::Horizontal, 8);
    let b_new = Button::with_label("Inserir preset");
    let b_save = Button::with_label("Salvar");
    let b_apply = Button::with_label("Aplicar nova configuração");
    let b_ports = Button::with_label("Aplicar portas");
    let b_golden = Button::with_label("Restaurar padrões");
    row.append(&b_new);
    row.append(&b_save);
    row.append(&b_apply);
    row.append(&b_ports);
    row.append(&b_golden);

    let vbox = Box::new(Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);
    vbox.append(&grid);
    vbox.append(&row);

    let note = Label::new(Some(&format!(
        "Arquivo: {} (editável direto; dono: GUI)",
        readers_conf_path().display()
    )));
    vbox.append(&note);
    win.set_child(Some(&vbox));

    // ---- handlers
    let presets_s = Arc::clone(&presets);
    let combo_s = combo.clone();
    let (lbl_s, dev_s, baud_s, dtr_s, ent_s) = (lbl.clone(), dev.clone(), baud.clone(), dtr.clone(), ent.clone());
    b_new.connect_clicked(move |_| {
        let mut list = load_presets_from(&presets_s);
        let n = list.len() + 1;
        list.push(Preset {
            id: format!("leitor-{n}"),
            label: format!("Leitor {n}"),
            device: String::new(),
            baud: "115200".into(),
            dtr_rts: false,
            enter: true,
        });
        if save_presets(&list).is_ok() {
            combo_s.append(Some(&format!("leitor-{n}")), &format!("Leitor {n} (leitor-{n})"));
            combo_s.set_active(Some((list.len() - 1) as u32));
            let _ = (&lbl_s, &dev_s, &baud_s, &dtr_s, &ent_s);
        }
    });

    // Salvar: atualiza a seção selecionada com os campos e grava o arquivo.
    let presets_sv = Arc::clone(&presets);
    let combo_sv = combo.clone();
    let (lbl_v, dev_v, baud_v, dtr_v, ent_v) = (lbl.clone(), dev.clone(), baud.clone(), dtr.clone(), ent.clone());
    b_save.connect_clicked(move |_| {
        let Some(id) = combo_sv.active_id().map(|s| s.to_string()) else { return };
        let mut list = load_presets_from(&presets_sv);
        if let Some(p) = list.iter_mut().find(|p| p.id == id) {
            p.label = lbl_v.text().to_string();
            p.device = dev_v.text().to_string();
            p.baud = baud_v.text().to_string();
            p.dtr_rts = dtr_v.is_active();
            p.enter = ent_v.is_active();
        }
        let _ = save_presets(&list);
    });

    // Aplicar: salva e pede ao entrypoint (--set serial_device/baud/reader).
    let tx_a = tx.clone();
    let presets_a = Arc::clone(&presets);
    let combo_a = combo.clone();
    let (dev_a, baud_a) = (dev.clone(), baud.clone());
    b_apply.connect_clicked(move |_| {
        let Some(id) = combo_a.active_id().map(|s| s.to_string()) else { return };
        let device = dev_a.text().to_string();
        let baud = baud_a.text().to_string();
        let mut list = load_presets_from(&presets_a);
        if let Some(p) = list.iter_mut().find(|p| p.id == id) {
            p.device = device.clone();
            p.baud = baud.clone();
        }
        let _ = save_presets(&list);
        run_apply(
            &[
                &format!("serial_device={device}"),
                &format!("baud={baud}"),
                &format!("reader={id}"),
            ],
            tx_a.clone(),
        );
    });

    // Aplicar portas: --set tcp_port/http_port (--bridge-only valida).
    let tx_p = tx.clone();
    let (tcp_p, http_p) = (tcp.clone(), http.clone());
    b_ports.connect_clicked(move |_| {
        run_apply(
            &[
                &format!("tcp_port={}", tcp_p.text()),
                &format!("http_port={}", http_p.text()),
            ],
            tx_p.clone(),
        );
    });

    // Restaurar padrões: golden de fábrica (o mesmo botão da janela principal).
    let tx_g = tx.clone();
    b_golden.connect_clicked(move |_| run_repair(true, tx_g.clone()));

    win.present();
}

fn load_presets_from(presets: &[Preset]) -> Vec<Preset> {
    presets.to_vec()
}
