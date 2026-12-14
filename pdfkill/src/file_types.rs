//! Mendaftarkan .pdf dan .pkp ke Windows untuk pengguna ini (HKCU, tanpa admin): ikon berkas
//! dan "Buka dengan PDFKill". Ikon diambil dari sumber daya yang disematkan `build.rs`
//! (2 = PDF, 3 = proyek). Windows tidak mengizinkan program memaksa jadi aplikasi bawaan `.pdf`;
//! pengguna memilihnya sendiri di Pengaturan > Aplikasi bawaan.

#[cfg(windows)]
pub use imp::{open_default_apps, register, unregister};

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_NONE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
    };
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

    /// (ekstensi, ProgID, nama tipe, nomor ikon sumber daya)
    const TYPES: [(&str, &str, &str, i32); 2] = [
        (".pdf", "PDFKill.pdf", "Dokumen PDF", 2),
        (".pkp", "PDFKill.pkp", "Proyek PDFKill", 3),
    ];

    fn wide(text: &str) -> Vec<u16> {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(Some(0))
            .collect()
    }

    /// Tulis `value` (nama nilai kosong = bawaan) pada kunci HKCU\Software\Classes\`path`.
    /// `value` `None` membuat nilai kosong bertipe REG_NONE (daftar "Buka dengan").
    fn set(path: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        let key_path = wide(&format!(r"Software\Classes\{path}"));
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: penunjuk valid selama panggilan; kunci ditutup sebelum kembali.
        unsafe {
            let code = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key_path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            );
            if code != ERROR_SUCCESS {
                return Err(format!("Registri {path}: kode {code}"));
            }
            let name = wide(name);
            let code = match value {
                Some(text) => {
                    let data = wide(text);
                    RegSetValueExW(
                        key,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        data.as_ptr().cast(),
                        (data.len() * 2) as u32,
                    )
                }
                None => RegSetValueExW(key, name.as_ptr(), 0, REG_NONE, std::ptr::null(), 0),
            };
            RegCloseKey(key);
            if code != ERROR_SUCCESS {
                return Err(format!("Registri {path}: kode {code}"));
            }
        }
        Ok(())
    }

    fn notify() {
        // SAFETY: tanpa penunjuk; hanya memberi tahu shell bahwa asosiasi berubah.
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
    }

    /// Daftarkan kedua tipe untuk `exe`. `.pkp` dijadikan milik PDFKill; `.pdf` hanya masuk
    /// daftar "Buka dengan" (aplikasi bawaan tetap pilihan pengguna).
    pub fn register(exe: &Path) -> Result<(), String> {
        let exe = exe.display().to_string();
        for (ext, id, label, icon) in TYPES {
            set(id, "", Some(label))?;
            set(
                &format!(r"{id}\DefaultIcon"),
                "",
                Some(&format!("{exe},-{icon}")),
            )?;
            set(
                &format!(r"{id}\shell\open\command"),
                "",
                Some(&format!("\"{exe}\" \"%1\"")),
            )?;
            set(&format!(r"{ext}\OpenWithProgids"), id, None)?;
            if ext == ".pkp" {
                set(ext, "", Some(id))?;
            }
        }
        notify();
        Ok(())
    }

    /// Hapus pendaftaran milik PDFKill.
    pub fn unregister() -> Result<(), String> {
        for (ext, id, ..) in TYPES {
            let path = wide(&format!(r"Software\Classes\{id}"));
            // SAFETY: penunjuk valid selama panggilan.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
            let _ = ext;
        }
        notify();
        Ok(())
    }

    /// Buka halaman Aplikasi bawaan di Pengaturan Windows.
    pub fn open_default_apps() {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let (op, url) = (wide("open"), wide("ms-settings:defaultapps"));
        // SAFETY: semua penunjuk berakhir NUL dan valid selama panggilan.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
    }
}

#[cfg(not(windows))]
pub fn register(_: &std::path::Path) -> Result<(), String> {
    Err("Pendaftaran tipe berkas hanya untuk Windows".into())
}
#[cfg(not(windows))]
pub fn unregister() -> Result<(), String> {
    Err("Pendaftaran tipe berkas hanya untuk Windows".into())
}
#[cfg(not(windows))]
pub fn open_default_apps() {}
