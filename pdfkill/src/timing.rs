//! Catatan waktu mulai, khusus pengukuran (`PDFKILL_WAKTU`). Ditulis ke stderr sebagai
//! `tahap <milidetik sejak 1970>`; skrip pengukur menghitung selisih dari saat proses dijalankan.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("PDFKILL_WAKTU").is_some())
}

pub fn mark(stage: &str) {
    if enabled() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        eprintln!("{stage} {}", now.as_millis());
    }
}
