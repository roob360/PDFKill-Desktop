//! Menyematkan ikon aplikasi ke pdfkill.exe (taskbar, File Explorer).
fn main() {
    #[cfg(windows)]
    {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let ico =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../desain/app-icon/pdfkill.ico");
        let ico = ico.display().to_string().replace('\\', "/");
        let rc = out.join("pdfkill.rc");
        std::fs::write(&rc, format!("1 ICON \"{ico}\"\n")).unwrap();
        embed_resource::compile(&rc, embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
    println!("cargo:rerun-if-changed=../desain/app-icon/pdfkill.ico");
}
