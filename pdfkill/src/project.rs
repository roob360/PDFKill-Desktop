//! Proyek takeoff dalam berkas `.pkp`, kompatibel dengan aplikasi lama.
//!
//! Bagian yang belum diporting (anotasi, progres, RAB) dibawa apa adanya.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::mapping::{self, Mapping};
use crate::markup::{self, Markup};
use crate::pkp;
use crate::progress::{self, Progress};
use crate::takeoff::{Data, Takeoff};

/// Isi PDF bersama: dipakai thread render dan saat menyimpan.
pub type Bytes = Arc<Vec<u8>>;

pub struct Opened {
    /// Dokumen JSON proyek asli; `Value::Null` untuk PDF biasa.
    source: Value,
    pub takeoff: Takeoff,
    pub progress: Progress,
    pub markup: Markup,
    pub mapping: Mapping,
    /// Nomor dan judul lembar; bagian `lembar` hanya dikenal versi Rust.
    pub sheets: crate::sheets::Data,
    /// Naik tiap lembar diubah (tanpa riwayat urungkan).
    pub sheets_rev: u64,
    pub pdf: Bytes,
    /// Berkas `.pkp` yang ditimpa saat menyimpan.
    pub path: Option<PathBuf>,
    /// Berkas yang dibuka (PDF atau `.pkp`).
    pub source_path: PathBuf,
    /// Revisi takeoff yang sudah tersimpan.
    saved: u64,
    /// Susunan halaman berubah dan belum tertulis ke berkas PDF mana pun.
    pub pdf_changed: bool,
    /// Isinya sudah dibuka dari PDF bersandi; berkas asalnya tidak boleh ditimpa.
    pub decrypted: bool,
}

pub fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pkp"))
}

