//! Deteksi sudut miring halaman pindaian. Port dari `PDFKill/src/pdf/deskew.js`.
//! Profil proyeksi: untuk tiap sudut kandidat titik gelap diproyeksikan; sudut yang meluruskan
//! garis membuat histogram paling runcing. Dua tahap (kasar, halus) dengan interpolasi parabola.

/// Ambang Otsu (0 sampai 255).
pub fn otsu(gray: &[u8]) -> u8 {
    let mut hist = [0f64; 256];
    for &g in gray {
        hist[g as usize] += 1.0;
    }
    let total = gray.len() as f64;
    let sum: f64 = hist.iter().enumerate().map(|(t, h)| t as f64 * h).sum();
    let (mut sum_b, mut w_b, mut best, mut thr) = (0.0, 0.0, 0.0, 127u8);
    for (t, h) in hist.iter().enumerate() {
        w_b += h;
        if w_b == 0.0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0.0 {
            break;
        }
        sum_b += t as f64 * h;
        let (m_b, m_f) = (sum_b / w_b, (sum - sum_b) / w_f);
        let between = w_b * w_f * (m_b - m_f) * (m_b - m_f);
        if between > best {
            best = between;
            thr = t as u8;
        }
    }
    thr
}

/// Koordinat titik gelap (paling banyak `max_pts`, diambil merata).
fn dark_points(gray: &[u8], w: usize, max_pts: usize) -> Vec<(f32, f32)> {
    let thr = otsu(gray);
    let n = gray.iter().filter(|&&g| g <= thr).count();
    // Halaman hampir putih atau hitam seluruhnya tidak punya struktur.
    if n < 200 || n as f64 > gray.len() as f64 * 0.6 {
        return Vec::new();
    }
    let step = n.div_ceil(max_pts).max(1);
    gray.iter()
        .enumerate()
        .filter(|&(_, &g)| g <= thr)
        .enumerate()
        .filter(|(c, _)| c % step == 0)
        .map(|(_, (i, _))| ((i % w) as f32, (i / w) as f32))
        .collect()
}

fn score(pts: &[(f32, f32)], w: usize, h: usize, deg: f64) -> f64 {
    let (sn, cs) = deg.to_radians().sin_cos();
    let (sn, cs) = (sn as f32, cs as f32);
    let size = w + h + 8;
    let off = h as i64 + 2;
    let (mut rows, mut cols) = (vec![0f64; size], vec![0f64; size]);
    for &(x, y) in pts {
        let r = (y * cs - x * sn).round() as i64 + off;
        let c = (x * cs + y * sn).round() as i64;
        if let Some(v) = rows.get_mut(r as usize) {
            *v += 1.0;
        }
        if let Some(v) = cols.get_mut(c as usize) {
            *v += 1.0;
        }
    }
    rows.iter().chain(&cols).map(|v| v * v).sum()
}

pub struct Skew {
    /// Derajat; positif = isi miring searah jarum jam. Untuk meluruskan, putar `-angle`.
    pub angle: f64,
    /// 0 sampai 1.
    pub confidence: f64,
}

/// Perkirakan sudut miring; `None` bila halaman tidak punya struktur garis.
pub fn estimate(gray: &[u8], w: usize, h: usize) -> Option<Skew> {
    const RANGE: f64 = 15.0;
    const COARSE: f64 = 0.5;
    const FINE: f64 = 0.05;
    let pts = dark_points(gray, w, 160_000);
    if pts.len() < 400 {
        return None;
    }
    let steps = (2.0 * RANGE / COARSE).round() as usize;
    let coarse: Vec<(f64, f64)> = (0..=steps)
        .map(|i| {
            let a = -RANGE + i as f64 * COARSE;
            (a, score(&pts, w, h, a))
        })
        .collect();
    let mut sorted: Vec<f64> = coarse.iter().map(|c| c.1).collect();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    let peak = coarse.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let (mut best, mut best_s) = peak;
    let fine_steps = (2.0 * COARSE / FINE).round() as usize;
    let fine: Vec<(f64, f64)> = (0..=fine_steps)
        .map(|i| {
            let a = peak.0 - COARSE + i as f64 * FINE;
            (a, score(&pts, w, h, a))
        })
        .collect();
    let mut at = 0;
    for (i, &(a, s)) in fine.iter().enumerate() {
        if s > best_s {
            (best, best_s, at) = (a, s, i);
        }
    }
    if at > 0 && at + 1 < fine.len() {
        let (y0, y1, y2) = (fine[at - 1].1, fine[at].1, fine[at + 1].1);
        let den = y0 - 2.0 * y1 + y2;
        if den < 0.0 {
            best += 0.5 * (y0 - y2) / den * FINE;
        }
    }
    let sharp = if median > 0.0 {
        (best_s - median) / median
    } else {
        0.0
    };
    let edge = best.abs() > RANGE - COARSE;
    let confidence = if edge {
        0.0
    } else {
        (sharp / 0.5).clamp(0.0, 1.0)
    };
    Some(Skew {
        angle: best,
        confidence,
    })
}

