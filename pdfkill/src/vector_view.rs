//! Vektorkan: garis tegak dan mendatar pada halaman pindaian menjadi ruas vektor yang dipakai Snap
//! dan Ruangan. Gambar asli tidak diubah; ruas disimpan per halaman di bagian `raster` takeoff
//! (format sama dengan aplikasi lama: larik datar x1,y1,x2,y2).

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Painter, Pos2, Stroke};
use hayro::kurbo::Point as P;
use serde_json::{Value, json};

use crate::background::Task;
use crate::measure::Projection;
use crate::takeoff::Takeoff;
use crate::vectorize::{self, Params};
use crate::viewer::Viewer;

pub type Slot = Arc<Mutex<Option<(usize, Vec<f64>)>>>;

/// Lebih banyak dari ini dianggap arsiran atau derau.
const MAX_SEGS: usize = 60_000;

impl Takeoff {
    /// Ruas hasil vektorisasi satu halaman, titik halaman.
    pub fn raster(&self, page: usize) -> Vec<[P; 2]> {
        let list = self
            .data
            .extra
            .get("raster")
            .and_then(|r| r[page.to_string()].as_array());
        let numbers: Vec<f64> = list
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect();
        numbers
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| [P::new(c[0], c[1]), P::new(c[2], c[3])])
            .collect()
    }

    pub fn has_raster(&self, page: usize) -> bool {
        self.data.extra.get("raster").is_some_and(|r| {
            r[page.to_string()]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        })
    }

    /// Simpan atau hapus (`None`) ruas satu halaman; bukan langkah urungkan.
    pub fn set_raster(&mut self, page: usize, segs: Option<Vec<f64>>) {
        let entry = self.data.extra.entry("raster").or_insert_with(|| json!({}));
        if !entry.is_object() {
            *entry = json!({});
        }
        let key = page.to_string();
        match segs.filter(|s| !s.is_empty()) {
            Some(list) => {
                let rounded: Vec<f64> = list.iter().map(|n| (n * 10.0).round() / 10.0).collect();
                entry[&key] = json!(rounded);
            }
            None => {
                if let Some(object) = entry.as_object_mut() {
                    object.remove(&key);
                }
            }
        }
        self.revision += 1;
    }
}

impl Viewer {
    pub(crate) fn vectorize_page(&mut self, ctx: &egui::Context) {
        let Some(project) = &self.project else {
            return;
        };
        let (pdf, page, slot, ctx) = (
            project.pdf.clone(),
            self.page_at(self.center.1),
            self.vector_slot.clone(),
            ctx.clone(),
        );
        self.start_task(move || {
            Task::spawn("Memvektorkan halaman", 100, ctx, move |progress| {
                let (pic, scale) = crate::render::page_to_pic_with(pdf.clone(), page, |w, h| (3000.0 / w.max(h)).min(4.0))?;
                let gray = crate::deskew::gray(&pic.data);
                let s = f64::from(scale);
                // Kotak teks (bila ada lapisan teks) dikecualikan.
                let boxes: Vec<[f64; 4]> = hayro::hayro_syntax::Pdf::new(pdf)
                    .ok()
                    .and_then(|doc| {
                        let pages = doc.pages();
                        let sheet = pages.get(page)?;
                        let content = crate::extract::page_content(
                            sheet,
                            &hayro::hayro_interpret::InterpreterCache::new(),
                            &hayro::hayro_interpret::InterpreterSettings::default(),
                        );
                        Some(crate::extract::line_boxes(&content.chars))
                    })
                    .unwrap_or_default()
                    .into_iter()
                    .map(|b| [b[0] * s, b[1] * s, b[2] * s, b[3] * s])
                    .collect();
                let mut shown = 0;
                let found = vectorize::vectorize(&gray, pic.w, pic.h, &Params::for_scale(s, 0.18), &boxes, |f| {
                    while shown < ((f * 100.0) as usize).min(99) {
                        progress.step();
                        shown += 1;
                    }
                    !progress.cancelled()
                })?;
                if found.segs.len() > MAX_SEGS {
                    return Err(format!("Terlalu banyak ruas ({}); halaman ini kemungkinan penuh arsiran", found.segs.len()));
                }
                if found.segs.len() < 40 {
                    return Err("Hampir tidak ada garis ditemukan; luruskan halaman dulu atau halaman ini bukan gambar garis".into());
                }
                let flat: Vec<f64> = found.segs.iter().flatten().map(|&n| f64::from(n) / s).collect();
                let message = format!(
                    "{} ruas ({} mendatar, {} tegak); Snap dan Ruangan memakainya",
                    found.segs.len(),
                    found.horizontal,
                    found.vertical
                );
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some((page, flat));
                }
                Ok(message)
            })
        });
    }

    pub(crate) fn take_vector_result(&mut self) {
        let Some((page, flat)) = self.vector_slot.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        if let Some(project) = &mut self.project {
            project.takeoff.set_raster(page, Some(flat));
        }
        self.snaps.remove(&page);
        self.ribbon.set_vector_hidden(false);
    }

    pub(crate) fn toggle_vector_layer(&mut self) {
        let show = self.ribbon.settings.vector_hidden;
        self.ribbon.set_vector_hidden(!show);
        let note = if show {
            "Lapisan vektor ditampilkan"
        } else {
            "Lapisan vektor disembunyikan"
        };
        self.toast(note.into(), false);
    }

    /// Ruas hasil vektorisasi sebagai garis oranye tipis di atas halaman.
    pub(crate) fn draw_vector(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        if self.ribbon.settings.vector_hidden {
            return;
        }
        let stroke = Stroke::new(1.0, egui::Color32::from_rgb(255, 149, 0));
        let screen = painter.clip_rect();
        for page in pages.clone() {
            let Some(&(w, _)) = self.sizes.get(page) else {
                continue;
            };
            if !project.takeoff.has_raster(page) {
                continue;
            }
            let at =
                |p: P| -> Pos2 { view.screen(p.x - f64::from(w) / 2.0, p.y + self.tops[page]) };
            for [a, b] in project.takeoff.raster(page) {
                let (a, b) = (at(a), at(b));
                if screen.intersects(egui::Rect::from_two_pos(a, b).expand(1.0)) {
                    painter.line_segment([a, b], stroke);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raster_segments_round_trip_and_clear() {
        let mut t = Takeoff::default();
        assert!(!t.has_raster(2));
        t.set_raster(2, Some(vec![0.0, 0.0, 10.04, 0.0, 5.0, 5.0, 5.0, 50.0]));
        assert_eq!(t.raster(2).len(), 2);
        assert_eq!(t.raster(2)[0][1], P::new(10.0, 0.0));
        t.set_raster(2, None);
        assert!(!t.has_raster(2) && t.raster(2).is_empty());
    }
}
