//! xemonitor-core — código compartilhado entre os binários Rust do XeMonitor.
//!
//! Porta de `src/paths.zig` (diretório de config), do logger datado de
//! `src/main.zig` e da serial crua (termios + DTR/RTS) de `src/bridge.zig` /
//! `src/main.zig`. Sem dependências além de `libc`.

pub mod lang;
pub mod logx;
pub mod paths;
#[cfg(unix)]
pub mod serial;
pub mod timefmt;
