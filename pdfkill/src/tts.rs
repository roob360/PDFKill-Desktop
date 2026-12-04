//! Baca nyaring: teks halaman dibacakan suara bawaan Windows (System.Speech lewat PowerShell),
//! lalu lanjut ke halaman berikutnya sampai habis atau dihentikan. Halaman pindaian tanpa
//! lapisan teks dilewati; kualitas suara Indonesia bergantung pada perangkat.

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};

use crate::viewer::Viewer;

const NO_WINDOW: u32 = 0x0800_0000;
const SCRIPT: &str = "[Console]::InputEncoding = New-Object System.Text.UTF8Encoding $false; Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak([Console]::In.ReadToEnd())";

pub struct Reading {
    child: Child,
    pub page: usize,
}

impl Drop for Reading {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn speak(text: &str) -> Result<Child, String> {
    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Suara sistem tidak bisa dijalankan: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    Ok(child)
}

impl Viewer {
    fn page_text(&self, page: usize) -> Option<String> {
        let project = self.project.as_ref()?;
        let pdf = hayro::hayro_syntax::Pdf::new(project.pdf.clone()).ok()?;
        let pages = pdf.pages();
        let content = crate::extract::page_content(
            pages.get(page)?,
            &hayro::hayro_interpret::InterpreterCache::new(),
            &hayro::hayro_interpret::InterpreterSettings::default(),
        );
        let (text, _) = crate::extract::plain_text(&content.chars);
        let text: String = text.into_iter().collect();
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    }

    /// Mulai dari halaman yang dilihat, atau hentikan bila sedang membaca.
    pub(crate) fn toggle_read_aloud(&mut self) {
        if self.reading.take().is_some() {
            self.toast("Baca nyaring dihentikan".into(), false);
            return;
        }
        let start = self.page_at(self.center.1);
        self.read_from(start);
    }

    fn read_from(&mut self, from: usize) {
        for page in from..self.sizes.len() {
            let Some(text) = self.page_text(page) else {
                continue;
            };
            match speak(&text) {
                Ok(child) => {
                    self.reading = Some(Reading { child, page });
                    if page != from || page != self.page_at(self.center.1) {
                        self.go_to(page);
                    }
                    if page == from {
                        self.toast(format!("Membaca halaman {}", page + 1), false);
                    }
                }
                Err(error) => self.toast(error, false),
            }
            return;
        }
        self.reading = None;
        self.toast(
            "Tidak ada teks untuk dibacakan (halaman pindaian perlu OCR dulu)".into(),
            false,
        );
    }

    /// Tiap bingkai: bila halaman selesai dibacakan, lanjut ke berikutnya.
    pub(crate) fn tick_read_aloud(&mut self, ctx: &eframe::egui::Context) {
        let Some(reading) = &mut self.reading else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
        if reading.child.try_wait().ok().flatten().is_none() {
            return;
        }
        let next = reading.page + 1;
        self.reading = None;
        if next < self.sizes.len() {
            self.read_from(next);
        } else {
            self.toast("Selesai dibacakan".into(), false);
        }
    }
}

#[cfg(test)]
mod tests {
    /// Butuh suara dan speaker: `cargo test speaks -- --ignored`.
    #[test]
    #[ignore = "membunyikan suara"]
    fn speaks_and_exits_cleanly() {
        let mut child = super::speak("Tes baca nyaring.").unwrap();
        assert!(child.wait().unwrap().success());
    }
}
