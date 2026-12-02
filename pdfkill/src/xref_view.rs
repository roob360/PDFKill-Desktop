//! Tautan rujukan antar lembar: teks seperti "lihat A-501" di gambar menjadi kotak yang bisa
//! diklik menuju lembar bernomor A-501. Port dari `PDFKill/src/pdf/xref.js`. Hanya nomor yang ada
//! di tab Lembar yang ditautkan, dan nomor ganda dibuang karena tautannya ambigu.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Painter, Rect, Stroke, StrokeKind};
use regex::Regex;

use crate::measure::Projection;
use crate::sheets::{self, Line};
use crate::theme::{color, palette};
use crate::viewer::Viewer;

#[derive(Clone, Debug, PartialEq)]
pub struct Ref {
    pub page: usize,
    /// Kotak `[x0, y0, x1, y1]` di halaman asal, satuan titik.
    pub area: [f64; 4],
}

fn normalize(no: &str) -> String {
    no.to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect()
}

/// Nomor ternormalisasi ke halaman; nomor kembar dibuang.
pub fn index(data: &sheets::Data) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    let mut dup = std::collections::HashSet::new();
    for (page, sheet) in &data.sheets {
        let key = normalize(&sheet.no);
        let Ok(page) = page.parse::<usize>() else {
            continue;
        };
        if key.is_empty() {
            continue;
        }
        if map.insert(key.clone(), page).is_some() {
            dup.insert(key);
        }
    }
    for key in dup {
        map.remove(&key);
    }
    map
}

/// Rujukan di baris teks `lines`; rujukan ke halaman sendiri (title block) dilewati.
pub fn find(lines: &[Line], index: &HashMap<String, usize>, current: usize) -> Vec<Ref> {
    let candidate = Regex::new(r"(?:^|[^A-Za-z0-9])([A-Za-z]{1,3})[-. ]?(\d{1,4}(?:\.\d{1,2})?[A-Za-z]?)(?:[^A-Za-z0-9]|$)").expect("pola tetap");
    let mut out = Vec::new();
    for line in lines {
        let total = line.text.chars().count().max(1) as f64;
        for m in candidate.captures_iter(&line.text) {
            let (head, tail) = (m.get(1).unwrap(), m.get(2).unwrap());
            let Some(&page) = index.get(&normalize(&format!("{}{}", head.as_str(), tail.as_str())))
            else {
                continue;
            };
            if page == current {
                continue;
            }
            let start = line.text[..head.start()].chars().count() as f64 / total;
            let end = line.text[..tail.end()].chars().count() as f64 / total;
            out.push(Ref {
                page,
                area: [
                    line.x + line.w * start,
                    line.y,
                    line.x + line.w * end,
                    line.y + line.h,
                ],
            });
        }
    }
    out
}

impl Viewer {
    pub(crate) fn toggle_xref(&mut self) {
        self.xref_on = !self.xref_on;
        self.xref.clear();
        let message = if !self.xref_on {
            "Tautan rujukan mati"
        } else if self
            .project
            .as_ref()
            .is_some_and(|p| index(&p.sheets).is_empty())
        {
            "Tautan rujukan nyala, tetapi tab Lembar belum punya nomor; isi atau Baca otomatis dulu"
        } else {
            "Tautan rujukan nyala; klik kotak biru untuk melompat"
        };
        self.toast(message.into(), false);
    }

    /// Baca teks satu halaman bila belum, lalu simpan rujukannya.
    fn read_xref(&mut self, page: usize) {
        let Some(project) = &self.project else {
            return;
        };
        let map = index(&project.sheets);
        let list = (|| {
            let pdf = hayro::hayro_syntax::Pdf::new(project.pdf.clone()).ok()?;
            let pages = pdf.pages();
            let sheet = pages.get(page)?;
            let content = crate::extract::page_content(
                sheet,
                &hayro::hayro_interpret::InterpreterCache::new(),
                &hayro::hayro_interpret::InterpreterSettings::default(),
            );
            Some(find(&sheets::lines(&content.chars), &map, page))
        })();
        self.xref.insert(page, list.unwrap_or_default());
    }

    pub(crate) fn draw_xref(
        &mut self,
        ui: &egui::Ui,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        if !self.xref_on {
            return;
        }
        // Satu halaman baru per bingkai agar gulir tidak tersendat.
        if let Some(page) = pages.clone().find(|p| !self.xref.contains_key(p)) {
            self.read_xref(page);
            ui.ctx().request_repaint();
        }
        let t = palette(painter.ctx());
        let (pointer, click) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.primary_clicked()));
        let mut jump = None;
        for page in pages.clone() {
            let (Some(refs), Some(&(w, _))) = (self.xref.get(&page), self.sizes.get(page)) else {
                continue;
            };
            for r in refs {
                let at = |x: f64, y: f64| view.screen(x - f64::from(w) / 2.0, y + self.tops[page]);
                let area = Rect::from_min_max(at(r.area[0], r.area[1]), at(r.area[2], r.area[3]))
                    .expand(1.5);
                let tone = color(t.accent);
                painter.rect_filled(
                    area,
                    2.0,
                    Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), 36),
                );
                painter.rect_stroke(area, 2.0, Stroke::new(1.0, tone), StrokeKind::Outside);
                if pointer.is_some_and(|p| area.contains(p)) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if click {
                        jump = Some(r.page);
                    }
                }
            }
        }
        if let Some(page) = jump {
            self.go_to(page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_unique_sheet_numbers_are_linked() {
        let mut data = sheets::Data::default();
        data.set(0, "A-101", "Denah", false);
        data.set(1, "A-501", "Detail", false);
        data.set(2, "S-1", "x", false);
        data.set(3, "S-1", "y", false);
        let map = index(&data);
        assert_eq!(map.get("A501"), Some(&1));
        assert!(!map.contains_key("S1"), "kembar dibuang");
        let line = |t: &str| Line {
            text: t.into(),
            x: 100.0,
            y: 50.0,
            w: t.len() as f64 * 5.0,
            h: 10.0,
        };
        let refs = find(
            &[line("lihat A-501"), line("ST 12"), line("A-101 (ini)")],
            &map,
            0,
        );
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].page, 1);
        assert!(refs[0].area[0] > 100.0);
    }
}
