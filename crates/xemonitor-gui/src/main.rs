//! XeMonitor GUI — GTK4 (porta de src/gui.zig; substitui o SDL3+dvui instável).
//!
//! Aparência: tema dark-green adaptado do projeto PVZ2 Gardendless
//! (Tauri/Rust, desktop/src/styles.css + settings.css) — tokens copiados:
//! bg #07130d/#030a06, painéis radius 16px com gradiente rgba(23,54,34,.72)
//! → rgba(9,24,15,.82), lime #b9ef7a, gold #f4c65d (botão primário),
//! text #f2f8e8, muted #a7b9a4, danger #f08a72.
//! i18n: t(key) us/pt_br via lang= da conf (dono: entrypoint).
//! Conf: SOMENTE LEITURA (anti-drift KNOWN_ISSUES #37).

// Janela sem console no Windows: sem isso o Rust compila como *console
// subsystem* e abre um terminal atrás da GUI (sintoma real 2026-12-11).
// No Linux o atributo é ignorado — a GUI continua exatamente igual.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::{ErrorKind, Read, Write};

// Decoração NATIVA do Windows (barra de título + minimizar/maximizar/fechar
// nos tamanhos do sistema). Sem isso o GTK4 desenha a própria decoração (CSD)
// e os botões ficam gigantes ao lado dos do Windows (sintoma real 2026-12-11).
// Tem de ser definido ANTES de o GTK inicializar — por isso em main(), não em
// apply_theme(). No Linux não existe CSD/SSD assim: fica como está.
#[cfg(windows)]
fn use_native_window_decorations() {
    // SAFETY: processo single-threaded neste ponto (main, antes do gtk::init).
    unsafe {
        std::env::set_var("GTK_CSD", "0");
    }
}
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;

use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box, Button, CheckButton, ComboBoxText, Entry, Label,
    Orientation, ScrolledWindow, TextView,
};

const APP_ID: &str = "io.github.isaacangello.XeMonitor";
const APP_VERSION: &str = env!("XEMONITOR_VERSION");
// Linux: o .ico (gdk-pixbuf do Linux o decodifica; comportamento histórico).
// Windows: o PNG 256x256 extraído do mesmo .ico — o GTK4 do Windows (msys2)
// NÃO tem loader de .ico e o ícone não aparece na janela/tarefa
// (sintoma real 2026-12-11: "[warn] icon decode: Compressed icons ...").
#[cfg(unix)]
const ICON_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/xemonitor.ico"
));
#[cfg(windows)]
const ICON_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/xemonitor.png"
));

// Bandeja nativa do Windows (Shell_NotifyIcon) — par da ksni do Linux.
#[cfg(windows)]
mod tray_win;

/// Canal para pedir à bandeja nativa que se remova antes de sair (sem isso o
/// ícone fica "fantasma" na bandeja do Windows até o próximo hover).
#[cfg(windows)]
static TRAY_STOP: std::sync::OnceLock<std::sync::Mutex<Option<std::sync::mpsc::Sender<()>>>> =
    std::sync::OnceLock::new();

#[cfg(windows)]
fn stop_tray() {
    if let Some(m) = TRAY_STOP.get() {
        if let Ok(g) = m.lock() {
            if let Some(tx) = g.as_ref() {
                let _ = tx.send(());
            }
        }
    }
}

// ---------------------------------------------------------------- tema

