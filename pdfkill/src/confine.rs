//! Batas folder untuk server MCP: `pdfkill --mcp --baca-root DIR --tulis-root DIR`.
//! Berkas yang dibaca harus di dalam folder baca, yang ditulis di dalam folder tulis.
//! Tanpa opsi, perilaku tidak berubah. Dicek di sisi server MCP sebelum perintah diteruskan
//! ke aplikasi; jendela aplikasi sendiri tidak dibatasi.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

#[derive(Default)]
pub struct Roots {
    read: Option<PathBuf>,
    write: Option<PathBuf>,
}

impl Roots {
    /// Baca `--baca-root DIR` dan `--tulis-root DIR` (juga `--opsi=DIR`) dari `args`.
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut roots = Roots::default();
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            let (name, inline) = match arg.split_once('=') {
                Some((n, v)) => (n, Some(v.to_owned())),
                None => (arg.as_str(), None),
            };
            let slot = match name {
                "--baca-root" => &mut roots.read,
                "--tulis-root" => &mut roots.write,
                _ => return Err(format!("Opsi tidak dikenal: {arg}")),
            };
            let dir = inline
                .or_else(|| it.next().cloned())
                .filter(|d| !d.is_empty() && !d.starts_with("--"))
                .ok_or_else(|| format!("{name} butuh nama folder"))?;
            if slot.is_some() {
                return Err(format!("{name} hanya boleh sekali"));
            }
            let dir = std::fs::canonicalize(&dir)
                .ok()
                .filter(|d| d.is_dir())
                .ok_or_else(|| format!("{name}: folder {dir} tidak ada"))?;
            *slot = Some(dir);
        }
        Ok(roots)
    }

    /// Periksa semua jalur dalam `params` untuk perintah `id`.
    pub fn check(&self, id: &str, params: &Value) -> Result<(), String> {
        if self.read.is_none() && self.write.is_none() {
            return Ok(());
        }
        let mut paths: Vec<(&str, Access)> = Vec::new();
        let path_access = if id == "file.open" {
            Access::Read
        } else {
            Access::Write
        };
        if let Some(p) = params["path"].as_str().filter(|p| !p.is_empty()) {
            paths.push((p, path_access));
        }
        if let Some(p) = params["file"].as_str() {
            paths.push((p, Access::Read));
        }
        for p in params["files"].as_array().into_iter().flatten() {
            if let Some(p) = p.as_str() {
                paths.push((p, Access::Read));
            }
        }
        for (path, access) in paths {
            let (root, label) = match access {
                Access::Read => (&self.read, "baca"),
                Access::Write => (&self.write, "tulis"),
            };
            let Some(root) = root else {
                return Err(format!(
                    "Akses {label} tidak diberikan: jalankan dengan --{label}-root: {path}"
                ));
            };
            let real = resolve(Path::new(path))?;
            if !real.starts_with(root) {
                return Err(format!("Di luar folder {label} {}: {path}", root.display()));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Access {
    Read,
    Write,
}

/// Jalur mutlak dengan tautan diikuti. Berkas yang belum ada: folder terdekat yang ada diikuti,
/// sisanya harus nama biasa (tanpa `..`).
fn resolve(path: &Path) -> Result<PathBuf, String> {
    // `..` ditolak mentah-mentah: Windows merapikannya secara teks, sebelum tautan diikuti.
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(format!("Jalur dengan .. ditolak: {}", path.display()));
    }
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    let mut rest = Vec::new();
    let mut base = absolute.as_path();
    loop {
        if let Ok(real) = std::fs::canonicalize(base) {
            let mut out = real;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return Ok(out);
        }
        let (Some(parent), Some(name)) = (base.parent(), base.file_name()) else {
            return Err(format!("Jalur tidak sah: {}", path.display()));
        };
        rest.push(name.to_owned());
        base = parent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_stay_inside_roots() {
        let base = std::env::temp_dir().join(format!("pdfkill-batas-{}", std::process::id()));
        let (inside, outside) = (base.join("dalam"), base.join("luar"));
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let roots = Roots::parse(&args(&[
            "--baca-root",
            inside.to_str().unwrap(),
            &format!("--tulis-root={}", inside.display()),
        ]))
        .unwrap();
        let ok = |id, path: &Path| roots.check(id, &json!({ "path": path.to_str().unwrap() }));
        assert!(ok("report.pdf", &inside.join("baru.pdf")).is_ok());
        assert!(ok("report.pdf", &outside.join("x.pdf")).is_err());
        assert!(
            ok(
                "file.open",
                &inside.join("a").join("..").join("..").join("luar")
            )
            .is_err()
        );
        assert!(ok("report.pdf", &inside.join("sub").join("..").join("x.pdf")).is_err());
        // Folder bernama mirip bukan bagian dari folder.
        assert!(ok("report.pdf", &base.join("dalam2").join("x.pdf")).is_err());
        // Tanpa opsi tidak ada batas; dengan satu sisi, sisi lain tertutup.
        assert!(
            Roots::default()
                .check("report.pdf", &json!({"path": "/mana/saja"}))
                .is_ok()
        );
        let only_read = Roots::parse(&args(&["--baca-root", inside.to_str().unwrap()])).unwrap();
        assert!(
            only_read
                .check(
                    "report.pdf",
                    &json!({"path": inside.join("x.pdf").to_str().unwrap()})
                )
                .is_err()
        );
        assert!(Roots::parse(&args(&["--baca-root", "/tidak/ada/sama/sekali"])).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
