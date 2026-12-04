//! Skrip batch dan mode tanpa jendela. Satu perintah per baris JSON:
//! `{"id": "file.open", "params": {"path": "D:/gambar.pdf"}}`. Baris kosong dan yang
//! diawali `#` dilewati. Hasil tiap perintah dicetak satu baris `{ok, result|error}`.
//!
//! - `pdfkill --perintah skrip BERKAS` menjalankannya terhadap jendela yang sudah terbuka.
//! - `pdfkill --tanpa-jendela BERKAS` menjalankannya di proses ini tanpa membuka jendela,
//!   untuk pemrosesan massal (OCR, ekspor) dari terminal atau penjadwal tugas.
//!
//! Berhenti pada galat pertama kecuali ada `--lanjut`; kode keluar tidak nol bila ada galat.

use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

use crate::viewer::Viewer;

/// Batas menunggu dokumen siap atau proses latar selesai.
const WAIT: Duration = Duration::from_secs(600);

/// Uraikan skrip: daftar (id, params).
pub fn parse(text: &str) -> Result<Vec<(String, Value)>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let value: Value =
            serde_json::from_str(line).map_err(|e| format!("Baris {}: {e}", n + 1))?;
        let id = value["id"]
            .as_str()
            .ok_or_else(|| format!("Baris {}: id wajib", n + 1))?;
        out.push((id.to_owned(), value["params"].clone()));
    }
    Ok(out)
}

fn report(result: &Result<Value, String>) {
    let line = match result {
        Ok(result) => json!({ "ok": true, "result": result }),
        Err(error) => json!({ "ok": false, "error": error }),
    };
    println!("{line}");
}

/// Jalankan `script` terhadap jendela yang terbuka. `keep_going` = terus setelah galat.
pub fn run_remote(script: &str, keep_going: bool) -> Result<(), String> {
    let info = crate::control::info_path()?;
    let mut failed = 0;
    for (id, params) in parse(script)? {
        let result = crate::control::call(&info, &id, &params);
        report(&result);
        if result.is_err() {
            failed += 1;
            if !keep_going {
                break;
            }
        }
    }
    finish(failed)
}

fn finish(failed: usize) -> Result<(), String> {
    match failed {
        0 => Ok(()),
        n => Err(format!("{n} perintah gagal")),
    }
}

/// Jalankan `script` di proses ini tanpa jendela; `file` dibuka lebih dulu bila ada.
pub fn run_headless(
    script: &str,
    file: Option<std::path::PathBuf>,
    keep_going: bool,
) -> Result<(), String> {
    let commands = parse(script)?;
    let ctx = egui::Context::default();
    let mut viewer = Viewer::new(ctx.clone(), None);
    let mut failed = 0;
    let mut steps: Vec<(String, Value)> = Vec::new();
    if let Some(file) = file {
        steps.push(("file.open".into(), json!({ "path": file })));
    }
    steps.extend(commands);
    for (id, params) in steps {
        let mut result = viewer.execute(&id, &params);
        if result.is_ok()
            && let Err(error) = settle(&mut viewer, &ctx, &id)
        {
            result = Err(error);
        }
        report(&result);
        if result.is_err() {
            failed += 1;
            if !keep_going {
                break;
            }
        }
    }
    finish(failed)
}

/// Tunggu pekerja latar: dokumen yang baru dibuka sampai ukurannya diketahui, dan proses
/// latar sampai selesai.
fn settle(viewer: &mut Viewer, ctx: &egui::Context, id: &str) -> Result<(), String> {
    let start = Instant::now();
    loop {
        viewer.pump(ctx);
        let opening = id == "file.open" && !viewer.open_replied() && viewer.error.is_none();
        if !opening && viewer.task.is_none() {
            break;
        }
        if start.elapsed() > WAIT {
            return Err("Waktu habis menunggu proses selesai".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    match (&viewer.error, id) {
        (Some(error), "file.open") => Err(error.clone()),
        (None, "file.open") if viewer.sizes.is_empty() => {
            Err("PDF tidak punya halaman yang bisa dibaca (berkas rusak atau terpotong?)".into())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_lines_become_commands() {
        let text = "# komentar\n\n{\"id\":\"app.state\"}\n{\"id\":\"view.page\",\"params\":{\"page\":2}}\n";
        let list = parse(text).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].0, "view.page");
        assert_eq!(list[1].1["page"], 2);
        assert!(parse("{\"params\":{}}").is_err());
        assert!(parse("bukan json").is_err());
    }
}