/// Tema dark-amber (tokens do PVZ2 Gardendless com acentos TROCADOS para a
/// família DOURADA do ícone do app — pedido do usuário 2026-12-06). GTK4 CSS
/// não suporta box-shadow/transition/letter-spacing — adaptado.
const THEME_CSS_DARK: &str = r#"
window.root, window.dialog-root {
  background:
    radial-gradient(circle at 50% -10%, alpha(#d8942f, 0.18), transparent 42%),
    linear-gradient(155deg, #131007, #0a0805);
  color: #f6f2e2;
}
.panel {
  margin: 0 0 14px;
  padding: 16px 18px;
  border: 1px solid alpha(#f4c65d, 0.16);
  border-radius: 16px;
  background:
    linear-gradient(145deg, alpha(#2b2414, 0.72), alpha(#14110a, 0.82));
}
.panel-title { font-size: 17px; font-weight: 700; color: #f6f2e2; }
.panel-hint  { font-size: 12px; color: #b3ab9a; }
.subtitle    { font-size: 11px; color: #b3ab9a; }
.status      { font-size: 13px; color: #b3ab9a; }
.status-ok   { color: #f4c65d; }
.status-warn { color: #e08a3c; }
.status-err  { color: #f08a72; }
.chip {
  font-family: monospace; font-size: 11px; color: #ece2c8;
  padding: 1px 6px; border: 1px solid alpha(#f4c65d, 0.16);
  border-radius: 5px; background: alpha(white, 0.04);
}
button {
  min-height: 40px; padding: 0 14px; border-radius: 10px;
  border: 1px solid alpha(#f4c65d, 0.30);
  background: alpha(#1f1a0e, 0.85); color: #f6f2e2;
  font-weight: 700; font-size: 12px;
}
button:hover { border-color: alpha(#f4c65d, 0.50); }
button.primary {
  border-color: #f6cf70;
  background: linear-gradient(180deg, #f8d374, #e7af3e);
  color: #231b08;
}
button.lime {
  border-color: alpha(#f4c65d, 0.50);
  background: alpha(#f4c65d, 0.10);
  color: #f8e3b0;
}
entry {
  min-height: 38px; padding: 0 12px; border-radius: 10px;
  border: 1px solid alpha(#f4c65d, 0.30);
  background: alpha(#0c0a05, 0.82); color: #f6f2e2;
}
entry:focus-within { border-color: alpha(#f4c65d, 0.60); }
combobox button { min-height: 36px; }
checkbutton { color: #cfc7b2; font-size: 12px; }
textview { background: alpha(#0c0a05, 0.55); color: #ece2c8; font-family: monospace; font-size: 12px; }
textview text { background: transparent; color: #ece2c8; }
scrolledwindow { border: 1px solid alpha(#f4c65d, 0.16); border-radius: 10px; background: alpha(#0c0a05, 0.55); }
/* Botões da decoração (minimizar/maximizar/fechar) NÃO são nossos botões:
   sem isto eles herdam o `button { min-height: 40px }` acima e ficam
   gigantes ao lado dos botões do Windows. */
windowcontrols button, .titlebutton {
  min-height: 0; min-width: 0; padding: 3px 6px; margin: 3px 2px;
  border-radius: 6px; border: 1px solid transparent; background: transparent;
  font-weight: 400;
}
windowcontrols button:hover, .titlebutton:hover { border-color: alpha(#f4c65d, 0.35); background: alpha(#f4c65d, 0.10); }
"#;

/// Par claro do dark-amber: mesma família dourada, agora sobre marfim.
/// Existe porque a GUI passou a **seguir o tema do sistema** (2026-12-11) —
/// no Windows claro a Janela escura aparecia "fora de lugar".
const THEME_CSS_LIGHT: &str = r#"
window.root, window.dialog-root {
  background:
    radial-gradient(circle at 50% -10%, alpha(#d8942f, 0.14), transparent 45%),
    linear-gradient(155deg, #fdf9ef, #f4ecdc);
  color: #2a2110;
}
.panel {
  margin: 0 0 14px;
  padding: 16px 18px;
  border: 1px solid alpha(#a9762a, 0.30);
  border-radius: 16px;
  background:
    linear-gradient(145deg, alpha(#fffdf7, 0.90), alpha(#f6eeda, 0.94));
}
.panel-title { font-size: 17px; font-weight: 700; color: #241a06; }
.panel-hint  { font-size: 12px; color: #6a5c3f; }
.subtitle    { font-size: 11px; color: #6a5c3f; }
.status      { font-size: 13px; color: #6a5c3f; }
.status-ok   { color: #8a5a06; }
.status-warn { color: #a4600a; }
.status-err  { color: #a3322a; }
.chip {
  font-family: monospace; font-size: 11px; color: #4a3a18;
  padding: 1px 6px; border: 1px solid alpha(#a9762a, 0.30);
  border-radius: 5px; background: alpha(#a9762a, 0.08);
}
button {
  min-height: 40px; padding: 0 14px; border-radius: 10px;
  border: 1px solid alpha(#a9762a, 0.45);
  background: alpha(#fffaf0, 0.95); color: #2a2110;
  font-weight: 700; font-size: 12px;
}
button:hover { border-color: #b8873a; }
button.primary {
  border-color: #c08a1e;
  background: linear-gradient(180deg, #e8b94e, #cf9524);
  color: #241b06;
}
button.lime {
  border-color: alpha(#a9762a, 0.50);
  background: alpha(#f0c674, 0.28);
  color: #4a3208;
}
entry {
  min-height: 38px; padding: 0 12px; border-radius: 10px;
  border: 1px solid alpha(#a9762a, 0.45);
  background: alpha(#fffdf6, 0.95); color: #2a2110;
}
entry:focus-within { border-color: #b8873a; }
combobox button { min-height: 36px; }
checkbutton { color: #4a3a18; font-size: 12px; }
textview { background: alpha(#fffdf6, 0.88); color: #3a2d12; font-family: monospace; font-size: 12px; }
textview text { background: transparent; color: #3a2d12; }
scrolledwindow { border: 1px solid alpha(#a9762a, 0.30); border-radius: 10px; background: alpha(#fffdf6, 0.88); }
/* Decoração (minimizar/maximizar/fechar): tamanho natural, não 40px. */
windowcontrols button, .titlebutton {
  min-height: 0; min-width: 0; padding: 3px 6px; margin: 3px 2px;
  border-radius: 6px; border: 1px solid transparent; background: transparent;
  font-weight: 400;
}
windowcontrols button:hover, .titlebutton:hover { border-color: alpha(#a9762a, 0.45); background: alpha(#f0c674, 0.25); }
"#;

/// O sistema prefere escuro? True quando não der para saber (nosso tema
/// histórico é o escuro — melhor o padrão conhecido que uma telabranca
/// inesperada).
///
/// - Linux: pergunta ao próprio GTK (`gtk-application-prefer-dark-theme`),
///   que já reflete o portal do Wayland/`color-scheme`;
/// - Windows: lê `AppsUseLightTheme` do registro (1 = claro, 0/ausente = escuro).
#[cfg(unix)]
fn prefers_dark() -> bool {
    if let Some(s) = gtk4::Settings::default() {
        return s.property::<bool>("gtk-application-prefer-dark-theme");
    }
    true
}

#[cfg(windows)]
fn prefers_dark() -> bool {
    use windows_sys::Win32::Foundation::WIN32_ERROR;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    unsafe {
        let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
            .encode_utf16()
            .collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        // ERROR_SUCCESS = 0
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        ) != 0
        {
            return true;
        }
        let name: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
        let mut data: u32 = 1;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            hkey,
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut u8,
            &mut size,
        );
        RegCloseKey(hkey);
        let _ = std::mem::size_of::<WIN32_ERROR>();
        if rc != 0 {
            return true; // chave ausente: assume escuro
        }
        data == 0 // 0 = escuro
    }
}

fn apply_theme() {
    let dark = prefers_dark();
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(if dark { THEME_CSS_DARK } else { THEME_CSS_LIGHT });
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Instala o ícone do app (assets/xemonitor.ico → hicolor png) e registra
/// o nome para a janela/desktop/bandeja. No Wayland (KDE) a barra de
/// tarefas/título casa o **app_id** da janela com um .desktop de mesmo
/// nome — instalamos o alias `io.github.isaacangello.XeMonitor.desktop`.
fn install_app_icon() {
    // Base dos ícones: Linux mantém ~/.local/share/icons (histórico, intacto);
    // Windows usa a pasta central do app (%APPDATA%\xemonitor\icons) — HOME não
    // existe lá e o fallback "." sujava o cwd do usuário.
    let base = if cfg!(unix) {
        std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
            .join(".local/share/icons")
    } else {
        xemonitor_core::paths::config_dir().join("icons")
    };
    let app = "xemonitor";
    let dir = base.join("hicolor/256x256/apps");
    let png = dir.join(format!("{app}.png"));
    if !(std::fs::create_dir_all(&dir).is_ok() && png.exists()) {
        match gtk4::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(ICON_BYTES)) {
            Ok(pb) => {
                let _ = pb.savev(png.to_str().unwrap_or(""), "png", &[]);
            }
            Err(e) => eprintln!("[warn] icon decode: {e}"),
        }
    }
    // `index.theme` é o que faz o GTK reconhecer `hicolor` como um tema. Nas
    // distros Linux ele já existe (e é do sistema); no Windows/%APPDATA% ele
    // não existe e sem ele o lookup por nome "xemonitor" falha — a janela
    // fica com o ícone padrão do GTK (sintoma real 2026-12-11).
    let index = base.join("hicolor/index.theme");
    if !index.exists() {
        let _ = std::fs::create_dir_all(base.join("hicolor"));
        let _ = std::fs::write(
            &index,
            "[Icon Theme]\nName=hicolor\nComment=XeMonitor icons\nDirectories=256x256/apps\n",
        );
    }
    // Alias .desktop pelo app_id (taskbar/título no Wayland) — só faz sentido
    // em desktop Linux; no Windows não existe menu de aplicativos.
    #[cfg(unix)]
    {
        let apps_dir = base.join("../applications");
        if std::fs::create_dir_all(&apps_dir).is_ok() {
            let alias = apps_dir.join("io.github.isaacangello.XeMonitor.desktop");
            if !alias.exists() {
                let _ = std::fs::write(
                    &alias,
                    "[Desktop Entry]\nType=Application\nName=XeMonitor\nIcon=xemonitor\nExec=xemonitor-gui\n",
                );
            }
        }
    }
    let icons = gtk4::IconTheme::default();
    icons.add_search_path(&base);
}

// ---------------------------------------------------------------- i18n
//
// pt_br e us são embutidos; QUALQUER outro idioma: crie
// ~/.config/xemonitor/langs/<id>.ini com `# name: <Nome>` + key = value
// (as chaves seguem os pares abaixo; faltantes caem no fallback).

type Table = &'static [(&'static str, &'static str)];

const PT_BR: Table = &[
    ("subtitle", "LEITOR SERIAL COMO TECLADO"),
    ("panel_bridge", "Bridge"),
    ("panel_history", "Histórico"),
    ("panel_actions", "Ações"),
    ("bridge_checking", "Bridge: verificando..."),
    ("bridge_direct", "Bridge: rodando (direto via WSL · HTTP {h})"),
    ("bridge_running", "Bridge: rodando (TCP {t} + HTTP {h})"),
    ("bridge_partial", "Bridge: parcial (TCP aberto, HTTP falhou)"),
    ("bridge_stopped", "Bridge: PARADO"),
    ("client_running", "Cliente: rodando ({c})"),
    ("client_stopped", "Cliente: parado (reiniciando com backoff...)"),
    ("client_started", "Cliente iniciado manualmente"),
    ("btn_start_client", "Iniciar cliente"),
    ("btn_open_backup", "Abrir backup"),
    ("btn_repair", "Reparar (LKG)"),
    ("btn_factory", "Restaurar fábrica"),
    ("btn_readers", "Leitores…"),
    ("repair_lkg", "Reparo: restaurando LKG..."),
    ("repair_factory", "Reparo: restaurando FÁBRICA (golden)..."),
    ("repair_ok", "[OK] Reparo completo (bridge validado, cliente religando)"),
    ("repair_fail", "[ERRO] Reparo falhou (ver console.log)"),
    ("apply_ok", "[OK] Configuração aplicada e validada"),
    ("apply_fail", "[ERRO] Falha ao aplicar (conf mantida; ver console.log)"),
    ("restarting_client", "Reiniciando cliente com nova config..."),
    ("client_restarted", "[OK] Cliente reiniciado"),
    ("sse_reconnecting", "SSE: reconectando em 2s..."),
    ("readers_title", "XeMonitor — Leitores e Conexão"),
    ("readers_conn_mode", "Modo de conexão:"),
    ("readers_mode_usb", "USB Serial (CH340 / WSL)"),
    ("readers_mode_native", "Serial Nativa (porta COM)"),
    ("readers_mode_usb_desc", "Requer WSL2 + usbipd-win (instalados automaticamente pelo MSI)"),
    ("readers_mode_native_desc", "Porta COM física no computador (sem WSL)"),
    ("readers_preset", "Preset:"),
    ("readers_name", "Nome:"),
    ("readers_device", "Device:"),
    ("readers_baud", "Baud:"),
    ("readers_dtr", "DTR/RTS obrigatórios (Honeywell serial)"),
    ("readers_enter", "Enviar Enter após o código"),
    ("readers_tcp", "TCP do bridge:"),
    ("readers_http", "HTTP/SSE (histórico):"),
    ("readers_insert", "Inserir preset"),
    ("readers_save", "Salvar"),
    ("readers_apply", "Aplicar nova configuração"),
    ("readers_apply_conn", "Aplicar conexão"),
    ("readers_ports", "Aplicar portas"),
    ("readers_restore", "Restaurar padrões"),
    ("readers_file", "Arquivo: {p} (editável direto; dono: GUI)"),
    ("readers_new_label", "Leitor {n}"),
    ("lang_title", "Idioma"),
    ("lang_apply", "Aplicar idioma (reinicia a GUI)"),
    ("tray_show", "Mostrar janela"),
    ("tray_quit", "Sair"),
    ("btn_copy", "Copiar códigos"),
    ("btn_export", "Exportar…"),
    ("btn_clear", "Zerar scans"),
    ("picker_title", "Exportar — escolha os arquivos"),
    ("picker_hint", "Marque os períodos; arquivos .1, .2… são os gerados pelo Zerar."),
    ("picker_all", "Todos"),
    ("picker_none", "Nenhum"),
    ("picker_ok", "Exportar"),
    ("picker_cancel", "Cancelar"),
    ("picker_seg_atual", "atual"),
    ("copy_ok", "{n} código(s) copiado(s) (sem timestamp)."),
    ("copy_empty", "Nada para copiar: nenhum scan hoje."),
    ("export_empty", "Nenhum arquivo selecionado."),
    ("copy_fail", "Falha ao copiar para a área de transferência."),
    ("export_ok", "Exportado: {p} ({n} código(s), sem timestamp)."),
    ("export_fail", "Falha ao exportar: {e}"),
    ("clear_confirm_title", "Zerar scans"),
    ("clear_confirm_text", "O arquivo de hoje será arquivado como {a} e um novo arquivo vazio será iniciado. Nada é perdido. Continuar?"),
    ("clear_ok", "Scans zerados; arquivo anterior salvo como {a}."),
    ("clear_fail", "Falha ao zerar scans: {e}"),
    ("version_note", "v{v} · conf: entrypoint (só leitura) · {c}"),
];

const US: Table = &[
    ("subtitle", "SERIAL SCANNER AS KEYBOARD"),
    ("panel_bridge", "Bridge"),
    ("panel_history", "History"),
    ("panel_actions", "Actions"),
    ("bridge_checking", "Bridge: checking..."),
    ("bridge_direct", "Bridge: running (direct via WSL · HTTP {h})"),
    ("bridge_running", "Bridge: running (TCP {t} + HTTP {h})"),
    ("bridge_partial", "Bridge: partial (TCP up, HTTP failed)"),
    ("bridge_stopped", "Bridge: STOPPED"),
    ("client_running", "Client: running ({c})"),
    ("client_stopped", "Client: stopped (restarting with backoff...)"),
    ("client_started", "Client started manually"),
    ("btn_start_client", "Start client"),
    ("btn_open_backup", "Open backup"),
    ("btn_repair", "Repair (LKG)"),
    ("btn_factory", "Factory reset"),
    ("btn_readers", "Readers…"),
    ("repair_lkg", "Repair: restoring LKG..."),
    ("repair_factory", "Repair: restoring FACTORY (golden)..."),
    ("repair_ok", "[OK] Repair complete (bridge validated, client restarting)"),
    ("repair_fail", "[ERROR] Repair failed (see console.log)"),
    ("apply_ok", "[OK] Configuration applied and validated"),
    ("apply_fail", "[ERROR] Apply failed (config kept; see console.log)"),
    ("restarting_client", "Restarting client with new config..."),
    ("client_restarted", "[OK] Client restarted"),
    ("sse_reconnecting", "SSE: reconnecting in 2s..."),
    ("readers_title", "XeMonitor — Readers & Connection"),
    ("readers_conn_mode", "Connection Mode:"),
    ("readers_mode_usb", "USB Serial (CH340 / WSL)"),
    ("readers_mode_native", "Native Serial (COM Port)"),
    ("readers_mode_usb_desc", "Requires WSL2 + usbipd-win (installed automatically by MSI)"),
    ("readers_mode_native_desc", "Physical COM port on computer (no WSL)"),
    ("readers_preset", "Preset:"),
    ("readers_name", "Name:"),
    ("readers_device", "Device:"),
    ("readers_baud", "Baud:"),
    ("readers_dtr", "DTR/RTS required (Honeywell serial)"),
    ("readers_enter", "Send Enter after the code"),
    ("readers_tcp", "Bridge TCP:"),
    ("readers_http", "HTTP/SSE (history):"),
    ("readers_insert", "Insert preset"),
    ("readers_save", "Save"),
    ("readers_apply", "Apply new configuration"),
    ("readers_apply_conn", "Apply connection"),
    ("readers_ports", "Apply ports"),
    ("readers_restore", "Restore defaults"),
    ("readers_file", "File: {p} (direct-editable; owned by the GUI)"),
    ("readers_new_label", "Reader {n}"),
    ("lang_title", "Language"),
    ("lang_apply", "Apply language (restarts the GUI)"),
    ("tray_show", "Show window"),
    ("tray_quit", "Quit"),
    ("btn_copy", "Copy codes"),
    ("btn_export", "Export…"),
    ("btn_clear", "Clear scans"),
    ("picker_title", "Export — choose files"),
    ("picker_hint", "Check the periods; .1, .2… files are the ones created by Clear scans."),
    ("picker_all", "All"),
    ("picker_none", "None"),
    ("picker_ok", "Export"),
    ("picker_cancel", "Cancel"),
    ("picker_seg_atual", "current"),
    ("copy_ok", "{n} code(s) copied (no timestamp)."),
    ("copy_empty", "Nothing to copy: no scans today."),
    ("export_empty", "No file selected."),
    ("copy_fail", "Failed to copy to the clipboard."),
    ("export_ok", "Exported: {p} ({n} code(s), no timestamp)."),
    ("export_fail", "Export failed: {e}"),
    ("clear_confirm_title", "Clear scans"),
    ("clear_confirm_text", "Today's file will be archived as {a} and a new empty file will start. Nothing is lost. Continue?"),
    ("clear_ok", "Scans cleared; previous file saved as {a}."),
    ("clear_fail", "Failed to clear scans: {e}"),
    ("version_note", "v{v} · config: entrypoint (read-only) · {c}"),
];

pub struct I18n {
    map: std::collections::HashMap<String, String>,
}

impl I18n {
    pub fn get(&self, k: &str) -> String {
        self.map.get(k).cloned().unwrap_or_default()
    }
}

fn langs_dir() -> std::path::PathBuf {
    xemonitor_core::paths::config_dir().join("langs")
}

/// Idiomas disponíveis: (id, nome de exibição). Embutidos + langs/*.ini
/// (nome lido do comentário `# name: <Nome>`; default: o nome do arquivo).
fn available_langs() -> Vec<(String, String)> {
    let mut out = vec![
        ("pt_br".to_string(), "Português (Brasil)".to_string()),
        ("us".to_string(), "English".to_string()),
    ];
    let Ok(rd) = std::fs::read_dir(langs_dir()) else { return out };
    let mut extra: Vec<(String, String)> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".ini") else { continue };
        let mut display = id.to_string();
        if let Ok(raw) = std::fs::read_to_string(e.path()) {
            for line in raw.lines() {
                let line = line.trim();
                if let Some(n) = line.strip_prefix("# name:") {
                    display = n.trim().to_string();
                    break;
                }
            }
        }
        extra.push((id.to_string(), display));
    }
    extra.sort();
    out.extend(extra);
    out
}

fn build_i18n(lang: &str) -> I18n {
    let base: Table = if lang.starts_with("us") || lang.starts_with("en") {
        US
    } else {
        PT_BR
    };
    let mut map: std::collections::HashMap<String, String> =
        base.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    // overlay: langs/<lang>.ini (chave faltante → fallback embutido)
    let f = langs_dir().join(format!("{lang}.ini"));
    if let Ok(raw) = std::fs::read_to_string(f) {
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    I18n { map }
}

// ---------------------------------------------------------------- conf

struct Conf {
    tcp_host: String,
    tcp_port: u16,
    http_port: u16,
    client_path: String,
    auto_start: bool,
    serial_device: String,
    baud: String,
    reader: String,
    lang: String,
    // Transporte do cliente (Windows): "tcp" (legado, bridge daemon na
    // distro) ou "direct" (pipe `wsl.exe -d Alpine -- bridge --stdio
    // --http` -> `xemonitor --stdin`; a sessão wsl viva ancora a VM —
    // KNOWN_ISSUES #42). Default: direct no Windows, tcp no Linux
    // (sistema de bridge systemd do host, intocado). Explícito na conf
    // (`transport=`) sempre vence.
    transport: String,
    wsl_distro: String,
    bridge_path: String,
    wsl_user: String,
    // Modo do servidor/bridge: "wsl" (bridge via pipe WSL) ou "direct" (cliente direto na serial nativa COMx)
    server_mode: String,
    // Porta: "auto" (modo wsl) ou "COM1", "COM2", etc. (modo direct)
    port: String,
}

/// client_path padrão quando a conf não define: no Windows, o
/// `xemonitor.exe` ao lado da GUI (instalação MSI); no Linux, o histórico.
fn default_client_path() -> String {
    #[cfg(windows)]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.join("xemonitor.exe").display().to_string();
            }
        }
    }
    "/usr/local/bin/xemonitor".into()
}

fn read_conf() -> Conf {
    let dir = xemonitor_core::paths::config_dir();
    let raw = std::fs::read_to_string(dir.join("xemonitor-gui.conf")).unwrap_or_default();
    let mut c = Conf {
        tcp_host: "127.0.0.1".into(),
        tcp_port: 9000,
        http_port: 9001,
        client_path: default_client_path(),
        auto_start: true,
        serial_device: "/dev/ttyUSB0".into(),
        baud: "115200".into(),
        // Sem `lang=` na conf: detecta do locale (pt* → pt_br; resto → us).
        reader: String::new(),
        lang: xemonitor_core::lang::detect().to_string(),
        transport: if cfg!(windows) { "direct".into() } else { "tcp".into() },
        wsl_distro: "Alpine".into(),
        bridge_path: "/usr/local/bin/xemonitor-bridge".into(),
        wsl_user: "root".into(),
        server_mode: if cfg!(windows) { "wsl".into() } else { "tcp".into() },
        port: if cfg!(windows) { "auto".into() } else { "9000".into() },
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
            "lang" => c.lang = v,
            "transport" => c.transport = v,
            "wsl_distro" => c.wsl_distro = v,
            "bridge_path" => c.bridge_path = v,
            "wsl_user" => c.wsl_user = v,
            "server_mode" => c.server_mode = v,
            "port" => c.port = v,
            _ => {} // chaves desconhecidas são ignoradas (nunca descartadas: GUI não reescreve)
        }
    }
    c
}

// ---------------------------------------------------------------- presets

/// Preset de leitor (seção do readers.conf — arquivo dono da GUI).
/// Contém TODA a configuração necessária para um leitor funcionar,
/// incluindo modo de conexão (USB/WSL vs Serial Nativa).
#[derive(Clone)]
struct Preset {
    id: String,
    label: String,
    // Conexão
    server_mode: String,  // "wsl" (USB/CH340) ou "direct" (Serial Nativa)
    port: String,         // "auto" (wsl) ou "COM1", "COM2", etc. (direct)
    // Serial
    serial_device: String, // "/dev/ttyUSB0" ou "COM1"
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
            server_mode: if conf.server_mode == "direct" && conf.port.starts_with("COM") {
                "direct"
            } else {
                "wsl"
            }.into(),
            port: if conf.server_mode == "direct" && conf.port.starts_with("COM") {
                conf.port.clone()
            } else {
                "auto".into()
            },
            serial_device: conf.serial_device.clone(),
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
                server_mode: "wsl".into(),
                port: "auto".into(),
                serial_device: String::new(),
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
                "server_mode" => cur.server_mode = v.to_string(),
                "port" => cur.port = v.to_string(),
                "device" => cur.serial_device = v.to_string(),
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
            "\n[{p}]\nlabel = {l}\nserver_mode = {sm}\nport = {pt}\ndevice = {d}\nbaud = {b}\ndata_bits = 8\nparity = none\nstop_bits = 1\nflow = none\ndtr_rts = {dr}\nenter = {en}\n",
            p = p.id,
            l = p.label,
            sm = p.server_mode,
            pt = p.port,
            d = p.serial_device,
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

// ---------------------------------------------------------------- scans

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

// ------------------------------------------------------- copiar / exportar / zerar

/// Caminho do arquivo de um (data, segmento) — segmento "atual" ou o índice
/// do arquivado (`"1"`, `"2"`…).
fn scans_file_path(date: &str, segment: &str) -> std::path::PathBuf {
    scans_file_path_in(&xemonitor_core::paths::config_dir(), date, segment)
}

fn scans_file_path_in(dir: &std::path::Path, date: &str, segment: &str) -> std::path::PathBuf {
    let name = if segment == "atual" {
        format!("{}{}.log", xemonitor_core::paths::SCANS_LOG_PREFIX, date)
    } else {
        xemonitor_core::paths::scans_archive_name(date, segment.parse().unwrap_or(0))
    };
    dir.join(name)
}

/// Códigos (sem timestamp) de um arquivo de scans; vazio se não existe.
fn scan_codes_from_file(path: &std::path::Path) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => xemonitor_core::paths::scan_codes_from_text(&text),
        Err(_) => Vec::new(),
    }
}

/// Quantidade de códigos de um arquivo (rótulos do seletor).
fn scan_count(path: &std::path::Path) -> usize {
    scan_codes_from_file(path).len()
}

/// Copia os códigos para a área de transferência — um por linha, sem timestamp.
fn copy_codes_to_clipboard(codes: &[String]) -> Result<(), String> {
    let display =
        gtk4::gdk::Display::default().ok_or_else(|| "display GDK indisponível".to_string())?;
    display.clipboard().set_text(&codes.join("\n"));
    Ok(())
}

/// Arquiva o arquivo do dia como `xemonitor-scans-<data>.N.log` e inicia um
/// novo vazio. `None` = não havia scans para arquivar (nada é perdido).
fn archive_and_reset_scans(date: &str) -> Result<Option<String>, String> {
    archive_and_reset_scans_in(&xemonitor_core::paths::config_dir(), date)
}

fn archive_and_reset_scans_in(
    dir: &std::path::Path,
    date: &str,
) -> Result<Option<String>, String> {
    let current = scans_file_path_in(dir, date, "atual");
    if scan_count(&current) > 0 {
        let n = xemonitor_core::paths::next_archive_index(dir, date);
        let archive_name = xemonitor_core::paths::scans_archive_name(date, n);
        std::fs::rename(&current, dir.join(&archive_name)).map_err(|e| e.to_string())?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current)
            .map_err(|e| e.to_string())?;
        Ok(Some(archive_name))
    } else {
        // Sem scans: só garante que o arquivo existe.
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current)
            .map_err(|e| e.to_string())?;
        Ok(None)
    }
}

/// Junta os códigos dos arquivos selecionados. Com mais de um dia, cada
/// linha leva a data (`2026-12-08 123`) — senão a ordem ficaria ambígua.
fn collect_codes(files: &[(String, String)]) -> Vec<String> {
    collect_codes_in(&xemonitor_core::paths::config_dir(), files)
}

fn collect_codes_in(dir: &std::path::Path, files: &[(String, String)]) -> Vec<String> {
    let multi_day: std::collections::HashSet<&str> =
        files.iter().map(|(d, _)| d.as_str()).collect();
    let mut out = Vec::new();
    for (date, seg) in files {
        for code in scan_codes_from_file(&scans_file_path_in(dir, date, seg)) {
            if multi_day.len() > 1 {
                out.push(format!("{date} {code}"));
            } else {
                out.push(code);
            }
        }
    }
    out
}

/// Diálogo de confirmação simples (MessageDialog, GTK 4.0 — compatível com o CI).
fn confirm_scans_clear(
    window: &ApplicationWindow,
    t: &std::sync::Arc<I18n>,
    tx: &std::sync::mpsc::Sender<Msg>,
    archive_hint: &str,
) {
    let text = t.get("clear_confirm_text").replace("{a}", archive_hint);
    let dlg = gtk4::MessageDialog::builder()
        .transient_for(window)
        .modal(true)
        .text(t.get("clear_confirm_title"))
        .secondary_text(text)
        .buttons(gtk4::ButtonsType::OkCancel)
        .build();
    let tx_c = tx.clone();
    dlg.connect_response(move |dlg, resp| {
        if resp == gtk4::ResponseType::Ok {
            let _ = tx_c.send(Msg::ClearNow);
        }
        dlg.close();
    });
    dlg.show();
}

/// Seletor de arquivos (checkbox por período) antes do diálogo de salvamento.
fn open_export_picker(
    window: &ApplicationWindow,
    t: &std::sync::Arc<I18n>,
    tx: &std::sync::mpsc::Sender<Msg>,
) {
    let today = xemonitor_core::timefmt::today_date();
    let files = xemonitor_core::paths::list_scans_files(&xemonitor_core::paths::config_dir());

    let picker = gtk4::Window::builder()
        .title(t.get("picker_title"))
        .transient_for(window)
        .modal(true)
        .default_width(460)
        .default_height(420)
        .build();

    let vbox = Box::new(Orientation::Vertical, 8);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);
    vbox.add_css_class("root");

    let hint = Label::new(Some(&t.get("picker_hint")));
    hint.add_css_class("panel-hint");
    hint.set_wrap(true);
    vbox.append(&hint);

    let list = Box::new(Orientation::Vertical, 4);
    let mut checks: Vec<(CheckButton, String, String)> = Vec::new();
    if files.is_empty() {
        list.append(&Label::new(Some(&t.get("copy_empty"))));
    }
    for (date, seg) in &files {
        let path = scans_file_path(date, seg);
        let n = scan_count(&path);
        let seg_label = if seg == "atual" {
            t.get("picker_seg_atual")
        } else {
            format!("#{seg}")
        };
        let label = format!("{}  ·  {}  ·  {} código(s)", date, seg_label, n);
        let cb = CheckButton::with_label(&label);
        cb.set_active(date == &today && seg == "atual");
        list.append(&cb);
        checks.push((cb, date.clone(), seg.clone()));
    }
    let scroll = ScrolledWindow::builder().child(&list).vexpand(true).build();
    vbox.append(&scroll);

    let row = Box::new(Orientation::Horizontal, 8);
    let b_all = Button::with_label(&t.get("picker_all"));
    let b_none = Button::with_label(&t.get("picker_none"));
    let b_ok = Button::with_label(&t.get("picker_ok"));
    b_ok.add_css_class("primary");
    let b_cancel = Button::with_label(&t.get("picker_cancel"));
    row.append(&b_all);
    row.append(&b_none);
    row.append(&b_ok);
    row.append(&b_cancel);
    vbox.append(&row);

    picker.set_child(Some(&vbox));

    {
        let checks = checks.clone();
        b_all.connect_clicked(move |_| {
            for (cb, _, _) in &checks {
                cb.set_active(true);
            }
        });
    }
    {
        let checks = checks.clone();
        b_none.connect_clicked(move |_| {
            for (cb, _, _) in &checks {
                cb.set_active(false);
            }
        });
    }
    {
        let picker_c = picker.clone();
        b_cancel.connect_clicked(move |_| picker_c.close());
    }
    {
        let checks = checks.clone();
        let t_c = std::sync::Arc::clone(t);
        let tx_c = tx.clone();
        let win_c = window.clone();
        b_ok.connect_clicked(move |_| {
            let selected: Vec<(String, String)> = checks
                .iter()
                .filter(|(cb, _, _)| cb.is_active())
                .map(|(_, d, s)| (d.clone(), s.clone()))
                .collect();
            if selected.is_empty() {
                let _ = tx_c.send(Msg::Status(t_c.get("export_empty"), true));
                return;
            }
            open_save_dialog(&win_c, &t_c, &tx_c, selected);
        });
    }

    picker.present();
}

/// Diálogo nativo de salvamento — grava os códigos selecionados (sem timestamp).
fn open_save_dialog(
    window: &ApplicationWindow,
    t: &std::sync::Arc<I18n>,
    tx: &std::sync::mpsc::Sender<Msg>,
    files: Vec<(String, String)>,
) {
    let chooser = gtk4::FileChooserNative::builder()
        .title(t.get("picker_title"))
        .transient_for(window)
        .modal(true)
        .action(gtk4::FileChooserAction::Save)
        .accept_label(t.get("picker_ok"))
        .cancel_label(t.get("picker_cancel"))
        .build();
    let default_date = files
        .iter()
        .map(|(d, _)| d.as_str())
        .max()
        .unwrap_or("")
        .to_string();
    chooser.set_current_name(&format!("xemonitor-{}.txt", default_date));

    let t_c = std::sync::Arc::clone(t);
    let tx_c = tx.clone();
    chooser.connect_response(move |chooser, resp| {
        if resp != gtk4::ResponseType::Accept {
            return;
        }
        let Some(file) = chooser.file() else { return };
        let Some(path) = file.path() else { return };
        let codes = collect_codes(&files);
        match std::fs::write(&path, codes.join("\n") + "\n") {
            Ok(()) => {
                let msg = t_c
                    .get("export_ok")
                    .replace("{p}", &path.display().to_string())
                    .replace("{n}", &codes.len().to_string());
                let _ = tx_c.send(Msg::Status(msg, true));
            }
            Err(e) => {
                let msg = t_c.get("export_fail").replace("{e}", &e.to_string());
                let _ = tx_c.send(Msg::Status(msg, false));
            }
        }
    });
    chooser.show();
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

// ---------------------------------------------------------------- bridge/cliente

/// GET /health na porta HTTP (9001) — vale nos dois transportes: no TCP o
/// daemon a serve junto; no direto, o bridge do pipe a serve da mesma fonte.
fn http_health_ok(conf: &Conf) -> bool {
    match std::net::TcpStream::connect((conf.tcp_host.as_str(), conf.http_port)) {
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
    }
}

fn bridge_status_str(conf: &Conf, t: &I18n) -> String {
    if conf.transport == "direct" {
        // Sem listener TCP 9000 neste modo: o sinal de vida é o /health do
        // bridge --stdio --http (a sessão wsl do pipe o mantém de pé).
        return if http_health_ok(conf) {
            t.get("bridge_direct")
                .replace("{h}", &conf.http_port.to_string())
        } else {
            t.get("bridge_stopped").into()
        };
    }
    // /health vai para a porta HTTP (9001); a TCP (9000) é cru e não fala HTTP.
    let tcp_ok = std::net::TcpStream::connect((conf.tcp_host.as_str(), conf.tcp_port)).is_ok();
    let http_ok = http_health_ok(conf);
    match (tcp_ok, http_ok) {
        (true, true) => t
            .get("bridge_running")
            .replace("{t}", &conf.tcp_port.to_string())
            .replace("{h}", &conf.http_port.to_string()),
        (true, false) => t.get("bridge_partial").into(),
        (false, _) => t.get("bridge_stopped").into(),
    }
}

// ---------------------------------------------------------------- spawn sem terminal
//
// A GUI roda como subsystem "windows" (sem console). Todo filho CONSOLE
// lançado sem CREATE_NO_WINDOW ganha uma janela de terminal nova —
// invisível/em branco com stdout null, e uma a cada respawn (sintoma real
// 2026-12-11: terminais em branco abrindo na tela). `hidden_command` é o
// ÚNICO caminho de spawn da GUI: no Windows aplica CREATE_NO_WINDOW; nos
// demais SOs é um no-op puro (Linux idêntico ao comportamento anterior).

#[allow(unused_mut)] // `mut` só é necessário no cfg(windows) (creation_flags)
fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// PIDs dos filhos lançados por ESTA instância da GUI: permite ao
/// "iniciar cliente" encerrar exatamente o par anterior (cliente + wsl.exe
/// do pipe) sem derrubar sessões wsl alheias, e à saída da GUI não deixar
/// órfãos segurando a VM/serial (o bridge do pipe ocioso não toma EPIPE —
/// quem o apaga é o watchdog de stdout dele, reforçado por este kill).
static SPAWNED_PIDS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

fn track_pids(pids: &[u32]) {
    if let Ok(mut g) = SPAWNED_PIDS.lock() {
        g.extend_from_slice(pids);
    }
    persist_spawned_pids();
}

fn untrack_pids(pids: &[u32]) {
    if let Ok(mut g) = SPAWNED_PIDS.lock() {
        g.retain(|p| !pids.contains(p));
    }
    persist_spawned_pids();
}

/// Pidfile do par (cliente + wsl.exe do pipe) na pasta de config: se a GUI
/// morrer à força (taskkill/queda), os filhos ficam órfãos — o bridge do
/// pipe ocioso não percebe (o stdout dele na VM continua aberto) e segura
/// VM+serial. A próxima GUI lê o arquivo e colhe exatamente esses PIDs.
fn pipe_pids_path() -> std::path::PathBuf {
    xemonitor_core::paths::config_dir().join("xemonitor-pipe.pids")
}

fn persist_spawned_pids() {
    let mine: Vec<u32> = SPAWNED_PIDS
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let path = pipe_pids_path();
    if mine.is_empty() {
        let _ = std::fs::remove_file(&path);
    } else {
        let text = mine
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(&path, text);
    }
}

#[cfg(windows)]
fn image_name_for_pid(pid: u32) -> Option<String> {
    let out = hidden_command("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .next()
        .map(|l| l.trim_matches('"').split(',').next().unwrap_or("").to_lowercase())
}

/// Colhe os PIDs do pidfile (par de uma GUI anterior morta à força). No
/// Windows o PID pode ter sido reciclado: só encerra se a imagem atual for
/// `wsl.exe`/`xemonitor.exe` (nossos filhos). Sem pidfile: no-op.
fn reap_pidfile_pids() {
    let path = pipe_pids_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    for line in text.lines() {
        let Ok(pid) = line.trim().parse::<u32>() else {
            continue;
        };
        #[cfg(windows)]
        {
            if !matches!(
                image_name_for_pid(pid).as_deref(),
                Some("wsl.exe") | Some("xemonitor.exe")
            ) {
                continue;
            }
            let _ = hidden_command("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        #[cfg(unix)]
        {
            let _ = hidden_command("kill")
                .args(["-9", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

/// Encerra os filhos rastreados (usado no Quit da bandeja e no restart por
/// idioma): sem isto, ao sair a GUI deixaria cliente/wsl.exe órfãos.
fn kill_spawned_pids() {
    let mine: Vec<u32> = SPAWNED_PIDS
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    for pid in &mine {
        #[cfg(windows)]
        {
            let _ = hidden_command("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        #[cfg(unix)]
        {
            let _ = hidden_command("kill")
                .arg(pid.to_string())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    if let Ok(mut g) = SPAWNED_PIDS.lock() {
        g.clear();
    }
    persist_spawned_pids();
}

fn kill_stale_client() {
    // Órfãos de GUI anterior morta à força (pidfile) antes de subir o par novo.
    reap_pidfile_pids();
    #[cfg(unix)]
    {
        let _ = hidden_command("pkill").args(["-9", "-x", "xemonitor"]).status();
    }
    #[cfg(windows)]
    {
        // 1) o par lançado por esta instância (cliente + wsl.exe do pipe);
        // 2) órfãos de GUI anterior via pidfile (reap_pidfile_pids acima,
        // com checagem de imagem) + só o cliente por nome — nunca derrubar
        // todo o wsl.exe do usuário.
        let mine: Vec<u32> = SPAWNED_PIDS
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        for pid in mine {
            let _ = hidden_command("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        let _ = hidden_command("taskkill")
            .args(["/F", "/IM", "xemonitor.exe"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Uma sessão do cliente: no TCP, só o cliente; no direto (Windows), o par
/// cliente `--stdin` + `wsl.exe … bridge --stdio --http`, com a thread de
/// cópia ligando os pipes. Quem derruba um lado derruba o outro
/// (`shutdown`): cliente morto fecha o stdin do pipe-copy → o bridge toma
/// EPIPE e sai limpo; bridge morto fecha o stdout → o cliente vê EOF.
struct ClientSession {
    client: std::process::Child,
    bridge: Option<std::process::Child>,
    pids: Vec<u32>,
}

impl ClientSession {
    fn exited(&mut self) -> bool {
        if matches!(self.client.try_wait(), Ok(Some(_))) {
            return true;
        }
        if let Some(b) = self.bridge.as_mut() {
            if matches!(b.try_wait(), Ok(Some(_))) {
                return true;
            }
        }
        false
    }

    fn shutdown(mut self) {
        let _ = self.client.kill();
        let _ = self.client.wait();
        if let Some(mut b) = self.bridge.take() {
            // Graça curta: com o cliente morto, o bridge tende a sair sozinho
            // no próximo frame (EPIPE). Sem frames, forçamos o wsl.exe.
            for _ in 0..10 {
                if matches!(b.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let _ = b.kill();
            let _ = b.wait();
        }
        untrack_pids(&self.pids);
    }
}

/// Bridge direto (SÓ Windows): `wsl.exe -d <distro> -u root -- <bridge>
/// --stdio --http --http-port <p> --device <d> --baud <b>`. A sessão wsl
/// viva é o anchor da VM (KNOWN_ISSUES #42) — nenhum holder extra, nenhuma
/// porta TCP: frames vão pelo stdout do pipe, o HTTP/SSE sai da MESMA
/// leitura serial publicada no SharedState do bridge.
#[cfg(windows)]
fn spawn_direct_client(conf: &Conf) -> Option<ClientSession> {
    // Bridge orfao de uma GUI anterior morta a forca: o wsl.exe do Windows
    // pode ja ter sumido (reap do pidfile sem alvo) com a sessao da VM e o
    // bridge vivos — dois leitores na serial dividem os bytes dos scans.
    // Antes de subir o nosso, derruba qualquer xemonitor-bridge residual
    // da distro (sessao curta propria; nao toca em outras distros).
    // pkill direto (argv limpo): `sh -c 'kill -9 $(pidof ...)'` se perde
    // no parsing de argumentos do wsl.exe e nao mata ninguem (bug visto em
    // teste). O padrao "xemonitor" casa o comm truncado (15 chars:
    // "xemonitor-bridg") no regex do pkill/busybox.
    let _ = hidden_command("wsl.exe")
        .args([
            "-d",
            &conf.wsl_distro,
            "-u",
            &conf.wsl_user,
            "--",
            "pkill",
            "-9",
            "xemonitor",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    std::thread::sleep(std::time::Duration::from_millis(300));
    // Boot a frio: a tarefa USB aquece a Alpine e anexa o CH340 em paralelo
    // ao logon, mas o bridge nao pode subir antes de a serial existir —
    // bridge iniciado sem /dev/ttyUSB0 fica deviceless (HTTP no ar,
    // nenhum scan; visto em teste de reboot). Espera so de leitura, ate
    // ~20-40s; se a serial nao aparecer (scanner desligado), segue e o
    // proximo respawn repete a espera.
    for _ in 0..40 {
        let ok = hidden_command("wsl.exe")
            .args([
                "-d",
                &conf.wsl_distro,
                "-u",
                &conf.wsl_user,
                "--",
                "test",
                "-e",
                &conf.serial_device,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let mut bridge = hidden_command("wsl.exe")
        .arg("-d")
        .arg(&conf.wsl_distro)
        .arg("-u")
        .arg(&conf.wsl_user)
        .arg("--")
        .arg(&conf.bridge_path)
        .arg("--stdio")
        .arg("--http")
        .arg("--http-port")
        .arg(conf.http_port.to_string())
        .arg("--device")
        .arg(&conf.serial_device)
        .arg("--baud")
        .arg(&conf.baud)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut bridge_out = bridge.stdout.take()?;
    let client = hidden_command(&conf.client_path)
        .arg("--stdin")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let mut client = match client {
        Ok(c) => c,
        Err(_) => {
            let _ = bridge.kill();
            let _ = bridge.wait();
            return None;
        }
    };
    let mut client_in = match client.stdin.take() {
        Some(s) => s,
        None => {
            let _ = client.kill();
            let _ = bridge.kill();
            return None;
        }
    };
    // Cópia bridge.stdout -> cliente.stdin (a thread morre no EOF de um dos
    // lados e solta o handle do outro, fechando o ciclo limpo).
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match bridge_out.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if client_in.write_all(&buf[..n]).is_err() {
                        break;
                    }
                    let _ = client_in.flush();
                }
            }
        }
    });
    let pids = vec![bridge.id(), client.id()];
    track_pids(&pids);
    Some(ClientSession {
        client,
        bridge: Some(bridge),
        pids,
    })
}

fn spawn_client_session(conf: &Conf) -> Option<ClientSession> {
    kill_stale_client();
    // Windows: três modos possíveis
    #[cfg(windows)]
    {
        // 1. Modo direct via WSL pipe (bridge --stdio --http)
        if conf.server_mode == "wsl" && conf.transport == "direct" {
            return spawn_direct_client(conf);
        }
        // 2. Modo nativo: cliente direto na serial COMx
        if conf.server_mode == "direct" && conf.port.starts_with("COM") {
            return spawn_native_serial_client(conf);
        }
    }
    // 3. Fallback TCP (legacy, Linux ou Windows com transport=tcp)
    let child = hidden_command(&conf.client_path)
        .arg("--tcp")
        .arg(format!("{}:{}", conf.tcp_host, conf.tcp_port))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let pids = vec![child.id()];
    track_pids(&pids);
    Some(ClientSession {
        client: child,
        bridge: None,
        pids,
    })
}

/// Spawna cliente direto na serial nativa (Windows: --port COMx --winapi)
#[cfg(windows)]
fn spawn_native_serial_client(conf: &Conf) -> Option<ClientSession> {
    let child = hidden_command(&conf.client_path)
        .arg("--port")
        .arg(&conf.port)
        .arg("--winapi")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let pids = vec![child.id()];
    track_pids(&pids);
    Some(ClientSession {
        client: child,
        bridge: None,
        pids,
    })
}

// ---------------------------------------------------------------- msg

enum Msg {
    Scan(String, i64),
    Status(String, bool), // (texto, ok=verde / err=vermelho / false=cinza)
    ClientRunning,
    ClientGone,
    RepairDone(String),
    ShowWindow,
    Quit,
    CopyNow,
    ExportNow,
    /// Pedido de zerar (botão/bandeja) — abre a confirmação antes.
    ClearRequested,
    /// Confirmação aceita — executa o arquivamento + zeramento.
    ClearNow,
    /// Reinicia o cliente (após mudança de modo de conexão/porta).
    RestartClient,
}

// ---- bandeja (SNI via ksni; ícone = hicolor/xemonitor instalado no start)
// Unix-only: no Windows a GUI é janela-only (bandeja Win32 = fase 2b).
#[cfg(unix)]
struct TrayMenu {
    tx: std::sync::mpsc::Sender<Msg>,
    show: String,
    copy: String,
    export: String,
    clear: String,
    repair: String,
    quit: String,
}

#[cfg(unix)]
impl ksni::Tray for TrayMenu {
    fn id(&self) -> String {
        "xemonitor".into()
    }
    fn icon_name(&self) -> String {
        "xemonitor".into()
    }
    fn title(&self) -> String {
        "XeMonitor".into()
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let tx_show = self.tx.clone();
        let tx_copy = self.tx.clone();
        let tx_export = self.tx.clone();
        let tx_clear = self.tx.clone();
        let tx_rep = self.tx.clone();
        let tx_quit = self.tx.clone();
        let (show, copy, export, clear, repair, quit) = (
            self.show.clone(),
            self.copy.clone(),
            self.export.clone(),
            self.clear.clone(),
            self.repair.clone(),
            self.quit.clone(),
        );
        vec![
            StandardItem {
                label: show,
                activate: std::boxed::Box::new(move |_t| {
                    let _ = tx_show.send(Msg::ShowWindow);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: copy,
                activate: std::boxed::Box::new(move |_t| {
                    let _ = tx_copy.send(Msg::CopyNow);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: export,
                activate: std::boxed::Box::new(move |_t| {
                    let _ = tx_export.send(Msg::ExportNow);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: clear,
                activate: std::boxed::Box::new(move |_t| {
                    let _ = tx_clear.send(Msg::ClearRequested);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: repair,
                activate: std::boxed::Box::new(move |_t| {
                    let ok = hidden_command("bash")
                        .arg("/usr/local/bin/run_xemonitor.sh")
                        .arg("--repair")
                        .stdout(std::process::Stdio::null())
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false);
                    let _ = tx_rep.send(Msg::Status(
                        if ok {
                            "[OK] Reparo completo (bandeja)".into()
                        } else {
                            "[ERRO] Reparo falhou (bandeja)".into()
                        },
                        ok,
                    ));
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: quit,
                activate: std::boxed::Box::new(move |_t| {
                    let _ = tx_quit.send(Msg::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn main() {
    // Decoração nativa do Windows (barra/botões do sistema) — antes de o GTK
    // inicializar, senão não tem efeito.
    #[cfg(windows)]
    use_native_window_decorations();

    let log_path = xemonitor_core::logx::init();
    eprintln!("[info] log file: {log_path}");
    eprintln!("[info] xemonitor-gui {APP_VERSION} (GTK4)");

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
    apply_theme();
    install_app_icon();

    let conf = Arc::new(read_conf());
    let t = Arc::new(build_i18n(&conf.lang));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("XeMonitor")
        .default_width(600)
        .default_height(640)
        .css_classes(["root"])
        .build();
    // Ícone da janela/barra de tarefas. No Linux o Wayland casa pelo app_id;
    // no Windows (e no X11) SEM isto a janela fica com o ícone padrão do GTK.
    window.set_icon_name(Some("xemonitor"));

    // ---- header (título + subtítulo, estilo Gardendless)
    let header = Box::new(Orientation::Vertical, 0);
    let title = Label::new(Some("XeMonitor"));
    title.add_css_class("panel-title");
    let subtitle = Label::new(Some(&t.get("subtitle")));
    subtitle.add_css_class("subtitle");
    header.append(&title);
    header.append(&subtitle);

    // ---- card Bridge
    let card_bridge = Box::new(Orientation::Vertical, 6);
    card_bridge.add_css_class("panel");
    let b_title = Label::new(Some(&t.get("panel_bridge")));
    b_title.add_css_class("panel-title");
    let status = Label::new(Some(&t.get("bridge_checking")));
    status.add_css_class("status");
    status.set_halign(gtk4::Align::Start);
    let client_lbl = Label::new(Some(&t.get("client_running").replace("{c}", "")));
    client_lbl.add_css_class("status");
    client_lbl.set_halign(gtk4::Align::Start);
    card_bridge.append(&b_title);
    card_bridge.append(&status);
    card_bridge.append(&client_lbl);

    // ---- card Histórico
    let card_hist = Box::new(Orientation::Vertical, 6);
    card_hist.add_css_class("panel");
    let h_title = Label::new(Some(&t.get("panel_history")));
    h_title.add_css_class("panel-title");
    let hist = TextView::new();
    hist.set_editable(false);
    hist.set_monospace(true);
    hist.set_height_request(220);
    let scroll = ScrolledWindow::builder().child(&hist).vexpand(true).build();
    scroll.set_height_request(220);
    card_hist.append(&h_title);
    card_hist.append(&scroll);

    // ---- card Ações
    let card_act = Box::new(Orientation::Vertical, 8);
    card_act.add_css_class("panel");
    let a_title = Label::new(Some(&t.get("panel_actions")));
    a_title.add_css_class("panel-title");
    let btn_row = Box::new(Orientation::Horizontal, 8);
    // Homogêneo: células de largura igual (alinham entre as duas fileiras).
    btn_row.set_homogeneous(true);
    let btn_client = Button::with_label(&t.get("btn_start_client"));
    let btn_backup = Button::with_label(&t.get("btn_open_backup"));
    let btn_copy = Button::with_label(&t.get("btn_copy"));
    let btn_export = Button::with_label(&t.get("btn_export"));
    let btn_clear = Button::with_label(&t.get("btn_clear"));
    let btn_repair = Button::with_label(&t.get("btn_repair"));
    let btn_factory = Button::with_label(&t.get("btn_factory"));
    let btn_readers = Button::with_label(&t.get("btn_readers"));
    btn_repair.add_css_class("lime");
    btn_readers.add_css_class("primary");
    // Fileira 1 — arquivo de scans (uso diário do caixa).
    // Fileira 2 — cliente/reparo (manutenção). Oito botões em uma linha só
    // machucavam numa janela de 600px.
    let btn_row2 = Box::new(Orientation::Horizontal, 8);
    btn_row2.set_homogeneous(true);
    btn_row2.set_margin_top(4);
    btn_row.append(&btn_copy);
    btn_row.append(&btn_export);
    btn_row.append(&btn_clear);
    btn_row.append(&btn_backup);
    btn_row2.append(&btn_client);
    btn_row2.append(&btn_repair);
    btn_row2.append(&btn_factory);
    btn_row2.append(&btn_readers);
    let ver = Label::new(Some(
        &t.get("version_note").replace("{v}", APP_VERSION).replace("{c}", &conf.client_path),
    ));
    ver.add_css_class("panel-hint");
    ver.set_halign(gtk4::Align::Start);
    card_act.append(&a_title);
    card_act.append(&btn_row);
    card_act.append(&btn_row2);
    card_act.append(&ver);

    let vbox = Box::new(Orientation::Vertical, 12);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);
    vbox.append(&header);
    vbox.append(&card_bridge);
    vbox.append(&card_hist);
    vbox.append(&card_act);

    window.set_child(Some(&vbox));
    window.present();

    // Fechar → esconder para a bandeja (o ícone reabre).
    {
        let w = window.clone();
        window.connect_close_request(move |_| {
            w.hide();
            gtk4::glib::Propagation::Stop
        });
    }


    // ---- canal UI <- threads (std mpsc + dreno por timeout na thread de UI)
    let (tx, rx) = std::sync::mpsc::channel::<Msg>();
    let hist_buf = hist.buffer();

    // backfill do backup de hoje (o arquivo é a fonte persistente)
    if let Ok(data) = std::fs::read_to_string(scans_backup_path()) {
        let mut end = hist_buf.end_iter();
        for line in data.lines().rev().take(200).collect::<Vec<_>>().into_iter().rev() {
            hist_buf.insert(&mut end, &format!("{line}\n"));
        }
    }

    // ---- worker SSE (histórico; reconecta a cada 2s)
    {
        let conf = Arc::clone(&conf);
        let tx = tx.clone();
        let sse_msg = t.get("sse_reconnecting").to_string();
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
                        let mut idle_polls: u32 = 0;
                        loop {
                            match s.read(&mut buf) {
                                // Timeout de leitura = stream idle (o bridge
                                // manda heartbeat a cada 15s): mantém a
                                // conexão. Só quebra em erro real/fechamento
                                // ou após 2 timeouts sem heartbeat (~60s =
                                // bridge mudou/parou de responder).
                                Err(ref e)
                                    if e.kind() == ErrorKind::WouldBlock
                                        || e.kind() == ErrorKind::TimedOut =>
                                {
                                    idle_polls += 1;
                                    if idle_polls >= 2 {
                                        break;
                                    }
                                    continue;
                                }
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
                let _ = tx.send(Msg::Status(sse_msg.clone(), false));
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });
    }

    // ---- bandeja em thread própria (ksni bloqueia) — Unix-only
    #[cfg(unix)]
    {
        let tx_tray = tx.clone();
        let t_tr = Arc::clone(&t);
        std::thread::spawn(move || {
            let menu = TrayMenu {
                tx: tx_tray,
                show: t_tr.get("tray_show"),
                copy: t_tr.get("btn_copy"),
                export: t_tr.get("btn_export"),
                clear: t_tr.get("btn_clear"),
                repair: t_tr.get("btn_repair"),
                quit: t_tr.get("tray_quit"),
            };
            ksni::TrayService::new(menu).spawn();
        });
    }

    // ---- bandeja nativa do Windows (Shell_NotifyIcon) em thread própria
    // Mesmos itens de menu e mesmo canal de Msg que a ksni do Linux.
    #[cfg(windows)]
    {
        let (tx_stop, rx_stop) = std::sync::mpsc::channel::<()>();
        TRAY_STOP
            .get_or_init(|| std::sync::Mutex::new(None))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(tx_stop);
        tray_win::spawn(
            tx.clone(),
            tray_win::TrayLabels {
                show: t.get("tray_show"),
                copy: t.get("btn_copy"),
                export: t.get("btn_export"),
                clear: t.get("btn_clear"),
                repair: t.get("btn_repair"),
                quit: t.get("tray_quit"),
                tip: format!("XeMonitor {APP_VERSION}"),
            },
            rx_stop,
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/xemonitor.ico"),
        );
    }

    // ---- worker status (bridge + cliente, 2s)
    {
        let conf = Arc::clone(&conf);
        let tx = tx.clone();
        let t2 = Arc::clone(&t);
        std::thread::spawn(move || loop {
            let s = bridge_status_str(&conf, &t2);
            let _ = tx.send(Msg::Status(s, true));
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
                match spawn_client_session(&conf) {
                    Some(mut session) => {
                        let _ = tx.send(Msg::ClientRunning);
                        while !session.exited() {
                            std::thread::sleep(std::time::Duration::from_millis(250));
                        }
                        session.shutdown();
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
    let win_c = window.clone();
    let tx_c = tx.clone();
    let app_c = app.clone();
    let client_target = if conf.transport == "direct" {
        format!("{} --stdin (wsl -d {})", conf.client_path, conf.wsl_distro)
    } else {
        format!("{} --tcp {}:{}", conf.client_path, conf.tcp_host, conf.tcp_port)
    };
    let t_c = Arc::clone(&t);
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
                Ok(Msg::Status(s, ok)) => {
                    status_c.set_text(&s);
                    status_c.remove_css_class("status-ok");
                    status_c.remove_css_class("status-err");
                    if ok {
                        status_c.add_css_class("status-ok");
                    }
                }
                Ok(Msg::ClientRunning) => {
                    client_c.set_text(
                        &t_c.get("client_running").replace("{c}", &client_target),
                    );
                }
                Ok(Msg::ClientGone) => client_c.set_text(&t_c.get("client_stopped")),
                Ok(Msg::RepairDone(s)) => {
                    status_c.set_text(&s);
                    status_c.remove_css_class("status-ok");
                    status_c.remove_css_class("status-err");
                    if s.starts_with("[OK]") {
                        status_c.add_css_class("status-ok");
                    } else {
                        status_c.add_css_class("status-err");
                    }
                }
                Ok(Msg::ShowWindow) => {
                    win_c.present();
                }
                Ok(Msg::RestartClient) => {
                    // Mata cliente atual e respawn com nova config (já gravada no conf)
                    let _ = tx_c.send(Msg::Status(t_c.get("restarting_client").into(), false));
                    kill_stale_client();
                    // Recarrega conf para pegar server_mode/port atualizados
                    let new_conf = read_conf();
                    spawn_client_session(&new_conf);
                    let _ = tx_c.send(Msg::Status(t_c.get("client_restarted").into(), true));
                }
                Ok(Msg::Quit) => {
                    // Bandeja do Windows: remove o ícone antes de morrer
                    // (senão ele fica fantasma na bandeja até o próximo hover).
                    #[cfg(windows)]
                    stop_tray();
                    // Sem órfãos: cliente/pipe não podem sobreviver à GUI
                    // (bridge ocioso seguraria VM WSL + serial).
                    kill_spawned_pids();
                    app_c.quit();
                }
                Ok(Msg::CopyNow) => {
                    let path = scans_backup_path();
                    let codes = scan_codes_from_file(&path);
                    if codes.is_empty() {
                        let _ = tx_c.send(Msg::Status(t_c.get("copy_empty"), true));
                    } else {
                        match copy_codes_to_clipboard(&codes) {
                            Ok(()) => {
                                let msg = t_c
                                    .get("copy_ok")
                                    .replace("{n}", &codes.len().to_string());
                                let _ = tx_c.send(Msg::Status(msg, true));
                            }
                            Err(e) => {
                                let msg = t_c.get("copy_fail").replace("{e}", &e);
                                let _ = tx_c.send(Msg::Status(msg, false));
                            }
                        }
                    }
                }
                Ok(Msg::ExportNow) => {
                    open_export_picker(&win_c, &t_c, &tx_c);
                }
                Ok(Msg::ClearRequested) => {
                    // Nome que o arquivo teria ao arquivar (prévia p/ confirmação).
                    let today = xemonitor_core::timefmt::today_date();
                    let hint = xemonitor_core::paths::scans_archive_name(
                        &today,
                        xemonitor_core::paths::next_archive_index(
                            &xemonitor_core::paths::config_dir(),
                            &today,
                        ),
                    );
                    confirm_scans_clear(&win_c, &t_c, &tx_c, &hint);
                    win_c.present();
                }
                Ok(Msg::ClearNow) => {
                    let today = xemonitor_core::timefmt::today_date();
                    match archive_and_reset_scans(&today) {
                        Ok(Some(name)) => {
                            // Histórico na tela corresponde ao arquivo zerado.
                            buf_c.set_text("");
                            let msg = t_c.get("clear_ok").replace("{a}", &name);
                            let _ = tx_c.send(Msg::Status(msg, true));
                        }
                        Ok(None) => {
                            buf_c.set_text("");
                            let msg = t_c.get("clear_ok").replace("{a}", "—");
                            let _ = tx_c.send(Msg::Status(msg, true));
                        }
                        Err(e) => {
                            let msg = t_c.get("clear_fail").replace("{e}", &e);
                            let _ = tx_c.send(Msg::Status(msg, false));
                        }
                    }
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
        let t_b = Arc::clone(&t);
        btn_client.connect_clicked(move |_| {
            // O worker é o ÚNICO dono do ciclo spawn/monitor: com
            // auto_start ligado, matar o par atual já agenda o respawn
            // (um segundo spawn aqui criaria DOIS clientes — no modo
            // direto, dois leitores disputando a serial). Com o
            // auto_start desligado o worker não roda: aí sim o botão
            // spawna a sessão (destacada; os PIDs rastreados permitem
            // encerrá-la num próximo clique).
            kill_stale_client();
            let started = if conf.auto_start {
                true
            } else {
                spawn_client_session(&conf).is_some()
            };
            if started {
                let _ = tx.send(Msg::Status(t_b.get("client_started").into(), true));
            }
        });
    }
    {
        btn_backup.connect_clicked(move |_| {
            let _ = hidden_command("xdg-open")
                .arg(scans_backup_path())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        });
    }
    {
        let tx = tx.clone();
        btn_copy.connect_clicked(move |_| {
            let _ = tx.send(Msg::CopyNow);
        });
    }
    {
        let tx = tx.clone();
        btn_export.connect_clicked(move |_| {
            let _ = tx.send(Msg::ExportNow);
        });
    }
    {
        let tx = tx.clone();
        btn_clear.connect_clicked(move |_| {
            let _ = tx.send(Msg::ClearRequested);
        });
    }
    {
        let tx_r = tx.clone();
        let t_r = Arc::clone(&t);
        btn_repair.connect_clicked(move |_| run_repair(false, tx_r.clone(), &t_r));
        let tx_f = tx.clone();
        let t_f = Arc::clone(&t);
        btn_factory.connect_clicked(move |_| run_repair(true, tx_f.clone(), &t_f));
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

// ---------------------------------------------------------------- repair/apply

/// Reparo de 1 clique: `run_xemonitor.sh --repair [--factory]` em thread;
/// o resultado chega via Msg::RepairDone (a GUI NÃO é tocada pelo repair).
fn run_repair(factory: bool, tx: std::sync::mpsc::Sender<Msg>, t: &I18n) {
    let mut cmd = hidden_command("bash");
    cmd.arg(entrypoint_path()).arg("--repair");
    if factory {
        cmd.arg("--factory");
    }
    let _ = tx.send(Msg::Status(
        if factory { t.get("repair_factory") } else { t.get("repair_lkg") }.to_string(),
        false,
    ));
    std::thread::spawn(move || {
        let ok = cmd
            .stdout(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let s = build_i18n(&read_conf().lang);
        let _ = tx.send(Msg::RepairDone(
            if ok { s.get("repair_ok") } else { s.get("repair_fail") },
        ));
    });
}


/// Aplica mudanças via entrypoint (--set ... --bridge-only) em thread;
/// o bridge é reconciliado/reiniciado e o health valida. Resultado via
/// Msg::RepairDone. Nunca escreve a conf direto (dono: entrypoint).
fn run_apply(args: &[String], tx: std::sync::mpsc::Sender<Msg>, _t: &I18n) {
    let mut cmd = hidden_command("bash");
    cmd.arg(entrypoint_path()).arg("--set");
    for a in args {
        cmd.arg(a);
    }
    cmd.arg("--bridge-only");
    let _ = tx.send(Msg::Status(
        format!("--set {} ...", args.join(" ")),
        false,
    ));
    std::thread::spawn(move || {
        let ok = cmd
            .stdout(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let s = build_i18n(&read_conf().lang);
        let _ = tx.send(Msg::RepairDone(
            if ok { s.get("repair_ok") } else { s.get("repair_fail") },
        ));
        
    });
}

// ---------------------------------------------------------------- leitores

/// Janela filha "Leitores": presets (readers.conf, dono: GUI) + portas.
fn open_readers_window(app: &Application, conf: &Conf, tx: std::sync::mpsc::Sender<Msg>) {
    let t = Arc::new(build_i18n(&conf.lang));
    let win = ApplicationWindow::builder()
        .application(app)
        .title(&t.get("readers_title"))
        .default_width(560)
        .default_height(560)
        .css_classes(["root"])
        .build();
    win.set_icon_name(Some("xemonitor"));

    let presets = Arc::new(load_presets(conf));

    let combo = ComboBoxText::new();
    for p in presets.iter() {
        combo.append(Some(&p.id), &format!("{} ({})", p.label, p.id));
    }
    let active_idx = presets
        .iter()
        .position(|p| p.id == conf.reader)
        .unwrap_or(0);
    combo.set_active(Some(active_idx as u32));

    let lbl = Entry::new();
    let dev = Entry::new();
    let baud = Entry::new();
    let dtr = CheckButton::with_label(&t.get("readers_dtr"));
    let ent = CheckButton::with_label(&t.get("readers_enter"));
    let tcp = Entry::new();
    let http = Entry::new();

    // ---- Card: Modo de Conexão (novo) ----
    let card_conn_mode = Box::new(Orientation::Vertical, 8);
    card_conn_mode.add_css_class("panel");
    let cmt = Label::new(Some(&t.get("readers_conn_mode")));
    cmt.add_css_class("panel-title");
    card_conn_mode.append(&cmt);

    // Radio buttons via ComboBox (mais simples no GTK4)
    let mode_combo = ComboBoxText::new();
    mode_combo.append(Some("usb"), &t.get("readers_mode_usb"));
    mode_combo.append(Some("com_port"), &t.get("readers_mode_native"));
    let current_mode = if conf.server_mode == "direct" && conf.port.starts_with("COM") {
        "com_port"
    } else {
        "usb"
    };
    mode_combo.set_active_id(Some(current_mode));

    // Armazena strings para evitar temporary value dropped
    let mode_usb_desc = t.get("readers_mode_usb_desc").to_string();
    let mode_native_desc = t.get("readers_mode_native_desc").to_string();
    let initial_desc = if current_mode == "com_port" { mode_native_desc.clone() } else { mode_usb_desc.clone() };
    let mode_desc = Label::new(Some(&initial_desc));
    mode_desc.add_css_class("panel-hint");
    mode_desc.set_wrap(true);
    mode_desc.set_max_width_chars(60);

    let mode_grid = gtk4::Grid::new();
    mode_grid.set_row_spacing(6);
    mode_grid.set_column_spacing(10);
    mode_grid.attach(&Label::new(Some(&t.get("readers_conn_mode"))), 0, 0, 1, 1);
    mode_grid.attach(&mode_combo, 1, 0, 1, 1);
    mode_grid.attach(&mode_desc, 0, 1, 2, 1);
    card_conn_mode.append(&mode_grid);

    // Porta COM (condicional)
    let com_port_label = Label::new(Some("Porta COM:"));
    let com_port_combo = ComboBoxText::new();
    // Enumera portas COM disponíveis no Windows
    #[cfg(windows)]
    {
        if let Ok(ports) = serialport::available_ports() {
            for p in ports {
                // serialport 4.x: filtra por nome da porta começando com COM
                // (evita depender da variante exata do enum SerialPortType)
                if p.port_name.starts_with("COM") {
                    com_port_combo.append(Some(&p.port_name), &p.port_name);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        // No Linux, adiciona algumas opções comuns para teste
        com_port_combo.append(Some("COM1"), "COM1");
        com_port_combo.append(Some("COM2"), "COM2");
    }
    com_port_combo.set_active_id(Some(&conf.port));
    com_port_combo.set_sensitive(current_mode == "com_port");

    let com_port_desc = Label::new(Some(""));
    com_port_desc.add_css_class("panel-hint");

    let com_grid = gtk4::Grid::new();
    com_grid.set_row_spacing(6);
    com_grid.set_column_spacing(10);
    com_grid.attach(&com_port_label, 0, 0, 1, 1);
    com_grid.attach(&com_port_combo, 1, 0, 1, 1);
    com_grid.attach(&com_port_desc, 0, 1, 2, 1);
    card_conn_mode.append(&com_grid);

    // Atualiza visibilidade e descrição ao mudar modo
    let mode_desc_c = mode_desc.clone();
    let com_port_label_c = com_port_label.clone();
    let com_port_combo_c = com_port_combo.clone();
    let com_port_desc_c = com_port_desc.clone();
    let mode_usb_desc_c = mode_usb_desc.clone();
    let mode_native_desc_c = mode_native_desc.clone();
    let t_c = Arc::clone(&t);
    mode_combo.connect_changed(move |c| {
        if let Some(active) = c.active_id() {
            let is_native = active == "com_port";
            mode_desc_c.set_text(if is_native {
                &mode_native_desc_c
            } else {
                &mode_usb_desc_c
            });
            com_port_label_c.set_sensitive(is_native);
            com_port_combo_c.set_sensitive(is_native);
            com_port_desc_c.set_text(if is_native {
                "Selecione a porta COM física do seu dispositivo"
            } else {
                ""
            });
        }
    });

    let presets = Arc::new(load_presets(conf));

    let combo = ComboBoxText::new();
    for p in presets.iter() {
        combo.append(Some(&p.id), &format!("{} ({})", p.label, p.id));
    }
    let active_idx = presets
        .iter()
        .position(|p| p.id == conf.reader)
        .unwrap_or(0);
    combo.set_active(Some(active_idx as u32));

    let lbl = Entry::new();
    let dev = Entry::new();
    let baud = Entry::new();
    let dtr = CheckButton::with_label(&t.get("readers_dtr"));
    let ent = CheckButton::with_label(&t.get("readers_enter"));
    let tcp = Entry::new();
    let http = Entry::new();

    // ---- Card: Preset do Leitor (inclui modo de conexão) ----
    let card_preset = Box::new(Orientation::Vertical, 6);
    card_preset.add_css_class("panel");
    let pt = Label::new(Some(&t.get("readers_preset")));
    pt.add_css_class("panel-title");
    card_preset.append(&pt);

    let grid = gtk4::Grid::new();
    grid.set_row_spacing(6);
    grid.set_column_spacing(10);
    fn add_row<W: IsA<gtk4::Widget>>(g: &gtk4::Grid, r: i32, name: &str, w: &W) {
        let l = Label::new(Some(name));
        l.set_halign(gtk4::Align::Start);
        l.add_css_class("panel-hint");
        g.attach(&l, 0, r, 1, 1);
        g.attach(w, 1, r, 1, 1);
    }
    add_row(&grid, 1, &t.get("readers_name"), &lbl);
    add_row(&grid, 2, &t.get("readers_device"), &dev);
    add_row(&grid, 3, &t.get("readers_baud"), &baud);
    grid.attach(&dtr, 1, 4, 1, 1);
    grid.attach(&ent, 1, 5, 1, 1);

    // Server mode e Port (vêm do preset)
    let server_mode_combo = ComboBoxText::new();
    server_mode_combo.append(Some("wsl"), "USB Serial (CH340/WSL)");
    server_mode_combo.append(Some("direct"), "Serial Nativa (COM)");
    add_row(&grid, 6, "Modo conexão:", &server_mode_combo);

    let port_combo = ComboBoxText::new();
    #[cfg(windows)]
    {
        if let Ok(ports) = serialport::available_ports() {
            for p in ports {
                if p.port_name.starts_with("COM") {
                    port_combo.append(Some(&p.port_name), &p.port_name);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        port_combo.append(Some("COM1"), "COM1");
        port_combo.append(Some("COM2"), "COM2");
    }
    port_combo.append(Some("auto"), "auto (WSL)");
    add_row(&grid, 7, "Porta:", &port_combo);

    let card_conn = Box::new(Orientation::Vertical, 6);
    card_conn.add_css_class("panel");
    let ct = Label::new(Some(&t.get("readers_tcp").split(':').next().unwrap_or("TCP")));
    ct.add_css_class("panel-title");
    let grid2 = gtk4::Grid::new();
    grid2.set_row_spacing(6);
    grid2.set_column_spacing(10);
    add_row(&grid2, 0, &t.get("readers_tcp"), &tcp);
    add_row(&grid2, 1, &t.get("readers_http"), &http);
    card_conn.append(&ct);
    card_conn.append(&grid2);

    // ---- card Idioma (pt_br/us embutidos + langs/<id>.ini customizáveis)
    let card_lang = Box::new(Orientation::Vertical, 6);
    card_lang.add_css_class("panel");
    let lt = Label::new(Some(&t.get("lang_title")));
    lt.add_css_class("panel-title");
    let lang_combo = ComboBoxText::new();
    let mut active_lang = None;
    for (id, name) in available_langs() {
        lang_combo.append(Some(&id), &format!("{name} ({id})"));
        if id == conf.lang {
            active_lang = Some(id);
        }
    }
    if let Some(id) = active_lang {
        lang_combo.set_active(Some(
            available_langs().iter().position(|(i, _)| *i == id).unwrap_or(0) as u32,
        ));
    } else {
        lang_combo.set_active(Some(0));
    }
    let b_lang = Button::with_label(&t.get("lang_apply"));
    b_lang.add_css_class("primary");
    card_lang.append(&lt);
    card_lang.append(&lang_combo);
    card_lang.append(&b_lang);

    let row = Box::new(Orientation::Horizontal, 8);
    let b_new = Button::with_label(&t.get("readers_insert"));
    let b_save = Button::with_label(&t.get("readers_save"));
    let b_apply = Button::with_label(&t.get("readers_apply"));
    b_apply.add_css_class("primary");
    let b_ports = Button::with_label(&t.get("readers_ports"));
    let b_golden = Button::with_label(&t.get("readers_restore"));
    row.append(&b_new);
    row.append(&b_save);
    row.append(&b_apply);
    row.append(&b_ports);
    row.append(&b_golden);

    let note = Label::new(Some(
        &t.get("readers_file").replace("{p}", &readers_conf_path().display().to_string()),
    ));
    note.add_css_class("panel-hint");
    note.set_halign(gtk4::Align::Start);

    let vbox = Box::new(Orientation::Vertical, 12);
    vbox.set_margin_top(16);
    vbox.set_margin_bottom(16);
    vbox.set_margin_start(16);
    vbox.set_margin_end(16);
    vbox.append(&card_preset);
    vbox.append(&card_conn);
    vbox.append(&card_lang);
    vbox.append(&row);
    vbox.append(&note);
    win.set_child(Some(&vbox));

    // combo → preenche campos do preset selecionado
    let presets_c = Arc::clone(&presets);
    let (lbl_c, dev_c, baud_c, dtr_c, ent_c, sm_c, pt_c) =
        (lbl.clone(), dev.clone(), baud.clone(), dtr.clone(), ent.clone(), server_mode_combo.clone(), port_combo.clone());
    combo.connect_changed(move |c| {
        if let Some(id) = c.active_id() {
            if let Some(p) = presets_c.iter().find(|p| p.id == id) {
                lbl_c.set_text(&p.label);
                dev_c.set_text(&p.serial_device);
                baud_c.set_text(&p.baud);
                dtr_c.set_active(p.dtr_rts);
                ent_c.set_active(p.enter);
                sm_c.set_active_id(Some(&p.server_mode));
                pt_c.set_active_id(Some(&p.port));
            }
        }
    });
    if let Some(p) = presets.get(active_idx) {
        lbl.set_text(&p.label);
        dev.set_text(&p.serial_device);
        baud.set_text(&p.baud);
        dtr.set_active(p.dtr_rts);
        ent.set_active(p.enter);
        server_mode_combo.set_active_id(Some(&p.server_mode));
        port_combo.set_active_id(Some(&p.port));
    }
    tcp.set_text(&conf.tcp_port.to_string());
    http.set_text(&conf.http_port.to_string());

    // Inserir preset (cria com defaults + server_mode/port do conf atual)
    let combo_n = combo.clone();
    b_new.connect_clicked(move |_| {
        let mut list = load_presets(&read_conf());
        let n = list.len() + 1;
        let cur = read_conf();
        list.push(Preset {
            id: format!("leitor-{n}"),
            label: format!("Leitor {n}"),
            server_mode: if cur.server_mode == "direct" && cur.port.starts_with("COM") { "direct" } else { "wsl" }.into(),
            port: if cur.server_mode == "direct" && cur.port.starts_with("COM") { cur.port.clone() } else { "auto".into() },
            serial_device: String::new(),
            baud: "115200".into(),
            dtr_rts: false,
            enter: true,
        });
        if save_presets(&list).is_ok() {
            combo_n.append(Some(&format!("leitor-{n}")), &format!("Leitor {n} (leitor-{n})"));
            combo_n.set_active(Some((list.len() - 1) as u32));
        }
    });

    // Salvar preset (atualiza todos os campos do preset selecionado)
    let (lbl_s, dev_s, baud_s, dtr_s, ent_s, sm_s, pt_s) =
        (lbl.clone(), dev.clone(), baud.clone(), dtr.clone(), ent.clone(), server_mode_combo.clone(), port_combo.clone());
    let combo_s = combo.clone();
    b_save.connect_clicked(move |_| {
        let Some(id) = combo_s.active_id().map(|s| s.to_string()) else { return };
        let mut list = load_presets(&read_conf());
        if let Some(p) = list.iter_mut().find(|p| p.id == id) {
            p.label = lbl_s.text().to_string();
            p.serial_device = dev_s.text().to_string();
            p.baud = baud_s.text().to_string();
            p.dtr_rts = dtr_s.is_active();
            p.enter = ent_s.is_active();
            p.server_mode = sm_s.active_id().unwrap_or("wsl".into()).to_string();
            p.port = pt_s.active_id().unwrap_or("auto".into()).to_string();
        }
        let _ = save_presets(&list);
    });

    // Aplicar preset COMPLETO ao sistema (inclui server_mode + port)
    let tx_a = tx.clone();
    let (dev_a, baud_a, sm_a, pt_a) = (dev.clone(), baud.clone(), server_mode_combo.clone(), port_combo.clone());
    let combo_a = combo.clone();
    b_apply.connect_clicked(move |_| {
        let Some(id) = combo_a.active_id().map(|s| s.to_string()) else { return };
        let device = dev_a.text().to_string();
        let baud = baud_a.text().to_string();
        let server_mode = sm_a.active_id().unwrap_or("wsl".into()).to_string();
        let port = pt_a.active_id().unwrap_or("auto".into()).to_string();
        let serial_device = if server_mode == "direct" { port.clone() } else { device.clone() };

        let t = build_i18n(&read_conf().lang);
        let _ = tx_a.send(Msg::Status(
            format!("Aplicando preset {} (mode={}, port={})...", id, server_mode, port),
            false,
        ));

        run_apply(
            &vec![
                format!("server_mode={server_mode}"),
                format!("port={port}"),
                format!("serial_device={serial_device}"),
                format!("baud={baud}"),
                format!("reader={id}"),
            ],
            tx_a.clone(),
            &t,
        );
    });

    // Aplicar portas TCP/HTTP
    let tx_p = tx.clone();
    let (tcp_p, http_p) = (tcp.clone(), http.clone());
    b_ports.connect_clicked(move |_| {
        let t = build_i18n(&read_conf().lang);
        run_apply(
            &vec![
                format!("tcp_port={}", tcp_p.text()),
                format!("http_port={}", http_p.text()),
            ],
            tx_p.clone(),
            &t,
        );
    });

    // Restaurar padrões (fábrica)
    let tx_g = tx.clone();
    b_golden.connect_clicked(move |_| {
        let t = build_i18n(&read_conf().lang);
        run_repair(true, tx_g.clone(), &t);
    });

    // Aplicar idioma: --set lang=X via entrypoint + restart da GUI (a GUI
    // relê a conf no boot; bridge não é tocado).
    let tx_l = tx.clone();
    let lang_c = lang_combo.clone();
    b_lang.connect_clicked(move |_| {
        let Some(lang) = lang_c.active_id().map(|s| s.to_string()) else { return };
        let ok = hidden_command("bash")
            .arg(entrypoint_path())
            .arg("--set")
            .arg(format!("lang={lang}"))
            .stdout(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            let _ = tx_l.send(Msg::Status("[OK] idioma salvo; reiniciando GUI...".into(), true));
            let _ = hidden_command("bash")
                .arg("-c")
                .arg("sleep 0.5; setsid /usr/local/bin/xemonitor-gui --replace --bridge-ready >/dev/null 2>&1 &")
                .spawn();
            // encerra a instância atual (o novo processo toma o lugar)
            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(700), || {
                kill_spawned_pids();
                std::process::exit(0);
            });
        } else {
            let _ = tx_l.send(Msg::Status("[ERRO] falha ao salvar idioma".into(), false));
        }
    });

    win.present();
}

// ---------------------------------------------------------------- testes
// A lógica de arquivar/exportar roda fora do GTK: dá para testar headless
// (XEMONITOR_CONFIG_DIR isola o diretório de config).

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("xemon-gui-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_scans(path: &std::path::Path, codes: &[&str]) {
        let text: String = codes
            .iter()
            .map(|c| format!("[12:00:00] {}\n", c))
            .collect();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn scan_codes_from_file_drops_timestamps() {
        let dir = temp_dir("codes");
        let f = scans_file_path_in(&dir, "2026-12-08", "atual");
        write_scans(&f, &["111", "222", "111"]);
        assert_eq!(
            scan_codes_from_file(&f),
            vec!["111".to_string(), "222".to_string(), "111".to_string()]
        );
        assert!(scan_codes_from_file(&dir.join("inexistente.log")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn archive_and_reset_numbers_files() {
        let dir = temp_dir("archive");
        let current = scans_file_path_in(&dir, "2026-12-08", "atual");
        write_scans(&current, &["7898405966679", "6971695581003"]);

        // 1o zerar: arquiva como .1 e recria vazio.
        let name = archive_and_reset_scans_in(&dir, "2026-12-08").unwrap().unwrap();
        assert_eq!(name, "xemonitor-scans-2026-12-08.1.log");
        assert_eq!(scan_codes_from_file(&current).len(), 0);
        // O arquivado mantém os códigos (nada é perdido).
        let archived = scans_file_path_in(&dir, "2026-12-08", "1");
        assert_eq!(scan_codes_from_file(&archived).len(), 2);

        // 2o zerar com arquivo vazio: não arquiva de novo.
        assert!(archive_and_reset_scans_in(&dir, "2026-12-08").unwrap().is_none());

        // Novos scans + 2o zerar com conteúdo → .2.
        write_scans(&current, &["42"]);
        let name = archive_and_reset_scans_in(&dir, "2026-12-08").unwrap().unwrap();
        assert_eq!(name, "xemonitor-scans-2026-12-08.2.log");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn collect_codes_single_day_is_pure() {
        let dir = temp_dir("collect");
        write_scans(&scans_file_path_in(&dir, "2026-12-08", "atual"), &["555"]);
        write_scans(&scans_file_path_in(&dir, "2026-12-08", "1"), &["666"]);
        let codes = collect_codes_in(&dir, &[
            ("2026-12-08".into(), "1".into()),
            ("2026-12-08".into(), "atual".into()),
        ]);
        assert_eq!(codes, vec!["666".to_string(), "555".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn collect_codes_multi_day_prefixes_date() {
        let dir = temp_dir("collect-multi");
        write_scans(&scans_file_path_in(&dir, "2026-12-07", "atual"), &["777"]);
        write_scans(&scans_file_path_in(&dir, "2026-12-08", "atual"), &["888"]);
        let codes = collect_codes_in(&dir, &[
            ("2026-12-07".into(), "atual".into()),
            ("2026-12-08".into(), "atual".into()),
        ]);
        assert_eq!(
            codes,
            vec!["2026-12-07 777".to_string(), "2026-12-08 888".to_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
