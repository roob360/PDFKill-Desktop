//! Pembaruan otomatis. Memakai berkas `latest.json` dan kunci tanda tangan yang sama dengan
//! PDFKill 1.5.x (pembaru Tauri), jadi pengguna lama bisa pindah ke versi ini dan seterusnya.
//!
//! Alur: periksa `latest.json` (HTTPS), bandingkan nomor versi, unduh installer, **verifikasi
//! tanda tangan minisign dengan kunci publik tertanam**, lalu pasang secara pasif setelah
//! aplikasi tertutup. Berkas yang tanda tangannya tidak cocok tidak pernah dijalankan.
//!
//! Hanya nomor versi yang dikirim (di User-Agent). Alamat dan versi bisa diganti untuk uji:
//! `PDFKILL_PEMBARUAN` (alamat `latest.json`) dan `PDFKILL_VERSI` (versi yang dianggap terpasang).

use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use base64::Engine;
use serde_json::Value;

const ENDPOINT: &str =
    "https://github.com/roob360/pdfkill-releases/releases/latest/download/latest.json";
/// Kunci publik minisign, sama dengan `plugins.updater.pubkey` di aplikasi lama.
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDE0NEY5RDM5RTQxRTVCMTAKUldRUVd4N2tPWjFQRk9UcjcwQkV1OXByNTdta0FSc3F0c1BUZm5pN1Zpc2NWR0tLRXZ2R3UzWmYK";
const PLATFORMS: [&str; 2] = ["windows-x86_64-nsis", "windows-x86_64"];
/// Batas ukuran installer yang diterima.
const MAX_BYTES: u64 = 400 * 1024 * 1024;

/// Pembaruan yang tersedia.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Checking,
    /// Ada versi baru; dialog ditampilkan.
    Available(Info),
    Downloading(Info),
    /// Sudah terbaru; dialog ditampilkan.
    UpToDate(String),
    /// Gagal; dialog ditampilkan.
    Failed(String),
}

pub struct Shared {
    pub state: Mutex<State>,
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
    /// Installer terverifikasi yang dijalankan setelah aplikasi tertutup.
    installer: Mutex<Option<PathBuf>>,
}

pub fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| Shared {
        state: Mutex::new(State::Idle),
        done: AtomicU64::new(0),
        total: AtomicU64::new(0),
        cancel: AtomicBool::new(false),
        installer: Mutex::new(None),
    })
}

pub fn state() -> State {
    shared()
        .state
        .lock()
        .map(|s| s.clone())
        .unwrap_or(State::Idle)
}

pub fn set_state(next: State) {
    if let Ok(mut state) = shared().state.lock() {
        *state = next;
    }
}

/// Versi yang terpasang.
pub fn current() -> String {
    std::env::var("PDFKILL_VERSI").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned())
}

/// "v2.0.1-beta" menjadi [2, 0, 1]; bagian yang bukan angka dianggap 0.
fn numbers(version: &str) -> Vec<u64> {
    let core = version.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next().unwrap_or_default();
    core.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// `true` bila `candidate` lebih baru dari `installed`.
pub fn is_newer(candidate: &str, installed: &str) -> bool {
    let (a, b) = (numbers(candidate), numbers(installed));
    let width = a.len().max(b.len());
    let pad = |v: &[u64]| {
        (0..width)
            .map(|i| v.get(i).copied().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    pad(&a) > pad(&b)
}

/// Uraikan `latest.json`: `Some` bila ada versi yang lebih baru dari `installed`.
pub fn parse_manifest(text: &str, installed: &str) -> Result<Option<Info>, String> {
    let json: Value = serde_json::from_str(text).map_err(|_| "Berkas pembaruan tidak terbaca")?;
    let version = json["version"]
        .as_str()
        .ok_or("Berkas pembaruan tanpa nomor versi")?;
    if !is_newer(version, installed) {
        return Ok(None);
    }
    let platform = PLATFORMS
        .iter()
        .find_map(|p| json["platforms"].get(p))
        .ok_or("Pembaruan ini tidak untuk Windows 64 bit")?;
    let url = platform["url"]
        .as_str()
        .ok_or("Pembaruan tanpa alamat unduhan")?;
    if !url.starts_with("https://") {
        return Err("Alamat unduhan harus HTTPS".into());
    }
    Ok(Some(Info {
        version: version.trim_start_matches('v').to_owned(),
        notes: json["notes"].as_str().unwrap_or_default().to_owned(),
        url: url.to_owned(),
        signature: platform["signature"]
            .as_str()
            .ok_or("Pembaruan tanpa tanda tangan")?
            .to_owned(),
    }))
}

/// Periksa tanda tangan minisign (base64 dari berkas `.sig`) atas `data` dengan kunci tertanam.
pub fn verify(data: &[u8], signature_b64: &str) -> Result<(), String> {
    let text = |b64: &str| -> Result<String, String> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| "Tanda tangan rusak".to_owned())?;
        String::from_utf8(bytes).map_err(|_| "Tanda tangan rusak".to_owned())
    };
    let key = minisign_verify::PublicKey::decode(&text(PUBKEY)?)
        .map_err(|_| "Kunci pembaruan tidak sah".to_owned())?;
    let signature = minisign_verify::Signature::decode(&text(signature_b64)?)
        .map_err(|_| "Tanda tangan rusak".to_owned())?;
    key.verify(data, &signature, true)
        .map_err(|_| "Tanda tangan pembaruan tidak cocok; berkas tidak dipasang".to_owned())
}

fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(format!("PDFKill/{}", current()))
        .build()
        .new_agent()
}

