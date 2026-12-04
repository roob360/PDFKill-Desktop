//! Menyematkan ikon ke pdfkill.exe: 1 = aplikasi (taskbar, File Explorer), 2 = berkas PDF,
//! 3 = berkas proyek .pkp (dipakai pendaftaran tipe berkas: `pdfkill.exe,-2` dan `-3`).
fn main() {
    #[cfg(windows)]
    {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let ico =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../desain/app-icon/pdfkill.ico");
        let slashes = |p: std::path::PathBuf| p.display().to_string().replace('\\', "/");
        let types = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../desain/ikon-berkas");
        let rc = out.join("pdfkill.rc");
        let text = format!(
            "1 ICON \"{}\"\n2 ICON \"{}\"\n3 ICON \"{}\"\n",
            slashes(ico),
            slashes(types.join("pdf.ico")),
            slashes(types.join("pkp.ico"))
        );
        std::fs::write(&rc, text).unwrap();
        embed_resource::compile(&rc, embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
    println!("cargo:rerun-if-changed=../desain/app-icon/pdfkill.ico");
    println!("cargo:rerun-if-changed=../desain/ikon-berkas/pdf.ico");
    println!("cargo:rerun-if-changed=../desain/ikon-berkas/pkp.ico");
}
