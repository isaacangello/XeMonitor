//! Diretório central de config/log (porta de `src/paths.zig`).
//!
//! Linux   -> $XDG_CONFIG_HOME/xemonitor  (padrão: $HOME/.config/xemonitor)
//! Windows -> %APPDATA%\xemonitor        (fallback: %LOCALAPPDATA%\xemonitor)
//! Override de teste -> env XEMONITOR_CONFIG_DIR (caminho EXATO, sem append).
//! Se não puder ser determinado/criado, usa o cwd (comportamento antigo).

use std::path::{Path, PathBuf};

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

/// Nome do arquivo arquivado pelo "Zerar scans": a data seguida do índice
/// (`xemonitor-scans-2026-12-08.1.log`) — nunca sobrescreve um existente.
pub fn scans_archive_name(date: &str, index: u32) -> String {
    format!("{}{}.{}.log", SCANS_LOG_PREFIX, date, index)
}

/// Próximo índice livre de arquivamento para a data informada.
pub fn next_archive_index(dir: &Path, date: &str) -> u32 {
    let prefix = format!("{}{}.", SCANS_LOG_PREFIX, date);
    let mut max = 0;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(rest) = name.strip_prefix(&prefix) else { continue };
            if let Some(num) = rest.strip_suffix(".log") {
                if let Ok(n) = num.parse::<u32>() {
                    max = max.max(n);
                }
            }
        }
    }
    max + 1
}

/// Extrai só os códigos de um texto de scans (remove o prefixo `[HH:MM:SS] `).
/// Linhas sem o prefixo de hora não são scans e são descartadas — evita jogar
/// lixo (linha parcial, cabeçalho) na exportação.
pub fn scan_codes_from_text(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix('[')?;
            let pos = rest.find("] ")?;
            let code = rest[pos + 2..].trim();
            if code.is_empty() {
                None
            } else {
                Some(code.to_string())
            }
        })
        .collect()
}

/// Arquivos de scans do diretório: `(data, segmento)`, com segmento = índice do
/// arquivo (`"1"`, `"2"`...) ou `"atual"`. Ordenado por data/segmento — os
/// arquivados vêm antes do atual do mesmo dia.
pub fn list_scans_files(dir: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(rest) = name.strip_prefix(SCANS_LOG_PREFIX) else { continue };
            let Some(rest) = rest.strip_suffix(".log") else { continue };
            let mut parts = rest.splitn(2, '.');
            let date = parts.next().unwrap_or("");
            if date.len() != 10 || !date.chars().all(|c| c.is_ascii_digit() || c == '-') {
                continue;
            }
            let seg = match parts.next() {
                Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => n.to_string(),
                _ => "atual".to_string(),
            };
            out.push((date.to_string(), seg));
        }
    }
    out.sort_by(|a, b| segment_key(a).cmp(&segment_key(b)));
    out
}

fn segment_key(item: &(String, String)) -> (&str, u8, u32) {
    let (date, seg) = item;
    let (rank, num) = if seg == "atual" {
        (1u8, 0u32)
    } else {
        (0u8, seg.parse::<u32>().unwrap_or(0))
    };
    (date, rank, num)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dated_log_name_format() {
        assert_eq!(dated_log_name("2026-12-03"), "xemonitor-2026-12-03.log");
    }

    #[test]
    fn archive_name_numbers_after_the_date() {
        assert_eq!(
            scans_archive_name("2026-12-08", 1),
            "xemonitor-scans-2026-12-08.1.log"
        );
        assert_eq!(
            scans_archive_name("2026-12-08", 12),
            "xemonitor-scans-2026-12-08.12.log"
        );
    }

    #[test]
    fn next_archive_index_skips_existing() {
        let dir = std::env::temp_dir().join(format!("xemon-scanidx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(next_archive_index(&dir, "2026-12-08"), 1);
        std::fs::write(dir.join("xemonitor-scans-2026-12-08.1.log"), "").unwrap();
        std::fs::write(dir.join("xemonitor-scans-2026-12-08.2.log"), "").unwrap();
        assert_eq!(next_archive_index(&dir, "2026-12-08"), 3);
        // Outro dia não interfere.
        std::fs::write(dir.join("xemonitor-scans-2026-12-09.7.log"), "").unwrap();
        assert_eq!(next_archive_index(&dir, "2026-12-08"), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_codes_drop_timestamps() {
        let text = "[18:30:01] 7898405966679\n[18:30:02] 6971695581003\n\n18:40 sem prefixo\n";
        assert_eq!(
            scan_codes_from_text(text),
            vec!["7898405966679".to_string(), "6971695581003".to_string()]
        );
        assert!(scan_codes_from_text("").is_empty());
        // Repetição de código é preservada (cada leitura física conta).
        assert_eq!(
            scan_codes_from_text("[01:00:00] 42\n[01:00:09] 42\n"),
            vec!["42".to_string(), "42".to_string()]
        );
    }

    #[test]
    fn list_scans_finds_day_and_archives_in_order() {
        let dir = std::env::temp_dir().join(format!("xemon-scanlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("xemonitor-scans-2026-12-09.log"), "[01:02:03] 1\n").unwrap();
        std::fs::write(dir.join("xemonitor-scans-2026-12-08.2.log"), "[01:02:03] 2\n").unwrap();
        std::fs::write(dir.join("xemonitor-scans-2026-12-08.1.log"), "[01:02:03] 3\n").unwrap();
        std::fs::write(dir.join("xemonitor-scans-2026-12-08.log"), "[01:02:03] 4\n").unwrap();
        std::fs::write(dir.join("xemonitor-2026-12-08.log"), "lixo\n").unwrap();
        std::fs::write(dir.join("outro.txt"), "").unwrap();
        let names: Vec<String> = list_scans_files(&dir)
            .into_iter()
            .map(|(d, n)| format!("{d}/{n}"))
            .collect();
        assert_eq!(
            names,
            vec![
                "2026-12-08/1".to_string(),
                "2026-12-08/2".to_string(),
                "2026-12-08/atual".to_string(),
                "2026-12-09/atual".to_string(),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
