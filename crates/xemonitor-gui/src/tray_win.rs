//! Bandeja nativa do Windows (`Shell_NotifyIcon`) — par da bandeja `ksni`
//! (SNI/D-Bus) do Linux, que não existe nesta plataforma.
//!
//! Mesma semântica: mesmos itens de menu, mesmos `Msg` no mesmo canal, mesma
//! thread isolada (o GTK dono do main loop). Implementado com `windows-sys`
//! (mesma crate já usada pelo cliente) e sem nenhuma dependência extra.
//!
//! Pegadinhas que já custaram tempo e por isso estão comentadas no código:
//! - `SetForegroundWindow(hwnd)` antes do `TrackPopupMenu`, senão o menu não
//!   fecha quando se clica fora (menu "fantasma");
//! - ícone via `LoadImageW(LR_LOADFROMFILE)` — o `.ico` de `assets/` serve
//!   direto no Win32 (no GTK ele não decodifica, por isso o PNG);
//! - `NIM_DELETE` ao sair, senão o ícone fica fantasma na bandeja até o
//!   próximo hover;
//! - `windows-sys` usa **alias `u32`** para os estilos/flags (não são newtype
//!   structs): passamos os literais/nada de construtores.
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use super::Msg;

use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, HMENU, LoadImageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, TrackPopupMenu,
    TranslateMessage, MSG, WNDCLASSW, HWND_MESSAGE,
};

// ---- constantes cruas (valores documentados da Win32) ----------------------
const WM_APP: u32 = 0x8000;
const WM_TRAY: u32 = WM_APP + 1; // mensagem de callback do ícone
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const WM_DESTROY: u32 = 0x0002;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_LBUTTONDBLCLK: u32 = 0x0203;

const MF_STRING: u32 = 0x0000_0000;
const MF_SEPARATOR: u32 = 0x0000_0800;
const TPM_RETURNCMD: u32 = 0x0100;
const IMAGE_ICON: u32 = 1;
const LR_LOADFROMFILE: u32 = 0x0010;
const LR_DEFAULTSIZE: u32 = 0x0040;

const ID_SHOW: usize = 1001;
const ID_COPY: usize = 1002;
const ID_EXPORT: usize = 1003;
const ID_CLEAR: usize = 1004;
const ID_REPAIR: usize = 1005;
const ID_QUIT: usize = 1006;
const TMR_STOP: usize = 1;

/// Rótulos dos itens (traduzidos pela GUI — a bandeja não sabe i18n).
pub struct TrayLabels {
    pub show: String,
    pub copy: String,
    pub export: String,
    pub clear: String,
    pub repair: String,
    pub quit: String,
    pub tip: String,
}

thread_local! {
    static STATE: RefCell<Option<(Sender<Msg>, TrayLabels, Receiver<()>)>> =
        const { RefCell::new(None) };
}

/// Sobe a bandeja numa thread própria. `stop` recebe `()` quando a GUI está
/// encerrando — aí removemos o ícone antes de morrer.
///
/// ATENÇÃO: o `STATE` (thread_local) tem de ser inicializado **dentro** da
/// thread da bandeja. Inicializá-lo aqui (thread do GTK) deixava a thread nova
/// com `STATE = None` e o primeiro clique explodia em `unwrap()` →
/// `0xC0000409` (fast-fail: panic atravessando a fronteira FFI).
pub fn spawn(tx: Sender<Msg>, labels: TrayLabels, stop: Receiver<()>, icon: PathBuf) {
    std::thread::spawn(move || unsafe { run(tx, labels, stop, icon) });
}

