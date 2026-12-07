//! Injeção de teclado — porta de `KeyboardInjector` de `src/main.zig`.
//!
//! Fase 1 (Linux): uinput nativo com fallback ydotool/xdotool, e os modos
//! diretos ydotool/xdotool. Windows (SendInput) chega na fase 2.

use xemonitor_core::logf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Injector {
    None,
    #[allow(dead_code)] // fase 2 (Windows)
    WindowsSendInput,
    #[allow(dead_code)] // fase 2 (Windows)
    WindowsPowershell,
    LinuxUinput,
    LinuxWaylandYdotool,
    LinuxX11Xdotool,
}

impl Injector {
    pub fn label(self) -> &'static str {
        match self {
            Injector::None => "none (disabled)",
            Injector::WindowsSendInput => "sendinput (Win32)",
            Injector::WindowsPowershell => "powershell+sendkeys",
            Injector::LinuxUinput => "uinput (nativo)",
            Injector::LinuxWaylandYdotool => "ydotool",
            Injector::LinuxX11Xdotool => "xdotool",
        }
    }
}

pub struct Environment {
    pub is_wayland: bool,
}

impl Environment {
    pub fn detect() -> Environment {
        let is_wayland = std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false);
        Environment { is_wayland }
    }

    fn fallback(&self) -> &'static str {
        if self.is_wayland {
            "ydotool"
        } else {
            "xdotool"
        }
    }
}

/// Spawn + wait ignorando exit code (paridade com runCommand do Zig: só
/// falha se o spawn falhar).
fn run_command(argv: &[&str]) -> Result<(), String> {
    let status = std::process::Command::new(argv[0])
        .args(&argv[1..])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    let _ = status;
    Ok(())
}

#[cfg(target_os = "linux")]
fn fallback_command(env: &Environment, text: &[u8]) -> Result<(), String> {
    let text_str = String::from_utf8_lossy(text).into_owned();
    if env.is_wayland {
        run_command(&["ydotool", "type", &text_str])
    } else {
        run_command(&["xdotool", "type", "--clearmodifiers", &text_str])
    }
}

#[cfg(not(target_os = "linux"))]
fn fallback_command(_env: &Environment, _text: &[u8]) -> Result<(), String> {
    Err("UnsupportedPlatform".to_string())
}

// ---------------------------------------------------------------- Windows

/// SendInput nativo (Win32) — porta de `src/main.zig` struct `w` (fase 2).
/// `INPUT` tem 40 bytes no x64 (union com MOUSEINPUT de 32 bytes); `cbSize`
/// incorreto faz SendInput retornar 0. Texto = KEYEVENTF_UNICODE down/up por
/// unidade UTF-16; Enter = VK_RETURN down/up; TUDO em um único batch
/// (paridade com o design Zig). UIPI: retorna 0 eventos se o processo for
/// elevado e o alvo de integridade maior (KNOWN_ISSUES #6/#7).
#[cfg(windows)]
mod win {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VK_RETURN,
    };

    fn key_event(wvk: u16, wscan: u16, dwflags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: wvk,
                    wScan: wscan,
                    dwFlags: dwflags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    /// Converte o payload para UTF-16 e monta o batch (down+up por unidade).
    fn build_batch(text: &[u8], with_enter: bool) -> Vec<INPUT> {
        let s = String::from_utf8_lossy(text);
        let mut out = Vec::with_capacity(s.encode_utf16().count() * 2 + 2);
        for u in s.encode_utf16() {
            out.push(key_event(0, u, KEYEVENTF_UNICODE));
            out.push(key_event(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
        if with_enter {
            out.push(key_event(VK_RETURN, 0, 0));
            out.push(key_event(VK_RETURN, 0, KEYEVENTF_KEYUP));
        }
        out
    }

    fn send_batch(inputs: Vec<INPUT>) -> Result<(), String> {
        if inputs.is_empty() {
            return Ok(());
        }
        let n = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if n as usize != inputs.len() {
            return Err(format!(
                "SendInput aceitou {n}/{} eventos (UIPI/permissões?)",
                inputs.len()
            ));
        }
        Ok(())
    }

    pub fn type_text(text: &[u8]) -> Result<(), String> {
        send_batch(build_batch(text, false))
    }

    pub fn press_enter() -> Result<(), String> {
        send_batch(build_batch(&[], true))
    }
}

#[cfg(target_os = "linux")]
fn fallback_enter(env: &Environment) -> Result<(), String> {
    if env.is_wayland {
        run_command(&["ydotool", "key", "28:1", "28:0"])
    } else {
        run_command(&["xdotool", "key", "Return"])
    }
}

#[cfg(not(target_os = "linux"))]
fn fallback_enter(_env: &Environment) -> Result<(), String> {
    Err("UnsupportedPlatform".to_string())
}

fn uinput_fallback_log(err: &str, env: &Environment) {
    logf!("\n[warn] uinput failed ({}); falling back to {}\n", err, env.fallback());
}

pub fn simulate_keyboard_input(text: &[u8], injector: Injector, env: &Environment) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    match injector {
        Injector::None => Ok(()),
        Injector::WindowsSendInput => {
            #[cfg(windows)]
            {
                win::type_text(text)
            }
            #[cfg(not(windows))]
            {
                Err("UnsupportedPlatform".to_string())
            }
        }
        Injector::WindowsPowershell => Err("UnsupportedPlatform".to_string()),
        Injector::LinuxUinput => {
            #[cfg(target_os = "linux")]
            {
                if let Err(err) = crate::uinput::type_text(text) {
                    uinput_fallback_log(err, env);
                    return fallback_command(env, text);
                }
                Ok(())
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = env;
                Err("UnsupportedPlatform".to_string())
            }
        }
        Injector::LinuxWaylandYdotool => {
            let text_str = String::from_utf8_lossy(text).into_owned();
            run_command(&["ydotool", "type", &text_str])
        }
        Injector::LinuxX11Xdotool => {
            let text_str = String::from_utf8_lossy(text).into_owned();
            run_command(&["xdotool", "type", "--clearmodifiers", &text_str])
        }
    }
}

pub fn simulate_enter(injector: Injector, env: &Environment) -> Result<(), String> {
    match injector {
        Injector::None => Ok(()),
        Injector::WindowsSendInput => {
            #[cfg(windows)]
            {
                win::press_enter()
            }
            #[cfg(not(windows))]
            {
                Err("UnsupportedPlatform".to_string())
            }
        }
        Injector::WindowsPowershell => Err("UnsupportedPlatform".to_string()),
        Injector::LinuxUinput => {
            #[cfg(target_os = "linux")]
            {
                if let Err(err) = crate::uinput::press_enter() {
                    uinput_fallback_log(err, env);
                    return fallback_enter(env);
                }
                Ok(())
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = env;
                Err("UnsupportedPlatform".to_string())
            }
        }
        Injector::LinuxWaylandYdotool => run_command(&["ydotool", "key", "28:1", "28:0"]),
        Injector::LinuxX11Xdotool => run_command(&["xdotool", "key", "Return"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(Injector::None.label(), "none (disabled)");
        assert_eq!(Injector::LinuxUinput.label(), "uinput (nativo)");
    }

    #[test]
    fn none_injects_nothing() {
        let env = Environment { is_wayland: false };
        assert!(simulate_keyboard_input(b"123", Injector::None, &env).is_ok());
        assert!(simulate_enter(Injector::None, &env).is_ok());
    }
}
