//! Logger do xemonitor (porta de `logPrint` de `src/main.zig`).
//!
//! - stderr: cada linha prefixada com "[HH:MM:SS.mmm] ".
//! - arquivo datado `xemonitor-YYYY-MM-DD.log` no diretório de config, em
//!   append, com prefixo de linha "[HH:MM:SS.mmm] cmd_stdout: " (paridade com
//!   o comportamento legado do Zig).
//! - rotação por dia: a cada escrita verifica a data; na virada abre novo
//!   arquivo.
//!
//! Semântica de `line_start` igual ao Zig: a passada de stderr atualiza o
//! estado global; a passada do arquivo recomeça do início da msg com esse
//! estado já atualizado (bug-compatível de propósito).

use crate::paths;
use crate::timefmt;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

struct LogState {
    file: Option<File>,
    /// Data (YYYY-MM-DD) do arquivo aberto; vazia = ainda não aberto.
    date: String,
    line_start: bool,
}

pub struct Logger {
    dir: PathBuf,
    state: Mutex<LogState>,
}

impl Logger {
    fn new() -> Logger {
        let dir = paths::config_dir();
        let mut state = LogState { file: None, date: String::new(), line_start: true };
        open_today(&dir, &mut state);
        Logger { dir, state: Mutex::new(state) }
    }

    /// Caminho do arquivo de log de hoje (para a mensagem inicial do cliente).
    pub fn log_path(&self) -> String {
        let date = timefmt::today_date();
        self.dir
            .join(paths::dated_log_name(&date))
            .to_string_lossy()
            .into_owned()
    }

    /// Escreve a mensagem (stderr + arquivo datado).
    pub fn print(&self, msg: &str) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());

        // ---- passada stderr ----
        let mut out = String::with_capacity(msg.len() + 32);
        let mut at = state.line_start;
        for ch in msg.chars() {
            if at {
                out.push_str(&timefmt::timestamp_str());
                at = false;
            }
            out.push(ch);
            if ch == '\n' {
                at = true;
            }
        }
        state.line_start = if msg.is_empty() { state.line_start } else { msg.ends_with('\n') };
        {
            let stderr = std::io::stderr();
            let mut lock = stderr.lock();
            let _ = lock.write_all(out.as_bytes());
            let _ = lock.flush();
        }

        // ---- arquivo datado (rotação por dia) ----
        let today = timefmt::today_date();
        if today.len() < 10 {
            return; // relógio indisponível: mantém arquivo atual
        }
        if state.date != today {
            open_today(&self.dir, &mut state);
        }
        let line_start = state.line_start;
        let Some(file) = state.file.as_mut() else { return };

        let mut f_out = String::with_capacity(msg.len() + 48);
        let mut at = line_start;
        for ch in msg.chars() {
            if at {
                f_out.push_str(&timefmt::timestamp_str());
                f_out.push_str("cmd_stdout: ");
                at = false;
            }
            f_out.push(ch);
            if ch == '\n' {
                at = true;
            }
        }
        let _ = file.write_all(f_out.as_bytes());
        let _ = file.flush();
    }
}

fn open_today(dir: &PathBuf, state: &mut LogState) {
    let date = timefmt::today_date();
    if date.len() < 10 {
        return;
    }
    state.file = None;
    state.date = date.clone();
    let path = dir.join(paths::dated_log_name(&date));
    state.file = OpenOptions::new().create(true).append(true).open(path).ok();
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Inicializa o logger global (idempotente) e retorna o caminho do log de hoje.
pub fn init() -> String {
    let logger = LOGGER.get_or_init(Logger::new);
    logger.log_path()
}

/// Loga via logger global; antes da init, escreve só no stderr.
pub fn log(msg: &str) {
    match LOGGER.get() {
        Some(l) => l.print(msg),
        None => {
            let stderr = std::io::stderr();
            let mut lock = stderr.lock();
            let _ = lock.write_all(msg.as_bytes());
            let _ = lock.flush();
        }
    }
}

/// Atalho formatado: `logf!("x = {}", x)`.
#[macro_export]
macro_rules! logf {
    ($($arg:tt)*) => {
        $crate::logx::log(&format!($($arg)*))
    };
}