impl Opened {
    /// Baca PDF atau `.pkp`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if !is_project(path) {
            return Ok(Self {
                source: Value::Null,
                takeoff: Takeoff::default(),
                progress: Progress::default(),
                markup: Markup::default(),
                mapping: Mapping::default(),
                sheets: Default::default(),
                sheets_rev: 0,
                pdf: Arc::new(bytes),
                path: None,
                source_path: path.to_owned(),
                saved: 0,
                pdf_changed: false,
                decrypted: false,
            });
        }
        let project = pkp::decode(&bytes)?;
        let data: Data = match project.data.get("takeoff") {
            Some(takeoff) => serde_json::from_value(takeoff.clone())
                .map_err(|e| format!("Isi takeoff tidak terbaca: {e}"))?,
            None => return Err("Isi proyek tidak lengkap.".into()),
        };
        let marks: progress::Data = match project.data.get("progress") {
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|e| format!("Isi progres tidak terbaca: {e}"))?,
            None => progress::Data::default(),
        };
        let notes = project
            .data
            .get("annotations")
            .map_or_else(markup::Data::default, markup::Data::from_project);
        let spots: mapping::Data = match project.data.get("testing") {
            Some(value) => serde_json::from_value(value.clone())
                .map_err(|e| format!("Isi mapping uji tidak terbaca: {e}"))?,
            None => mapping::Data::default(),
        };
        let sheets_in = match project.data.get("lembar") {
            Some(value) => serde_json::from_value(json!({ "sheets": value }))
                .map_err(|e| format!("Isi lembar tidak terbaca: {e}"))?,
            None => crate::sheets::Data::default(),
        };
        Ok(Self {
            mapping: Mapping::new(spots),
            sheets: sheets_in,
            sheets_rev: 0,
            source: project.data,
            takeoff: Takeoff::new(data),
            progress: Progress::new(marks),
            markup: Markup::new(notes),
            pdf: Arc::new(project.pdf),
            path: Some(path.to_owned()),
            source_path: path.to_owned(),
            saved: 0,
            pdf_changed: false,
            decrypted: false,
        })
    }

    /// Dokumen dari byte PDF (mis. sesudah sandinya dibuka); `path` hanya asalnya.
    pub fn from_pdf(pdf: Vec<u8>, path: &Path) -> Self {
        Self {
            source: Value::Null,
            takeoff: Takeoff::default(),
            progress: Progress::default(),
            markup: Markup::default(),
            mapping: Mapping::default(),
            sheets: Default::default(),
            sheets_rev: 0,
            pdf: Arc::new(pdf),
            path: None,
            source_path: path.to_owned(),
            saved: 0,
            pdf_changed: false,
            decrypted: true,
        }
    }

    /// Pasang takeoff dari salinan pemulihan; dianggap belum disimpan.
    pub fn restore(
        &mut self,
        data: Data,
        marks: progress::Data,
        notes: Option<markup::Data>,
        spots: Option<mapping::Data>,
    ) {
        if let Some(spots) = spots {
            self.mapping = Mapping::new(spots);
        }
        self.takeoff = Takeoff::new(data);
        self.progress = Progress::new(marks);
        // Salinan lama belum mencatat markup: yang di berkas dipertahankan.
        if let Some(notes) = notes {
            self.markup = Markup::new(notes);
            self.markup.revision = 1;
        }
        self.saved = u64::MAX;
    }

    /// Nama PDF di dalam proyek, bila tercatat.
    pub fn pdf_name(&self) -> Option<&str> {
        self.source["pdf"]["name"].as_str()
    }

    /// Naik setiap ada perubahan takeoff atau progres.
    pub fn revision(&self) -> u64 {
        self.takeoff
            .revision
            .wrapping_add(self.progress.revision)
            .wrapping_add(self.markup.revision)
            .wrapping_add(self.mapping.revision)
            .wrapping_add(self.sheets_rev)
    }

    pub fn dirty(&self) -> bool {
        self.revision() != self.saved
    }

    pub fn can_undo(&self) -> bool {
        self.takeoff.can_undo()
            || self.progress.can_undo()
            || self.markup.can_undo()
            || self.mapping.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.takeoff.redo_order().is_some()
            || self.progress.redo_order().is_some()
            || self.markup.redo_order().is_some()
            || self.mapping.redo_order().is_some()
    }

    /// Urungkan langkah paling baru: takeoff, progres, atau markup.
    pub fn undo(&mut self) -> Option<&'static str> {
        let orders = [
            self.takeoff.undo_order(),
            self.progress.undo_order(),
            self.markup.undo_order(),
            self.mapping.undo_order(),
        ];
        let latest = orders.iter().flatten().max().copied()?;
        match orders.iter().position(|&o| o == Some(latest))? {
            0 => self.takeoff.undo(),
            1 => self.progress.undo(),
            2 => self.markup.undo(),
            _ => self.mapping.undo(),
        }
    }

    /// Ulangi menurut urutan asli: nomor terkecil lebih dulu.
    pub fn redo(&mut self) -> Option<&'static str> {
        let orders = [
            self.takeoff.redo_order(),
            self.progress.redo_order(),
            self.markup.redo_order(),
            self.mapping.redo_order(),
        ];
        let first = orders.iter().flatten().min().copied()?;
        match orders.iter().position(|&o| o == Some(first))? {
            0 => self.takeoff.redo(),
            1 => self.progress.redo(),
            2 => self.markup.redo(),
            _ => self.mapping.redo(),
        }
    }

    /// Susun berkas `.pkp` lengkap.
    pub fn encode(&self, pdf_name: &str, page_count: usize) -> Result<Vec<u8>, String> {
        let mut data = if self.source.is_null() {
            json!({
                "format": "pdfkill-project",
                "version": 5,
                "app": "",
                "savedAt": "",
                "pdf": {},
                "annotations": { "items": [], "show": true, "nextId": 1 },
            })
        } else {
            self.source.clone()
        };
        data["app"] = json!(format!("{} (Rust)", env!("CARGO_PKG_VERSION")));
        data["savedAt"] = json!(iso_time(SystemTime::now()));
        let hash: String = Sha256::digest(self.pdf.as_slice())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        data["pdf"] = json!({ "name": pdf_name, "pages": page_count, "sha256": hash });
        data["takeoff"] = serde_json::to_value(&self.takeoff.data).map_err(|e| e.to_string())?;
        // Bagian progres hanya ditulis bila ada isinya atau sudah ada di berkas asal.
        if !self.progress.is_empty() || data.get("progress").is_some() {
            data["progress"] =
                serde_json::to_value(&self.progress.data).map_err(|e| e.to_string())?;
        }
        // Bagian asal dibiarkan persis selama markup tidak disentuh.
        if self.markup.revision > 0 || data.get("annotations").is_none_or(Value::is_null) {
            data["annotations"] = self.markup.data.to_project();
        }
        if !self.mapping.is_empty() || data.get("testing").is_some() {
            data["testing"] =
                serde_json::to_value(&self.mapping.data).map_err(|e| e.to_string())?;
        }
        if !self.sheets.sheets.is_empty() || data.get("lembar").is_some() {
            data["lembar"] =
                serde_json::to_value(&self.sheets.sheets).map_err(|e| e.to_string())?;
        }
        // Tahap progres baru dikenal mulai versi 6.
        if !self.progress.data.sheets.is_empty() {
            data["version"] = json!(6);
        }
        pkp::encode(&pkp::Project {
            data,
            pdf: self.pdf.to_vec(),
        })
    }

    /// Proyek baru dari yang terbuka: PDF lain dengan takeoff, progres, dan markup yang
    /// disesuaikan.
    #[allow(clippy::too_many_arguments)]
    pub fn variant(
        &self,
        pdf: Vec<u8>,
        takeoff: Data,
        marks: progress::Data,
        notes: markup::Data,
        spots: mapping::Data,
        sheets: crate::sheets::Data,
        pdf_name: &str,
        page_count: usize,
    ) -> Result<Vec<u8>, String> {
        let mut other = self.replaced(pdf, takeoff, marks, notes, spots, sheets);
        other.path = None;
        other.saved = 0;
        other.encode(pdf_name, page_count)
    }

    /// Dokumen yang sama dengan PDF dan data yang sudah disesuaikan (nomor halaman berubah).
    /// Riwayat urungkan kosong dan dianggap belum disimpan.
    pub fn replaced(
        &self,
        pdf: Vec<u8>,
        takeoff: Data,
        marks: progress::Data,
        notes: markup::Data,
        spots: mapping::Data,
        sheets: crate::sheets::Data,
    ) -> Opened {
        let mut markup = Markup::new(notes);
        // Nomor halaman sudah berubah: bagian lama harus ditulis ulang.
        markup.revision = 1;
        Opened {
            source: self.source.clone(),
            takeoff: Takeoff::new(takeoff),
            progress: Progress::new(marks),
            markup,
            mapping: Mapping::new(spots),
            sheets,
            sheets_rev: 0,
            pdf: Arc::new(pdf),
            path: self.path.clone(),
            source_path: self.source_path.clone(),
            saved: u64::MAX,
            pdf_changed: true,
            decrypted: self.decrypted,
        }
    }

    /// PDF sudah tertulis ke `path`. Data takeoff dan sebangsanya baru dianggap tersimpan
    /// bila `data_saved` (PDF biasa tidak membawanya).
    pub fn pdf_written(&mut self, path: &Path, data_saved: bool) {
        self.source_path = path.to_owned();
        self.pdf_changed = false;
        if data_saved {
            self.saved = self.revision();
        }
    }

    /// Tulis ke `path`. Berkas lama baru diganti setelah isi baru tertulis utuh.
    pub fn save(&mut self, path: &Path, pdf_name: &str, page_count: usize) -> Result<(), String> {
        let bytes = self.encode(pdf_name, page_count)?;
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".sementara");
        let temporary = PathBuf::from(temporary);
        std::fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&temporary, path).map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            e.to_string()
        })?;
        self.path = Some(path.to_owned());
        self.saved = self.revision();
        Ok(())
    }
}

