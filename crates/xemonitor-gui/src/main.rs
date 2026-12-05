//! XeMonitor GUI — porta Rust do `src/gui.zig` (fase GTK4).
//!
//! Substitui o GUI SDL3+dvui (instável — decisão do usuário: GTK ou Qt;
//! escolhido GTK4 via gtk4-rs, bindings oficiais e maduros em Rust).
//!
//! Scaffold (fase 1 do port): janela com status do bridge (TCP 9000 +
//! HTTP /health) e versão. Painéis de config/histórico/bandeja entram nas
//! próximas fases, reaproveitando `xemonitor-core` (paths, logger).

use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow, Button, Label, Orientation};

const APP_ID: &str = "io.github.isaacangello.XeMonitor";
const TCP_HOST: &str = "127.0.0.1";
const TCP_PORT: u16 = 9000;
const HTTP_PORT: u16 = 9001;
const APP_VERSION: &str = env!("XEMONITOR_VERSION");

/// Checagem de bridge sem dependências: TCP conecta e /health responde.
fn bridge_status() -> String {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let Ok(mut stream) = TcpStream::connect((TCP_HOST, TCP_PORT)) else {
        return format!("Parado (TCP {TCP_PORT} inacessível)");
    };
    let _ = stream.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    let mut buf = String::new();
    if stream.read_to_string(&mut buf).is_ok() && buf.contains("200 OK") {
        format!("Rodando (TCP {TCP_PORT} + HTTP {HTTP_PORT})")
    } else {
        format!("Parcial (TCP {TCP_PORT} aberto, HTTP {HTTP_PORT} sem resposta)")
    }
}

fn build_ui(app: &Application) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title(format!("XeMonitor {APP_VERSION}"))
        .default_width(420)
        .default_height(180)
        .build();

    let status = Label::new(Some(&format!("Bridge: {}", bridge_status())));
    let version = Label::new(Some(&format!("Versão {APP_VERSION} (GUI GTK4 — fase 1)")));

    let status_clone = status.clone();
    let refresh = Button::with_label("Verificar bridge");
    refresh.connect_clicked(move |_| {
        status_clone.set_text(&format!("Bridge: {}", bridge_status()));
    });

    let box_ = gtk4::Box::new(Orientation::Vertical, 12);
    box_.set_margin_top(24);
    box_.set_margin_bottom(24);
    box_.set_margin_start(24);
    box_.set_margin_end(24);
    box_.append(&status);
    box_.append(&version);
    box_.append(&refresh);

    window.set_child(Some(&box_));
    window.present();
}

fn main() {
    let log_path = xemonitor_core::logx::init();
    eprintln!("[info] log file: {}", log_path);
    eprintln!("[info] xemonitor-gui {} (GTK4)", APP_VERSION);

    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}
