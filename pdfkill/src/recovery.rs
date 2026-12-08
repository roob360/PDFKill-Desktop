//! Salinan pemulihan perubahan yang belum disimpan, per dokumen: data dalam JSON, dan PDF
//! hasil Edit di sebelahnya bila isinya berubah. Dihapus saat disimpan atau sengaja dibuang.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::mapping;
use crate::markup;
use crate::progress;
use crate::takeoff::Data;

#[derive(Serialize, Deserialize)]
pub struct Entry {
    /// Berkas yang sedang dikerjakan.
    pub source: PathBuf,
    /// Waktu ditulis (UTC, ISO 8601).
    pub written: String,
    pub takeoff: Data,
    #[serde(default)]
    pub progress: progress::Data,
    #[serde(default)]
    pub markup: Option<markup::Data>,
    #[serde(default)]
    pub testing: Option<mapping::Data>,
    #[serde(default)]
    pub sheets: Option<crate::sheets::Data>,
    /// PDF hasil Edit tersimpan di sebelah JSON ini.
    #[serde(default)]
    pub pdf: bool,
}

/// `%LOCALAPPDATA%\PDFKill-Rust\pemulihan`.
pub fn default_folder() -> Option<PathBuf> {
    // Tes tidak boleh menyentuh data pengguna.
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("PDFKill-Rust").join("pemulihan"))
}

fn file_for(folder: &Path, source: &Path) -> PathBuf {
    let hash = Sha256::digest(source.to_string_lossy().to_lowercase().as_bytes());
    let name: String = hash.iter().take(12).map(|b| format!("{b:02x}")).collect();
    folder.join(format!("{name}.json"))
}

pub fn write(folder: &Path, entry: &Entry) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let target = file_for(folder, &entry.source);
    let temporary = target.with_extension("sementara");
    std::fs::write(&temporary, serde_json::to_vec(entry)?)?;
    std::fs::rename(temporary, target)
}

/// Salinan PDF hasil Edit; ditulis sebelum JSON yang merujuknya.
pub fn write_pdf(folder: &Path, source: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let target = file_for(folder, source).with_extension("pdf");
    let temporary = target.with_extension("sementara-pdf");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(temporary, target)
}

pub fn read_pdf(folder: &Path, source: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(file_for(folder, source).with_extension("pdf"))
}

/// `None` bila tidak ada atau tidak terbaca (berkasnya dibiarkan).
pub fn read(folder: &Path, source: &Path) -> Option<Entry> {
    let bytes = std::fs::read(file_for(folder, source)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn remove(folder: &Path, source: &Path) {
    let json = file_for(folder, source);
    let _ = std::fs::remove_file(json.with_extension("pdf"));
    let _ = std::fs::remove_file(json);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_read_remove_per_source() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-pemulihan");
        let entry = Entry {
            source: "C:/a/Gambar.pdf".into(),
            written: "2026-11-27T00:00:00.000Z".into(),
            takeoff: Data {
                next_id: 7,
                ..Data::default()
            },
            progress: progress::Data::default(),
            markup: None,
            testing: None,
            sheets: None,
            pdf: true,
        };
        write(&folder, &entry).unwrap();
        write_pdf(&folder, &entry.source, b"%PDF").unwrap();
        assert_eq!(read_pdf(&folder, &entry.source).unwrap(), b"%PDF");
        // Windows tidak membedakan huruf besar pada nama berkas.
        let found = read(&folder, Path::new("c:/a/gambar.pdf")).unwrap();
        assert_eq!(found.takeoff.next_id, 7);
        assert!(read(&folder, Path::new("C:/a/lain.pdf")).is_none());
        remove(&folder, &entry.source);
        assert!(read(&folder, &entry.source).is_none());
        assert!(read_pdf(&folder, &entry.source).is_err());
        assert!(default_folder().is_none());
    }
}