/// "2026-11-27T10:15:30.000Z".
pub(crate) fn iso_time(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    // Tanggal dari jumlah hari sejak 1970 (algoritma civil-from-days).
    let z = (seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
        since.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Kind;
    use std::time::Duration;

    fn folder() -> PathBuf {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-proyek");
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn iso_dates() {
        let at = |s: u64| iso_time(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00.000Z");
        assert_eq!(at(1_795_774_530), "2026-11-27T10:15:30.000Z");
    }

    #[test]
    fn pdf_becomes_project_and_reopens() {
        let pdf = folder().join("asal.pdf");
        std::fs::write(&pdf, b"%PDF-1.7 isi").unwrap();
        let mut opened = Opened::load(&pdf).unwrap();
        assert!(!opened.dirty() && opened.path.is_none());
        opened.takeoff.set_scale(0, 0.01, 1);
        let item = opened.takeoff.add_item(Kind::Linear);
        opened
            .takeoff
            .add_measure(item, 0, vec![[0., 0.], [100., 0.]], false);
        assert!(opened.dirty());

        let target = folder().join("hasil.pkp");
        opened.save(&target, "asal.pdf", 1).unwrap();
        assert!(!opened.dirty());
        let again = Opened::load(&target).unwrap();
        assert_eq!(again.pdf.as_slice(), b"%PDF-1.7 isi");
        assert_eq!(again.pdf_name(), Some("asal.pdf"));
        assert_eq!(again.takeoff.totals(item).value, 1.0);
        assert_eq!(again.takeoff.data, opened.takeoff.data);
        // Menimpa berkas yang sudah ada juga berhasil.
        let mut again = again;
        again.save(&target, "asal.pdf", 1).unwrap();
    }

    #[test]
    fn unported_parts_are_kept() {
        let json = r#"{"format":"pdfkill-project","version":6,"annotations":{"items":[1]},"estimating":{"a":2},"takeoff":{"items":[],"measures":[]}}"#;
        let source = folder().join("lama.pkp");
        let project = pkp::Project {
            data: serde_json::from_str(json).unwrap(),
            pdf: b"%PDF-1.7".to_vec(),
        };
        std::fs::write(&source, pkp::encode(&project).unwrap()).unwrap();
        let opened = Opened::load(&source).unwrap();
        let saved = pkp::decode(&opened.encode("x.pdf", 1).unwrap()).unwrap();
        assert_eq!(saved.data["version"], 6);
        assert_eq!(saved.data["annotations"], json!({ "items": [1] }));
        assert!(saved.data.get("progress").is_none());
        assert_eq!(saved.data["estimating"], json!({ "a": 2 }));
    }
}
