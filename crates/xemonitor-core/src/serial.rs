//! Serial crua via libc (Linux) — porta de `configureSerial`/`openSerial` do
//! `src/bridge.zig` e de `openAndConfigureSerial` de `src/main.zig`.
//!
//! Requisitos de hardware (ver docs/KNOWN_ISSUES.md — NÃO remover):
//! - abre com O_NONBLOCK para não travar no carrier detect do ch341;
//! - termios raw 8N1 sem handshake, VMIN=0 / VTIME=50;
//! - TIOCMBIS (0x5416) com DTR|RTS **após** o tcsetattr — 0x5417 é TIOCMBIC
//!   (clear) e deixa o Honeywell 1900 mudo;
//! - espera de **1 s** entre o TIOCMBIS e o uso (driver ch341 aplica as modem
//!   lines com atraso — KNOWN_ISSUES #38: 200ms deixa o leitor mudo);
//! - TIOCMGET (0x5415) apenas confirma (no vhci_hcd é cosmético).

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::time::Duration;

use crate::timefmt;
use crate::logf;

const TIOCM_DTR: libc::c_int = 0x002;
const TIOCM_RTS: libc::c_int = 0x004;
const TIOCM_CTS: libc::c_int = 0x020;
// libc::ioctl: glibc pede request c_ulong; musl c_int (mesmo valor 0x541x).
#[cfg(target_env = "musl")]
const TIOCMGET: libc::c_int = 0x5415;
#[cfg(target_env = "musl")]
const TIOCMBIS: libc::c_int = 0x5416; // set bits — NÃO usar 0x5417 (TIOCMBIC)
#[cfg(not(target_env = "musl"))]
const TIOCMGET: libc::c_ulong = 0x5415;
#[cfg(not(target_env = "musl"))]
const TIOCMBIS: libc::c_ulong = 0x5416; // set bits — NÃO usar 0x5417 (TIOCMBIC)

const CODE_MAX: usize = 256;
pub const DEFAULT_BAUD: u32 = 115_200;
pub const SERIAL_DEFAULT: &str = "/dev/ttyUSB0";

/// Erros na abertura serial (paridade com os erros do Zig).
#[derive(Debug)]
pub enum SerialError {
    /// Device não existe (FileNotFound do Zig).
    NotFound,
    /// TIOCMBIS falhou e o device não é PTY (ModemControlFailed do Zig).
    ModemControlFailed,
    /// Outras falhas de open/config.
    Io(io::Error),
}

impl std::fmt::Display for SerialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SerialError::NotFound => write!(f, "FileNotFound"),
            SerialError::ModemControlFailed => write!(f, "ModemControlFailed"),
            SerialError::Io(e) => write!(f, "{}", e),
        }
    }
}

/// Porta serial aberta e configurada (fd com O_NONBLOCK removido).
pub struct SerialPort {
    fd: RawFd,
}

impl Drop for SerialPort {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

impl AsRawFd for SerialPort {
    fn as_raw_fd(&self) -> RawFd {
        self.fd
    }
}

/// Mapeia baud para a constante B* do kernel; None -> BOTHER (valor cru).
fn baud_constant(baud: u32) -> Option<libc::speed_t> {
    Some(match baud {
        0 => libc::B0,
        50 => libc::B50,
        75 => libc::B75,
        110 => libc::B110,
        134 => libc::B134,
        150 => libc::B150,
        200 => libc::B200,
        300 => libc::B300,
        600 => libc::B600,
        1200 => libc::B1200,
        1800 => libc::B1800,
        2400 => libc::B2400,
        4800 => libc::B4800,
        9600 => libc::B9600,
        19_200 => libc::B19200,
        38_400 => libc::B38400,
        57_600 => libc::B57600,
        115_200 => libc::B115200,
        230_400 => libc::B230400,
        460_800 => libc::B460800,
        500_000 => libc::B500000,
        576_000 => libc::B576000,
        921_600 => libc::B921600,
        1_000_000 => libc::B1000000,
        1_152_000 => libc::B1152000,
        1_500_000 => libc::B1500000,
        2_000_000 => libc::B2000000,
        2_500_000 => libc::B2500000,
        3_000_000 => libc::B3000000,
        3_500_000 => libc::B3500000,
        4_000_000 => libc::B4000000,
        _ => return None,
    })
}

/// Abre e configura a porta serial (bloqueante no retorno).
///
/// `require_modem_lines=true` (cliente em serial direta): TIOCMBIS que falhar
/// é erro, exceto em `/dev/pts/*` (PTY não expõe modem lines — teste PTY).
/// `false` (bridge): falha é apenas warning.
pub fn open_serial(path: &str, baud: u32, require_modem_lines: bool) -> Result<SerialPort, SerialError> {
    let c_path = CString::new(path).map_err(|_| SerialError::NotFound)?;
    // O_NONBLOCK evita travar no carrier detect (DCD) do ch341; removido após
    // configurar o tty e estabilizar DTR/RTS.
    let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK) };
    if fd < 0 {
        return Err(SerialError::NotFound);
    }

    let result = configure(fd, baud, path, require_modem_lines);
    if let Err(err) = result {
        unsafe { libc::close(fd) };
        return Err(err);
    }

    // Remove O_NONBLOCK para o read() voltar a usar VMIN/VTIME normalmente.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) < 0 {
            libc::close(fd);
            return Err(SerialError::Io(std::io::Error::last_os_error()));
        }
    }

    Ok(SerialPort { fd })
}