unsafe fn run(tx: Sender<Msg>, labels: TrayLabels, stop: Receiver<()>, icon: PathBuf) {
    STATE.with(|s| *s.borrow_mut() = Some((tx, labels, stop)));

    let hinst = GetModuleHandleW(std::ptr::null());
    let cls: Vec<u16> = "XeMonitorTray\0".encode_utf16().collect();

    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: hinst,
        lpszClassName: cls.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);

    // Janela "message-only": invisível, só para receber os callbacks.
    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        cls.as_ptr(),
        0,
        0,
        0,
        0,
        0,
        HWND_MESSAGE as HWND,
        std::mem::zeroed(),
        hinst,
        std::ptr::null(),
    );
    if hwnd.is_null() {
        return;
    }

    SetTimer(hwnd, TMR_STOP, 200, None);

    // ---- ícone: o .ico do assets serve direto no Win32 ----
    let path: Vec<u16> = icon
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let img: HANDLE = LoadImageW(
        std::ptr::null_mut(),
        path.as_ptr(),
        IMAGE_ICON,
        0,
        0,
        LR_LOADFROMFILE | LR_DEFAULTSIZE,
    );
    let hicon = img as HICON;

    let tip: Vec<u16> = STATE
        .with(|s| {
            s.borrow()
                .as_ref()
                .map(|(_, l, _)| l.tip.clone())
                .unwrap_or_else(|| "XeMonitor".into())
        })
        .encode_utf16()
        .take(127)
        .chain(std::iter::once(0))
        .collect();

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = hicon;
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(NIM_ADD, &nid);

    let mut msg: MSG = std::mem::zeroed();
    loop {
        let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
        if r <= 0 {
            break;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    // Encerrando: some com o ícone (senão ele fica fantasma na bandeja).
    Shell_NotifyIconW(NIM_DELETE, &nid);
    if !hicon.is_null() {
        DestroyIcon(hicon);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            let ev = (l as u32) & 0xffff;
            if ev == WM_LBUTTONDBLCLK {
                let _ = STATE.with(|s| {
                    if let Some((tx, _, _)) = s.borrow().as_ref() {
                        let _ = tx.send(Msg::ShowWindow);
                    }
                });
            } else if ev == WM_RBUTTONUP {
                show_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            // Caminho alternativo (alguns ambientes postam WM_COMMAND).
            dispatch_menu((w as u32 & 0xffff) as usize);
            0
        }
        WM_TIMER => {
            let stop = STATE.with(|s| {
                s.borrow()
                    .as_ref()
                    .map(|(_, _, rx)| rx.try_recv())
                    .unwrap_or(Err(std::sync::mpsc::TryRecvError::Disconnected))
            });
            if matches!(stop, Ok(())) {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

/// Monta e exibe o menu popup no cursor.
///
/// Nada de `unwrap()` aqui: um panic dentro de um callback `extern "system"`
/// não é capturável e derruba o processo com `0xC0000409` (fast-fail). Se o
/// estado não estiver lá, simplesmente não abrimos o menu.
unsafe fn show_menu(hwnd: HWND) {
    let menu: HMENU = CreatePopupMenu();
    let Some((show, copy, export, clear, repair, quit)) = STATE.with(|s| {
        let b = s.borrow();
        b.as_ref().map(|(_, l, _)| {
            (
                l.show.clone(),
                l.copy.clone(),
                l.export.clone(),
                l.clear.clone(),
                l.repair.clone(),
                l.quit.clone(),
            )
        })
    }) else {
        DestroyMenu(menu);
        return;
    };
    AppendMenuW(menu, MF_STRING, ID_SHOW, pw(&show));
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, ID_COPY, pw(&copy));
    AppendMenuW(menu, MF_STRING, ID_EXPORT, pw(&export));
    AppendMenuW(menu, MF_STRING, ID_CLEAR, pw(&clear));
    AppendMenuW(menu, MF_STRING, ID_REPAIR, pw(&repair));
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(menu, MF_STRING, ID_QUIT, pw(&quit));

    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    // Sem isso o menu não fecha ao clicar fora.
    SetForegroundWindow(hwnd);
    // TPM_RETURNCMD: o id escolhido vem no RETORNO — e, importante, nenhum
    // WM_COMMAND é postado. Quem dependesse do WM_COMMAND nunca veria o clique
    // (sintoma real 2026-12-11: "Mostrar janela" não abria, mas o duplo-clique
    // sim, porque o duplo-clique passa por outro caminho).
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    if cmd != 0 {
        dispatch_menu(cmd as usize);
    }
}

/// Traduz o id do menu no `Msg` correspondente e manda para a GUI.
unsafe fn dispatch_menu(id: usize) {
    let _ = STATE.with(|s| {
        if let Some((tx, _, _)) = s.borrow().as_ref() {
            let m = match id {
                ID_SHOW => Msg::ShowWindow,
                ID_COPY => Msg::CopyNow,
                ID_EXPORT => Msg::ExportNow,
                ID_CLEAR => Msg::ClearRequested,
                // Reparo é o botão da GUI (o caminho passa pelo entrypoint/LKG);
                // na bandeja ele só traz a janela para frente.
                ID_REPAIR => Msg::ShowWindow,
                ID_QUIT => Msg::Quit,
                _ => return,
            };
            let _ = tx.send(m);
        }
    });
}

/// Converte para PCWSTR (wide + NUL) com vida longa o bastante para o menu.
/// Vazamento intencional e minúsculo: 6 strings por clique com o botão direito.
fn pw(s: &str) -> windows_sys::core::PCWSTR {
    let mut v: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p as windows_sys::core::PCWSTR
}