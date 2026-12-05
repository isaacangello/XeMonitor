//! Diretório central de config/log (porta de `src/paths.zig`).
//!
//! Linux   -> $XDG_CONFIG_HOME/xemonitor  (padrão: $HOME/.config/xemonitor)
//! Windows -> %APPDATA%\xemonitor        (fallback: %LOCALAPPDATA%\xemonitor)
//! Override de teste -> env XEMONITOR_CONFIG_DIR (caminho EXATO, sem append).
//! Se não puder ser determinado/criado, usa o cwd (comportamento antigo).

use std::path::PathBuf;

pub const APP_DIR_NAME: &str = "xemonitor";
pub const LOG_PREFIX: &str = "xemonitor-";
pub const SCANS_LOG_PREFIX: &str = "xemonitor-scans-";
pub const GUI_CONFIG_FILE: &str = "xemonitor-gui.conf";
pub const CLIENT_PID_FILE: &str = "xemonitor.pid";
pub const GUI_PID_FILE: &str = "xemonitor-gui.pid";
pub const TRAY_PID_FILE: &str = "xemonitor_tray.pid";

/// Nome do arquivo de log datado: `xemonitor-YYYY-MM-DD.log`.
pub fn dated_log_name(date: &str) -> String {
    format!("{}{}.log", LOG_PREFIX, date)
}

/// Resolve (e cria, se preciso) o diretório de config do app.
/// Em caso de falha usa o cwd — igual ao Zig.
pub fn config_dir() -> PathBuf {
    let candidate = std::env::var_os("XEMONITOR_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            if cfg!(windows) {
                std::env::var_os("APPDATA")
                    .or_else(|| std::env::var_os("LOCALAPPDATA"))
                    .map(|base| PathBuf::from(base).join(APP_DIR_NAME))
            } else {
                std::env::var_os("XDG_CONFIG_HOME")
                    .map(|xdg| PathBuf::from(xdg).join(APP_DIR_NAME))
                    .or_else(|| {
                        std::env::var_os("HOME")
                            .map(|home| PathBuf::from(home).join(".config").join(APP_DIR_NAME))
                    })
            }
        });

    let Some(path) = candidate else {
        return std::env::current_dir().unwrap_or_else(|_| PathBuf::from(APP_DIR_NAME));
    };

    if path.is_dir() {
        return path;
    }
    if std::fs::create_dir_all(&path).is_ok() {
        return path;
    }
    std::env::current_dir().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dated_log_name_format() {
        assert_eq!(dated_log_name("2026-12-03"), "xemonitor-2026-12-03.log");
    }
}
