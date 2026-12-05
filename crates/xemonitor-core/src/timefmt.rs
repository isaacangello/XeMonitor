//! Formatação de tempo sem dependências externas (UTC, igual ao Zig que usava
//! `std.time.epoch` — conversão direta de epoch para civil).

use std::time::{SystemTime, UNIX_EPOCH};

/// (secs desde epoch, millis do segundo atual).
pub fn unix_now() -> (i64, u32) {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_millis()),
        Err(e) => {
            // Relógio antes do epoch: usa zero (relogio indisponível).
            let _ = e;
            (0, 0)
        }
    }
}

/// Millis desde epoch (payload SSE).
pub fn now_millis() -> i64 {
    let (secs, millis) = unix_now();
    secs * 1000 + millis as i64
}

/// Data de hoje "YYYY-MM-DD" (UTC).
pub fn today_date() -> String {
    let (secs, _) = unix_now();
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// "[HH:MM:SS.mmm] " — prefixo de cada linha de log.
pub fn timestamp_str() -> String {
    let (secs, millis) = unix_now();
    let sod = secs.rem_euclid(86_400);
    format!(
        "[{:02}:{:02}:{:02}.{:03}] ",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60,
        millis
    )
}

/// Howard Hinnant `civil_from_days` — dias desde 1970-01-01 -> (ano, mês, dia).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_epoch() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2026-12-01 = 20788 dias desde epoch (1970-01-01).
        assert_eq!(civil_from_days(20_788), (2026, 12, 1));
    }

    #[test]
    fn timestamp_shape() {
        let ts = timestamp_str();
        assert!(ts.starts_with('[') && ts.ends_with("] "));
        assert_eq!(ts.len(), 15);
    }
}