fn configure(fd: RawFd, baud: u32, path: &str, require_modem_lines: bool) -> Result<(), SerialError> {
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) != 0 {
            return Err(SerialError::Io(std::io::Error::last_os_error()));
        }

        // iflag: raw, sem conversões.
        t.c_iflag &= !(libc::BRKINT | libc::INPCK | libc::ISTRIP | libc::IXON | libc::IXOFF
            | libc::IXANY | libc::IGNBRK | libc::INLCR | libc::IGNCR | libc::ICRNL);
        // oflag: sem pós-processamento.
        t.c_oflag &= !libc::OPOST;
        // cflag: 8N1, sem handshake, clock local.
        t.c_cflag &= !(libc::CSIZE | libc::PARENB | libc::CSTOPB | libc::CRTSCTS);
        t.c_cflag |= libc::CS8 | libc::CREAD | libc::CLOCAL;
        // lflag: sem linha canônica/eco/sinais.
        t.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ECHOE | libc::ECHOK | libc::ECHONL
            | libc::ISIG | libc::IEXTEN);

        // VMIN=0: retorna ao expirar VTIME mesmo sem dados.
        // VTIME=50: 50 × 100ms = 5s de silêncio -> n=0 -> keep-alive DTR/RTS.
        t.c_cc[libc::VMIN as usize] = 0;
        t.c_cc[libc::VTIME as usize] = 50;

        // Baud: constante B* quando mapeada; senão BOTHER com valor cru.
        match baud_constant(baud) {
            Some(b) => {
                libc::cfsetispeed(&mut t, b);
                libc::cfsetospeed(&mut t, b);
            }
            None => {
                const CBAUD: libc::tcflag_t = 0o010017;
                const CBAUDEX: libc::tcflag_t = 0o010000;
                const BOTHER: libc::tcflag_t = 0o010000;
                t.c_cflag &= !(CBAUD | CBAUDEX);
                t.c_cflag |= BOTHER;
                // musl nomeia os campos com duplo underscore
                #[cfg(target_env = "musl")]
                {
                    t.__c_ispeed = baud;
                    t.__c_ospeed = baud;
                }
                #[cfg(not(target_env = "musl"))]
                {
                    t.c_ispeed = baud;
                    t.c_ospeed = baud;
                }
            }
        }

        if libc::tcsetattr(fd, libc::TCSAFLUSH, &t) != 0 {
            return Err(SerialError::Io(std::io::Error::last_os_error()));
        }
        libc::tcflush(fd, libc::TCIOFLUSH);

        // ---- DTR+RTS obrigatórios (Honeywell 1900 só transmite com ambos) ----
        let dtr_rts: libc::c_int = TIOCM_DTR | TIOCM_RTS;
        if libc::ioctl(fd, TIOCMBIS, &dtr_rts) != 0 {
            if require_modem_lines {
                if path.starts_with("/dev/pts/") {
                    // PTY não expõe modem lines (teste PTY segue sem hardware).
                    logf!("[debug] PTY has no DTR+RTS modem lines: '{}'\n", path);
                    return Ok(());
                }
                // No CH341 físico o ioctl é requisito: falhar aqui evita
                // anunciar pronto e depois ler zero bytes.
                return Err(SerialError::ModemControlFailed);
            }
            logf!("[bridge] warning: failed to assert DTR+RTS (ioctl TIOCMBIS err={})\n", std::io::Error::last_os_error());
            return Ok(());
        }

        // Driver ch341 aplica as modem lines com atraso; sem esse sleep o
        // scanner fica mudo. A receita validada da KNOWN_ISSUES #38 (2026-12-06)
        // Exige **1s**: 200ms (o valor antigo da #2) é insuficiente em alguns
        // estados do ch341 e deixa o Honeywell transmitindo zero bytes.
        // O valor antigo ficou meses no Zig e regrediu na portagem Rust.
        std::thread::sleep(Duration::from_millis(1000));

        // Confirmação via TIOCMGET (cosmética no vhci_hcd — KNOWN_ISSUES #5b).
        let mut status: libc::c_int = 0;
        if libc::ioctl(fd, TIOCMGET, &mut status) == 0 {
            let dtr_set = (status & TIOCM_DTR) != 0;
            let rts_set = (status & TIOCM_RTS) != 0;
            if dtr_set && rts_set {
                logf!("[bridge] DTR+RTS: ok (status=0x{:x})\n", status);
            } else {
                logf!(
                    "[bridge] warning: DTR+RTS nao confirmados (status=0x{:x}); o driver pode nao suportar ioctl de modem lines (cdc_acm?). Tente: sudo modprobe ch341\n",
                    status
                );
            }
        } else {
            logf!("[bridge] warning: TIOCMGET falhou (driver nao suporta modem lines?)\n");
        }
        let _ = TIOCM_CTS;
    }
    Ok(())
}