/// Ambil dan uraikan `latest.json`.
pub fn check() -> Result<Option<Info>, String> {
    let url = std::env::var("PDFKILL_PEMBARUAN").unwrap_or_else(|_| ENDPOINT.to_owned());
    let text = agent(20)
        .get(&url)
        .call()
        .map_err(|e| format!("Tidak bisa menghubungi server pembaruan ({e})"))?
        .into_body()
        .read_to_string()
        .map_err(|e| format!("Balasan server pembaruan terputus ({e})"))?;
    parse_manifest(&text, &current())
}

/// Unduh installer ke memori dengan kemajuan, verifikasi, lalu simpan di folder sementara.
pub fn download(info: &Info) -> Result<PathBuf, String> {
    let shared = shared();
    shared.done.store(0, Ordering::Relaxed);
    shared.total.store(0, Ordering::Relaxed);
    shared.cancel.store(false, Ordering::Relaxed);
    let response = agent(900)
        .get(&info.url)
        .call()
        .map_err(|e| format!("Unduhan gagal ({e})"))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    if total > MAX_BYTES {
        return Err("Ukuran pembaruan tidak wajar; unduhan dibatalkan".into());
    }
    shared.total.store(total, Ordering::Relaxed);
    let mut body = response.into_body();
    let mut reader = body.as_reader();
    let mut data = Vec::with_capacity(total as usize);
    let mut chunk = [0u8; 64 * 1024];
    loop {
        if shared.cancel.load(Ordering::Relaxed) {
            return Err("Unduhan dibatalkan".into());
        }
        let n = reader
            .read(&mut chunk)
            .map_err(|e| format!("Unduhan terputus ({e})"))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..n]);
        if data.len() as u64 > MAX_BYTES {
            return Err("Ukuran pembaruan tidak wajar; unduhan dibatalkan".into());
        }
        shared.done.store(data.len() as u64, Ordering::Relaxed);
    }
    verify(&data, &info.signature)?;
    let path = std::env::temp_dir().join(format!("PDFKill_{}_x64-setup.exe", info.version));
    std::fs::write(&path, &data).map_err(|e| format!("Menyimpan installer gagal ({e})"))?;
    Ok(path)
}

/// Tandai installer yang dijalankan setelah aplikasi tertutup.
pub fn install_after_exit(path: PathBuf) {
    if let Ok(mut slot) = shared().installer.lock() {
        *slot = Some(path);
    }
}

/// Dipanggil sesudah jendela tertutup: jalankan installer pasif bila ada.
pub fn launch_pending() {
    let path = shared().installer.lock().ok().and_then(|mut s| s.take());
    if let Some(path) = path {
        let _ = std::process::Command::new(path)
            .args(["/P", "/R", "/UPDATE"])
            .spawn();
    }
}

/// `true` bila aplikasi berjalan sebagai paket MSIX (versi Microsoft Store). Store yang memperbarui
/// paketnya; pembaruan sendiri dilarang kebijakan Store dan tidak bisa menimpa berkas paket.
pub fn managed_by_store() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
        let mut len = 0u32;
        // SAFETY: panjang nol dan penyangga null hanya menanyakan ada-tidaknya paket.
        let rc = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) };
        // APPMODEL_ERROR_NO_PACKAGE (15700) = proses biasa. Selain itu (termasuk
        // ERROR_INSUFFICIENT_BUFFER) berarti ada identitas paket.
        rc != 15700
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Pemeriksaan diam-diam satu kali saat aplikasi dibuka (tidak di tes, tidak bila dimatikan).
pub fn startup_check(ctx: &eframe::egui::Context, enabled: bool) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if enabled && !cfg!(test) && !DONE.swap(true, Ordering::Relaxed) {
        start_check(ctx, false);
    }
}