/// Abu-abu dari gambar RGB.
pub fn gray(rgb: &[u8]) -> Vec<u8> {
    rgb.as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            ((u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000) as u8
        })
        .collect()
}

impl crate::viewer::Viewer {
    /// Luruskan otomatis: deteksi sudut halaman yang dilihat; bila yakin, langsung tulis berkas
    /// baru di samping sumber dan buka (sumber tidak berubah). Bila tidak yakin, dialog Ratakan.
    pub(crate) fn auto_deskew(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let page = self.page_at(self.center.1);
        let found = crate::render::page_to_pic(project.pdf.clone(), page, 2000).map(|(pic, _)| {
            let g = gray(&pic.data);
            estimate(&g, pic.w, pic.h)
        });
        match found {
            Err(error) => self.toast(error, false),
            Ok(Some(skew)) if skew.confidence >= 0.5 && skew.angle.abs() >= 0.1 => {
                self.write_deskewed(page, skew.angle);
            }
            Ok(Some(skew)) if skew.confidence >= 0.5 => {
                self.toast("Halaman sudah lurus".into(), false);
            }
            Ok(_) => {
                // Isi sendiri: dialog Ratakan untuk halaman ini.
                self.open_page_tool(crate::pages::PageOp::Level);
                self.toast(
                    "Sudut tidak pasti; isi sendiri di dialog Ratakan".into(),
                    false,
                );
            }
        }
    }

    /// Tulis halaman yang sudah diratakan ke berkas baru di samping sumber, lalu buka.
    fn write_deskewed(&mut self, page: usize, angle: f64) {
        let Some(project) = &self.project else {
            return;
        };
        let source = project.source_path.clone();
        // `.pkp` bila ada data yang terikat halaman, agar takeoff dan progres ikut.
        let ext = if crate::project::is_project(&source) || self.has_page_data() {
            "pkp"
        } else {
            "pdf"
        };
        let name = crate::report::export_name(&self.name, "diratakan", ext);
        let target = free_name(source.with_file_name(name));
        let mut form = crate::pages::PageForm::new(crate::pages::PageOp::Level);
        form.pages = (page + 1).to_string();
        form.text = format!("{:.2}", -angle).replace('.', ",");
        match self.write_pages(&form, &target) {
            Ok(()) => {
                let file = target.file_name().unwrap_or_default().to_string_lossy();
                let note = format!(
                    "Halaman {} diluruskan {:.2}°; dibuka: {file}",
                    page + 1,
                    angle.abs()
                );
                self.toast(note.replace('.', ","), false);
                self.request_open(target);
            }
            Err(error) => self.toast(error, false),
        }
    }
}

/// Bila nama sudah dipakai, tambahkan -2, -3, dst; berkas lama tidak pernah tertimpa.
fn free_name(path: std::path::PathBuf) -> std::path::PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    (2..)
        .map(|n| path.with_file_name(format!("{stem}-{n}.{ext}")))
        .find(|p| !p.exists())
        .expect("rentang tak terbatas")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Garis mendatar dan tegak diputar `deg` derajat; sudut yang terdeteksi harus mendekati.
    #[test]
    fn recovers_a_known_skew() {
        let (w, h) = (400usize, 300usize);
        let mut img = vec![255u8; w * h];
        let (sn, cs) = 2.0f64.to_radians().sin_cos();
        for k in 0..6 {
            for t in 0..300 {
                let (x, y) = (50.0 + t as f64, 50.0 + k as f64 * 40.0);
                let (rx, ry) = (x * cs - y * sn, x * sn + y * cs);
                if (0..w as i64).contains(&(rx as i64)) && (0..h as i64).contains(&(ry as i64)) {
                    img[ry as usize * w + rx as usize] = 0;
                }
            }
        }
        let skew = estimate(&img, w, h).expect("ada struktur");
        assert!((skew.angle - 2.0).abs() < 0.6, "{}", skew.angle);
    }

    #[test]
    fn free_name_never_reuses_an_existing_file() {
        let folder = std::env::temp_dir().join(format!("pdfkill-free-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = folder.join("a-diratakan.pdf");
        assert_eq!(free_name(first.clone()), first);
        std::fs::write(&first, b"x").unwrap();
        let second = free_name(first.clone());
        assert_eq!(second, folder.join("a-diratakan-2.pdf"));
        std::fs::write(&second, b"x").unwrap();
        assert_eq!(free_name(first), folder.join("a-diratakan-3.pdf"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
