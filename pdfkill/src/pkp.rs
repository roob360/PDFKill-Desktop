//! Berkas proyek `.pkp`. Format sama dengan `PDFKill/src/engineering/pkp.js`:
//! "PDFKILLP", 1 byte versi kontainer, 4 byte panjang JSON (little-endian), JSON, PDF.
//!
//! JSON disimpan utuh sebagai `Value` agar isian yang belum dikenal tidak hilang.

use serde_json::Value;

const MAGIC: &[u8; 8] = b"PDFKILLP";
const HEAD: usize = 13;
const CONTAINER_VERSION: u8 = 1;
/// `VERSION` dan `FORMAT` di `project.js`.
const PROJECT_VERSION: f64 = 6.0;
const FORMAT: &str = "pdfkill-project";

pub struct Project {
    pub data: Value,
    pub pdf: Vec<u8>,
}

pub fn decode(bytes: &[u8]) -> Result<Project, String> {
    if bytes.len() < HEAD || &bytes[..8] != MAGIC {
        return Err("Ini bukan berkas proyek PDFKill (.pkp).".into());
    }
    if bytes[8] > CONTAINER_VERSION {
        return Err(
            "Berkas proyek dibuat oleh versi PDFKill yang lebih baru. Perbarui aplikasi.".into(),
        );
    }
    let length = u32::from_le_bytes([bytes[9], bytes[10], bytes[11], bytes[12]]) as usize;
    if length >= bytes.len() - HEAD {
        return Err("Berkas proyek rusak atau terpotong.".into());
    }
    let data: Value = serde_json::from_slice(&bytes[HEAD..HEAD + length])
        .map_err(|_| "Berkas proyek tidak bisa dibaca (bukan JSON yang valid).")?;
    if data["format"] != FORMAT {
        return Err("Ini bukan berkas proyek PDFKill.".into());
    }
    if data["version"].as_f64().is_none_or(|v| v > PROJECT_VERSION) {
        return Err(
            "Berkas proyek dibuat oleh versi PDFKill yang lebih baru. Perbarui aplikasi.".into(),
        );
    }
    Ok(Project {
        data,
        pdf: bytes[HEAD + length..].to_vec(),
    })
}

pub fn encode(project: &Project) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(&project.data).map_err(|e| e.to_string())?;
    let length = u32::try_from(json.len()).map_err(|_| "data proyek terlalu besar")?;
    let mut out = Vec::with_capacity(HEAD + json.len() + project.pdf.len());
    out.extend_from_slice(MAGIC);
    out.push(CONTAINER_VERSION);
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&project.pdf);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(json: &str, pdf: &[u8]) -> Vec<u8> {
        let mut out = b"PDFKILLP\x01".to_vec();
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(json.as_bytes());
        out.extend_from_slice(pdf);
        out
    }

    #[test]
    fn round_trip_is_byte_identical_including_unknown_fields() {
        let json = r#"{"format":"pdfkill-project","version":5,"zzz":{"b":1,"a":[0.1,12.345678901234567,-3,1e-7]},"takeoff":{"items":[],"measures":[]},"nama":"Pelat é"}"#;
        let bytes = file(json, b"%PDF-1.7 isi");
        let project = decode(&bytes).unwrap();
        assert_eq!(project.pdf, b"%PDF-1.7 isi");
        assert_eq!(encode(&project).unwrap(), bytes);
    }

    #[test]
    fn rejects_bad_files() {
        let ok = r#"{"format":"pdfkill-project","version":5}"#;
        assert!(decode(b"%PDF-1.7").is_err());
        assert!(decode(&file(ok, b"")).is_err(), "tanpa PDF = terpotong");
        assert!(decode(&file(r#"{"format":"pdfkill-project","version":7}"#, b"x")).is_err());
        assert!(decode(&file(r#"{"format":"lain","version":5}"#, b"x")).is_err());
        assert!(decode(&file("{", b"x")).is_err());
        assert!(decode(&file(ok, b"x")).is_ok());
    }
}
