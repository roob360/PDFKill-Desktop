//! Riwayat dan pelajari untuk Cari simbol. Tiap pencarian yang diterima dicatat (di `extra.detect`
//! pada takeoff, jadi ikut tersimpan di .pkp). Dari koreksi pemilik (hasil yang dihapus = salah,
//! titik yang ditambah tangan = terlewat) dipelajari kepekaan, contoh tambahan, dan contoh salah
//! yang dipakai pencarian berikutnya di dokumen yang sama. Port dari `features/autocal.js`.

use std::sync::{Arc, Mutex};

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::background::Task;
use crate::dialog::{self, Kind, Size};
use crate::symbols::Img;
use crate::takeoff::{Kind as ItemKind, Takeoff};
use crate::viewer::Viewer;

/// Contoh lebih besar dari ini tidak disimpan (berkas proyek tetap kecil).
const MAX_PIXELS: usize = 22_500;
const MAX_RUNS: usize = 20;
const MAX_TEMPLATES: usize = 4;
const MAX_NEGATIVES: usize = 20;

/// Citra keabuan kecil, disimpan sebagai teks heksa.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Packed {
    pub w: usize,
    pub h: usize,
    /// Piksel per titik halaman saat contoh diambil.
    pub scale: f64,
    pub hex: String,
}

impl Packed {
    pub fn pack(img: &Img, scale: f64) -> Option<Packed> {
        (img.w * img.h <= MAX_PIXELS && img.w >= 6 && img.h >= 6).then(|| Packed {
            w: img.w,
            h: img.h,
            scale,
            hex: img.gray.iter().map(|b| format!("{b:02x}")).collect(),
        })
    }

    pub fn unpack(&self) -> Option<Img> {
        let gray: Option<Vec<u8>> = (0..self.hex.len() / 2)
            .map(|i| u8::from_str_radix(self.hex.get(i * 2..i * 2 + 2)?, 16).ok())
            .collect();
        let gray = gray?;
        (gray.len() == self.w * self.h).then_some(Img {
            gray,
            w: self.w,
            h: self.h,
        })
    }
}