impl SerialPort {
    /// Lê 1 byte (bloqueante; VTIME produz n=0 no silêncio -> `Err(UnexpectedEof)`).
    /// O cliente trata como "reconectar" (paridade com o Zig, que devolvia
    /// error.EndOfStream para n==0).
    pub fn read_byte(&self) -> io::Result<u8> {
        let mut byte = [0u8; 1];
        loop {
            let n = unsafe { libc::read(self.fd, byte.as_mut_ptr() as *mut libc::c_void, 1) };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "serial timeout"));
            }
            return Ok(byte[0]);
        }
    }
}

/// Auto-detecta o device USB-serial (ordem do bridge Zig):
/// 1) /dev/serial/by-id/*  2) /dev/ttyUSB*  3) /dev/ttyACM*  4) /dev/ttyUSB0.
pub fn auto_detect_serial() -> String {
    use std::path::Path;

    let can_open = |p: &Path| -> bool {
        let c = match CString::new(p.as_os_str().to_string_lossy().as_bytes()) {
            Ok(c) => c,
            Err(_) => return false,
        };
        let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK) };
        if fd >= 0 {
            unsafe { libc::close(fd) };
            true
        } else {
            false
        }
    };

    // 1) by-id: symlinks do udev (mais estáveis entre reboots).
    let by_id = Path::new("/dev/serial/by-id");
    if by_id.is_dir() {
        if let Ok(entries) = std::fs::read_dir(by_id) {
            let mut names: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            names.sort();
            for p in names {
                if p.is_symlink() && can_open(&p) {
                    return p.to_string_lossy().into_owned();
                }
            }
        }
    }

    // 2 + 3) /dev: ttyUSB* e ttyACM*.
    if let Ok(entries) = std::fs::read_dir("/dev") {
        let mut names: Vec<_> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (n.starts_with("ttyUSB") || n.starts_with("ttyACM")) && can_open(p)
            })
            .collect();
        names.sort();
        if let Some(p) = names.into_iter().next() {
            return p.to_string_lossy().into_owned();
        }
    }

    // 4) fallback final.
    SERIAL_DEFAULT.to_string()
}

/// Linha completa a partir de bytes seriais: acumula até \r ou \n e devolve
/// "payload\r\n" (paridade com serialReaderTask do bridge). `state` é o buffer
/// de linha do chamador; retorna None quando a linha ainda não fechou.
pub struct LineAssembler {
    buf: [u8; CODE_MAX + 2],
    len: usize,
}

impl LineAssembler {
    pub fn new() -> LineAssembler {
        LineAssembler { buf: [0; CODE_MAX + 2], len: 0 }
    }

    /// Alimenta um chunk; retorna as linhas completas ("code\r\n") fechadas
    /// por esse chunk, na ordem.
    pub fn feed(&mut self, data: &[u8], out: &mut Vec<Vec<u8>>) {
        for &b in data {
            if b == b'\r' || b == b'\n' {
                if self.len > 0 {
                    self.buf[self.len] = b'\r';
                    self.buf[self.len + 1] = b'\n';
                    out.push(self.buf[..self.len + 2].to_vec());
                    self.len = 0;
                }
            } else if self.len < CODE_MAX {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
    }
}

/// Log de verificação de data (usado pelo logger para depuração de rotação).
#[allow(dead_code)]
fn today() -> String {
    timefmt::today_date()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembler_partial_chunks() {
        let mut asm = LineAssembler::new();
        let mut lines = Vec::new();
        asm.feed(b"7898", &mut lines);
        assert!(lines.is_empty());
        asm.feed(b"773920105", &mut lines);
        assert!(lines.is_empty());
        asm.feed(b"\r\n", &mut lines);
        assert_eq!(lines, vec![b"7898773920105\r\n".to_vec()]);
    }

    #[test]
    fn assembler_multiple_lines_one_chunk() {
        let mut asm = LineAssembler::new();
        let mut lines = Vec::new();
        asm.feed(b"ABC\r\nDEF\n", &mut lines);
        assert_eq!(lines, vec![b"ABC\r\n".to_vec(), b"DEF\r\n".to_vec()]);
    }

    #[test]
    fn assembler_drops_empty_lines() {
        let mut asm = LineAssembler::new();
        let mut lines = Vec::new();
        asm.feed(b"\r\n\r\n", &mut lines);
        assert!(lines.is_empty());
    }

    #[test]
    fn assembler_overflow_is_clamped() {
        let mut asm = LineAssembler::new();
        let mut lines = Vec::new();
        let long: Vec<u8> = (0..600).map(|i| b'0' + (i % 10) as u8).collect();
        asm.feed(&long, &mut lines);
        asm.feed(b"\r\n", &mut lines);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), CODE_MAX + 2);
    }
}