/// Jalankan pemeriksaan di utas latar; hasilnya masuk ke `state`. `manual` = tampilkan juga
/// "sudah terbaru" dan galat.
pub fn start_check(ctx: &eframe::egui::Context, manual: bool) {
    if managed_by_store() || !matches!(state(), State::Idle | State::UpToDate(_) | State::Failed(_))
    {
        return;
    }
    set_state(State::Checking);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let next = match check() {
            Ok(Some(info)) => State::Available(info),
            Ok(None) if manual => State::UpToDate(current()),
            Err(error) if manual => State::Failed(error),
            _ => State::Idle,
        };
        set_state(next);
        ctx.request_repaint();
    });
}

/// Unduh `info` di utas latar. Selesai: installer terverifikasi menunggu aplikasi tertutup;
/// `true` dikembalikan lewat `done`.
pub fn start_download(ctx: &eframe::egui::Context, info: Info) {
    set_state(State::Downloading(info.clone()));
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        match download(&info) {
            Ok(path) => {
                install_after_exit(path);
                set_state(State::Idle);
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            }
            Err(error) => set_state(State::Failed(error)),
        }
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proses_biasa_bukan_paket_store() {
        assert!(!managed_by_store());
    }

    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRUVd4N2tPWjFQRkYyUmczSmNBQ2pzL29ZblRPaFpGRUd2K0NVNlNMTUxDWlY1MFZ6akdDVmZSd2tjcHJVeFgySkpNa0NubXR5cyt2SVBWUm04cC9mTnVaWkFLM2czcFE0PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1MTcwMzYyCWZpbGU6UERGS2lsbF8xLjUuMl94NjQtc2V0dXAuZXhlCXZl";

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("2.0.0", "1.5.2"));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(is_newer("2.0.1", "2.0.0"));
        assert!(!is_newer("2.0.0", "2.0.0"));
        assert!(!is_newer("1.5.2", "2.0.0"));
        assert!(!is_newer("2.0", "2.0.0"));
        assert!(is_newer("2.0.0.1", "2.0.0"));
    }

    #[test]
    fn manifest_offers_only_newer_https_builds() {
        let json = |version: &str, url: &str| {
            format!(
                r#"{{"version":"{version}","notes":"n","platforms":{{"windows-x86_64":{{"signature":"s","url":"{url}"}}}}}}"#
            )
        };
        let ok = json("2.0.0", "https://x/y.exe");
        let info = parse_manifest(&ok, "1.5.2").unwrap().unwrap();
        assert_eq!((info.version.as_str(), info.notes.as_str()), ("2.0.0", "n"));
        assert_eq!(parse_manifest(&ok, "2.0.0").unwrap(), None);
        assert!(parse_manifest(&json("2.0.0", "http://x/y.exe"), "1.0.0").is_err());
        assert!(parse_manifest("bukan json", "1.0.0").is_err());
        assert!(
            parse_manifest(r#"{"version":"2.0.0","platforms":{"linux":{}}}"#, "1.0.0").is_err()
        );
    }

    #[test]
    fn tampered_or_unsigned_data_is_rejected() {
        // Tanda tangan asli (dipotong, jadi rusak) dan data acak ditolak, bukan lolos diam-diam.
        assert!(verify(b"bukan installer", SIGNATURE).is_err());
        assert!(verify(b"data", "!!!").is_err());
        assert!(verify(b"data", "").is_err());
    }

    #[test]
    #[ignore = "butuh hasil pemasang/buat-rilis.ps1 di pemasang/keluar"]
    fn built_release_is_signed_for_this_app() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pemasang/keluar");
        let manifest = std::fs::read_to_string(folder.join("latest.json")).unwrap();
        let info = parse_manifest(&manifest, "1.5.2")
            .unwrap()
            .expect("lebih baru dari 1.5.2");
        let name = info.url.rsplit('/').next().unwrap();
        let data = std::fs::read(folder.join(name)).unwrap();
        verify(&data, &info.signature).expect("tanda tangan pemasang cocok");
        let mut tampered = data;
        tampered[2000] ^= 1;
        assert!(verify(&tampered, &info.signature).is_err());
    }

    #[test]
    #[ignore = "butuh jaringan: mengunduh installer 1.5.2 asli dan memeriksa tanda tangannya"]
    fn real_release_verifies_and_tampering_fails() {
        let info = parse_manifest(
            &ureq::get(ENDPOINT)
                .call()
                .unwrap()
                .into_body()
                .read_to_string()
                .unwrap(),
            "1.0.0",
        )
        .unwrap()
        .unwrap();
        let mut data = ureq::get(&info.url)
            .call()
            .unwrap()
            .into_body()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .unwrap();
        verify(&data, &info.signature).expect("tanda tangan asli lolos");
        data[1000] ^= 1;
        assert!(
            verify(&data, &info.signature).is_err(),
            "satu bit berubah ditolak"
        );
    }
}