/// Satu hasil yang diterima: pusat dan ukuran dalam titik halaman.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Found {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub score: f64,
    /// Hanya untuk tanda di layar; tidak disimpan.
    #[serde(skip)]
    pub turned: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Run {
    /// Tanggal pencarian (ISO); kosong pada catatan lama.
    #[serde(default)]
    pub date: String,
    pub item: u64,
    pub threshold: f64,
    pub template: Option<Packed>,
    pub found: Vec<Found>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Calib {
    pub threshold: f64,
    pub templates: Vec<Packed>,
    pub negatives: Vec<Packed>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Log {
    #[serde(default)]
    pub runs: Vec<Run>,
    #[serde(default)]
    pub calib: Option<Calib>,
}

/// Hasil satu pencarian dari utas latar.
pub struct Outcome {
    pub run: Run,
    /// Citra contoh, untuk menggambar tanda mengikuti bentuknya.
    pub sample: Img,
}

pub type Slot = Arc<Mutex<Option<(usize, Outcome)>>>;
pub type LearnSlot = Arc<Mutex<Option<Calib>>>;

impl Takeoff {
    pub fn detect_log(&self) -> Log {
        self.data
            .extra
            .get("detect")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    pub fn set_detect_log(&mut self, mut log: Log) {
        let extra = &mut self.data.extra;
        let skip = log.runs.len().saturating_sub(MAX_RUNS);
        log.runs.drain(..skip);
        if log.runs.is_empty() && log.calib.is_none() {
            extra.remove("detect");
        } else if let Ok(value) = serde_json::to_value(&log) {
            extra.insert("detect".into(), value);
        }
        self.revision += 1;
    }

    /// Titik tiap ukuran Hitung milik item (halaman, titik).
    fn count_points(&self, item: u64) -> Vec<(usize, [f64; 2])> {
        self.data
            .measures
            .iter()
            .filter(|m| m.item_id == item && !m.deduct)
            .filter_map(|m| Some((m.page, *m.pts.first()?)))
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Verdict {
    pub kept: Vec<Found>,
    pub removed: Vec<Found>,
    /// Titik yang Anda tambah sendiri di halaman pencarian: (halaman, titik).
    pub manual: Vec<(usize, [f64; 2])>,
}

/// Bandingkan hasil yang diterima dengan titik yang masih ada sekarang.
pub fn classify(run: &Run, points: &[(usize, [f64; 2])]) -> Verdict {
    let near = |f: &Found, p: &(usize, [f64; 2])| {
        f.page == p.0 && (f.x - p.1[0]).hypot(f.y - p.1[1]) < (f.w.min(f.h) * 0.6).max(1.0)
    };
    let mut verdict = Verdict::default();
    for f in &run.found {
        if points.iter().any(|p| near(f, p)) {
            verdict.kept.push(f.clone());
        } else {
            verdict.removed.push(f.clone());
        }
    }
    for p in points {
        if run.found.iter().any(|f| f.page == p.0) && !run.found.iter().any(|f| near(f, p)) {
            verdict.manual.push(*p);
        }
    }
    verdict
}

/// Kepekaan yang paling memisahkan skor benar dari salah (F1 tertinggi). Tanpa contoh salah:
/// sedikit di bawah skor benar terendah.
pub fn best_threshold(positive: &[f64], negative: &[f64], fallback: f64) -> f64 {
    let clamp = |t: f64| t.clamp(0.6, 0.95);
    let Some(lowest) = positive.iter().copied().reduce(f64::min) else {
        return fallback;
    };
    if negative.is_empty() {
        return clamp(lowest - 0.01);
    }
    let mut candidates: Vec<f64> = positive.iter().chain(negative).copied().collect();
    candidates.sort_by(f64::total_cmp);
    candidates.dedup();
    let (mut best, mut best_f1) = (fallback, -1.0);
    for t in candidates {
        let tp = positive.iter().filter(|&&s| s >= t).count() as f64;
        let fp = negative.iter().filter(|&&s| s >= t).count() as f64;
        let fneg = positive.len() as f64 - tp;
        let f1 = if tp > 0.0 {
            2.0 * tp / (2.0 * tp + fp + fneg)
        } else {
            0.0
        };
        if f1 > best_f1 + 1e-9 || ((f1 - best_f1).abs() < 1e-9 && t < best) {
            best_f1 = f1;
            best = t;
        }
    }
    clamp(best - 0.005)
}

/// Dua citra sama ukuran dan hampir sama isinya.
fn redundant(a: &Img, b: &Img) -> bool {
    a.w == b.w
        && a.h == b.h
        && a.gray
            .iter()
            .zip(&b.gray)
            .map(|(x, y)| u32::from(x.abs_diff(*y)))
            .sum::<u32>()
            / (a.gray.len().max(1) as u32)
            < 12
}

fn add_distinct(list: &mut Vec<(Img, f64)>, img: Img, scale: f64, max: usize) {
    if list.len() < max && !list.iter().any(|(o, _)| redundant(o, &img)) {
        list.push((img, scale));
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// Pelajari koreksi (jalan di utas latar karena membaca citra halaman).
fn learn(
    pdf: Arc<Vec<u8>>,
    evaluated: &[(Run, Verdict)],
    previous: Option<&Calib>,
) -> Result<Calib, String> {
    let kept: Vec<f64> = evaluated
        .iter()
        .flat_map(|(_, v)| v.kept.iter().map(|f| f.score))
        .collect();
    let removed: Vec<f64> = evaluated
        .iter()
        .flat_map(|(_, v)| v.removed.iter().map(|f| f.score))
        .collect();
    let threshold = best_threshold(&kept, &removed, previous.map_or(0.8, |c| c.threshold));
    let mut cache: std::collections::HashMap<usize, (Img, f64)> = Default::default();
    let mut crop = |page: usize, x: f64, y: f64, w: f64, h: f64| -> Option<(Img, f64)> {
        if let std::collections::hash_map::Entry::Vacant(slot) = cache.entry(page) {
            let (pic, scale) =
                crate::render::page_to_pic_with(pdf.clone(), page, |w, h| 2400.0 / w.max(h))
                    .ok()?;
            slot.insert((
                Img {
                    gray: crate::deskew::gray(&pic.data),
                    w: pic.w,
                    h: pic.h,
                },
                f64::from(scale),
            ));
        }
        let (img, s) = cache.get(&page)?;
        let (x0, y0) = (((x - w / 2.0) * s).max(0.0), ((y - h / 2.0) * s).max(0.0));
        let c = img.crop(
            x0 as usize,
            y0 as usize,
            (x0 + w * s).ceil() as usize,
            (y0 + h * s).ceil() as usize,
        );
        (c.w >= 6 && c.h >= 6 && c.w * c.h <= MAX_PIXELS).then_some((c, *s))
    };
    let mut positives: Vec<(Img, f64)> = Vec::new();
    let mut negatives: Vec<(Img, f64)> = Vec::new();
    for (run, verdict) in evaluated {
        let w = median(run.found.iter().map(|f| f.w).collect());
        let h = median(run.found.iter().map(|f| f.h).collect());
        for &(page, p) in &verdict.manual {
            if let Some((img, s)) = crop(page, p[0], p[1], w, h) {
                add_distinct(&mut positives, img, s, MAX_TEMPLATES);
            }
        }
        for f in verdict.kept.iter().filter(|f| f.score < threshold + 0.05) {
            if let Some((img, s)) = crop(f.page, f.x, f.y, f.w, f.h) {
                add_distinct(&mut positives, img, s, MAX_TEMPLATES);
            }
        }
        for f in &verdict.removed {
            if let Some((img, s)) = crop(f.page, f.x, f.y, f.w, f.h) {
                add_distinct(&mut negatives, img, s, MAX_NEGATIVES);
            }
        }
    }
    let mut templates = previous.map(|c| c.templates.clone()).unwrap_or_default();
    templates.extend(positives.iter().filter_map(|(i, s)| Packed::pack(i, *s)));
    let skip = templates.len().saturating_sub(MAX_TEMPLATES);
    templates.drain(..skip);
    let mut all_negatives = previous.map(|c| c.negatives.clone()).unwrap_or_default();
    all_negatives.extend(negatives.iter().filter_map(|(i, s)| Packed::pack(i, *s)));
    let skip = all_negatives.len().saturating_sub(MAX_NEGATIVES);
    all_negatives.drain(..skip);
    Ok(Calib {
        threshold,
        templates,
        negatives: all_negatives,
    })
}

impl Viewer {
    /// Catat pencarian yang baru diterima.
    pub(crate) fn record_find(&mut self, mut run: Run) {
        if run.date.is_empty() {
            run.date = crate::progress_dialog::today();
        }
        if let Some(project) = &mut self.project {
            let mut log = project.takeoff.detect_log();
            log.runs.push(run);
            project.takeoff.set_detect_log(log);
        }
    }

    fn evaluated(&self) -> Vec<(Run, Verdict)> {
        let Some(project) = &self.project else {
            return Vec::new();
        };
        let takeoff = &project.takeoff;
        takeoff
            .detect_log()
            .runs
            .into_iter()
            .filter(|r| {
                takeoff
                    .item(r.item)
                    .is_some_and(|i| i.kind == ItemKind::Count)
            })
            .map(|r| {
                let verdict = classify(&r, &takeoff.count_points(r.item));
                (r, verdict)
            })
            .collect()
    }

    pub(crate) fn start_learning(&mut self, ctx: &egui::Context) {
        let evaluated = self.evaluated();
        let Some(project) = &self.project else {
            return;
        };
        let (pdf, previous) = (project.pdf.clone(), project.takeoff.detect_log().calib);
        let (slot, ctx) = (self.learn_slot.clone(), ctx.clone());
        self.start_task(move || {
            Task::spawn("Mempelajari koreksi", 1, ctx, move |progress| {
                let calib = learn(pdf, &evaluated, previous.as_ref())?;
                let note = format!(
                    "Tersimpan: {} contoh, {} contoh salah, kemiripan awal {:.0}%",
                    calib.templates.len(),
                    calib.negatives.len(),
                    calib.threshold * 100.0
                );
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some(calib);
                }
                progress.step();
                Ok(note)
            })
        });
    }

    pub(crate) fn take_learn_result(&mut self) {
        let Some(calib) = self.learn_slot.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        if let Some(project) = &mut self.project {
            let mut log = project.takeoff.detect_log();
            log.calib = Some(calib);
            project.takeoff.set_detect_log(log);
        }
    }

    pub(crate) fn history_form(&mut self, ctx: &egui::Context) -> bool {
        let evaluated = self.evaluated();
        let calib = self
            .project
            .as_ref()
            .and_then(|p| p.takeoff.detect_log().calib);
        let count = |f: fn(&Verdict) -> usize| evaluated.iter().map(|(_, v)| f(v)).sum::<usize>();
        let (_, removed, manual) = (
            count(|v| v.kept.len()),
            count(|v| v.removed.len()),
            count(|v| v.manual.len()),
        );
        let names: Vec<String> = evaluated
            .iter()
            .map(|(run, _)| {
                self.project
                    .as_ref()
                    .and_then(|p| p.takeoff.item(run.item))
                    .map_or_else(|| "Simbol".to_owned(), |i| i.name.clone())
            })
            .collect();
        let (mut csv, mut reset, mut close) = (false, false, false);
        let response = dialog::show(
            ctx,
            "riwayat-cari-simbol",
            Size::Medium,
            "Riwayat dan pelajari",
            |ui| {
                if evaluated.is_empty() {
                    dialog::text(
                        ui,
                        "Belum ada pencarian yang tercatat. Riwayat terbentuk setelah Anda memakai Cari simbol.",
                    );
                }
                for (n, (run, v)) in evaluated.iter().enumerate().rev().take(6) {
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "{} · {} diterima, {} ditolak",
                            names[n],
                            v.kept.len() + v.removed.len(),
                            v.removed.len()
                        ));
                        ui.with_layout(
                            eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                            |ui| {
                                ui.weak(short_date(&run.date));
                            },
                        );
                    });
                }
                dialog::caption(
                    ui,
                    &calib.as_ref().map_or_else(
                        || "Pelajaran dipakai untuk pencarian berikutnya.".to_owned(),
                        |c| format!("Pelajaran aktif: kemiripan awal {:.0}%, {} contoh, {} contoh salah. Dipakai untuk pencarian berikutnya.", c.threshold * 100.0, c.templates.len(), c.negatives.len()),
                    ),
                );
                dialog::footer(
                    ui,
                    |ui| {
                        if calib.is_some() {
                            reset = dialog::button(ui, Kind::Danger, "Hapus pelajaran").clicked();
                        }
                    },
                    |ui| {
                        // Tombol pertama berada paling kanan.
                        close = dialog::button(ui, Kind::Primary, "Tutup").clicked();
                        csv = dialog::button(ui, Kind::Plain, "Simpan CSV").clicked();
                    },
                );
            },
        );
        if csv {
            let mut text = String::from(
                "Pencarian,Tanggal,Diterima,Benar,Salah,Terlewat,Kemiripan
",
            );
            for (n, (run, v)) in evaluated.iter().enumerate() {
                text.push_str(&format!(
                    "\"{}\",{},{},{},{},{},{:.0}%
",
                    names[n].replace('"', "\"\""),
                    run.date,
                    run.found.len(),
                    v.kept.len(),
                    v.removed.len(),
                    v.manual.len(),
                    run.threshold * 100.0
                ));
            }
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_file_name("riwayat-cari-simbol.csv")
                .save_file()
            {
                match std::fs::write(&path, text) {
                    Ok(()) => self.toast("Riwayat disimpan".into(), true),
                    Err(e) => self.toast(format!("Gagal menyimpan: {e}"), false),
                }
            }
        }
        // Menutup riwayat memakai koreksi Anda untuk pencarian berikutnya.
        if close && removed + manual > 0 {
            self.start_learning(ctx);
        }
        if reset && let Some(project) = &mut self.project {
            let mut log = project.takeoff.detect_log();
            log.calib = None;
            project.takeoff.set_detect_log(log);
            self.toast("Pelajaran dihapus".into(), false);
        }
        !(close || response.should_close())
    }
}

/// "02/11" dari "2026-11-02"; kosong bila tidak ada.
fn short_date(iso: &str) -> String {
    if crate::progress::is_iso_date(iso) {
        format!("{}/{}", &iso[8..10], &iso[5..7])
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(x: f64, score: f64) -> Found {
        Found {
            turned: false,
            page: 0,
            x,
            y: 10.0,
            w: 20.0,
            h: 20.0,
            score,
        }
    }

    #[test]
    fn deleted_hits_are_wrong_and_extra_points_are_missed() {
        let run = Run {
            date: String::new(),
            item: 1,
            threshold: 0.8,
            template: None,
            found: vec![found(10.0, 0.9), found(100.0, 0.82), found(200.0, 0.81)],
        };
        // Pemilik menghapus hasil di x=100 dan menambah titik di x=300 secara manual.
        let points = [(0, [10.0, 10.0]), (0, [200.0, 10.0]), (0, [300.0, 10.0])];
        let verdict = classify(&run, &points);
        assert_eq!(verdict.kept.len(), 2);
        assert_eq!(verdict.removed.len(), 1);
        assert_eq!(verdict.removed[0].x, 100.0);
        assert_eq!(verdict.manual, vec![(0, [300.0, 10.0])]);
    }

    #[test]
    fn threshold_separates_right_from_wrong() {
        let t = best_threshold(&[0.95, 0.9, 0.88], &[0.82, 0.8], 0.8);
        assert!((0.82..=0.88).contains(&t), "{t}");
        assert!((best_threshold(&[0.9, 0.85], &[], 0.8) - 0.84).abs() < 1e-9);
        assert_eq!(best_threshold(&[], &[0.7], 0.8), 0.8);
    }

    #[test]
    fn packed_image_round_trips_and_big_ones_are_refused() {
        let img = Img {
            gray: (0..64).collect(),
            w: 8,
            h: 8,
        };
        assert_eq!(
            Packed::pack(&img, 2.0).unwrap().unpack().unwrap().gray,
            img.gray
        );
        assert!(
            Packed::pack(
                &Img {
                    gray: vec![0; 200 * 200],
                    w: 200,
                    h: 200
                },
                1.0
            )
            .is_none()
        );
    }
}
