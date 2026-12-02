//! Baca area di semua lembar. Port dari `PDFKill/src/pdf/zones.js` dan `features/zones.js`:
//! satu area ditunjuk di satu lembar (skala di title block, nomor, atau judul gambar), disimpan
//! sebagai pecahan ukuran halaman, lalu dibaca dari teks PDF di lembar lain. Hasil ditinjau dulu.

use std::sync::{Arc, Mutex};

use eframe::egui;
use regex::Regex;

use crate::background::Task;
use crate::dialog::{self, Size};
use crate::extract::Char;
use crate::sheets;
use crate::takeoff::M_PER_PAPER_PT;
use crate::theme::tokens;
use crate::viewer::Viewer;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Scale,
    No,
    Title,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Scale => "Skala (1:n)",
            Kind::No => "Nomor lembar",
            Kind::Title => "Judul lembar",
        }
    }
}

/// Penyebut skala (1:n) dari teks area; menerima "1:450", "SKALA 1/200", "1 : 50".
pub fn ratio(text: &str) -> Option<u32> {
    let thousands = Regex::new(r"[,.]\s*(\d{3})\b").expect("pola tetap");
    let clean = thousands.replace_all(text, "$1");
    let re = Regex::new(r"(?:^|[^\d])1\s*[:/]\s*(\d{1,5})(?:[^\d]|$)").expect("pola tetap");
    re.captures_iter(&clean)
        .filter_map(|m| m[1].parse::<u32>().ok())
        .find(|r| (1..=5000).contains(r))
}

/// Teks huruf yang pusatnya di dalam kotak `[x0, y0, x1, y1]` (titik halaman), per baris.
pub fn text_in(chars: &[Char], area: [f64; 4]) -> String {
    let inside: Vec<Char> = chars
        .iter()
        .filter(|c| {
            let (cx, cy) = ((c.origin.x + c.end.x) / 2.0, c.origin.y - c.size * 0.35);
            cx >= area[0] && cx <= area[2] && cy >= area[1] && cy <= area[3]
        })
        .cloned()
        .collect();
    sheets::lines(&inside)
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

pub struct Row {
    pub page: usize,
    /// Nilai terbaca: penyebut skala atau teks; `None` = tidak terbaca.
    pub value: Option<String>,
}

pub type Slot = Arc<Mutex<Option<(Kind, Vec<Row>)>>>;

pub enum ZoneForm {
    Ask {
        page: usize,
        rel: [f64; 4],
        kind: Kind,
        all: bool,
    },
    Review {
        kind: Kind,
        rows: Vec<Row>,
    },
}

impl Viewer {
    /// Kotak (titik halaman) sudah ditunjuk: tanya isi area dan cakupannya.
    pub(crate) fn open_zone(&mut self, page: usize, a: [f64; 2], b: [f64; 2]) {
        let Some(&(w, h)) = self.sizes.get(page) else {
            return;
        };
        let (w, h) = (f64::from(w), f64::from(h));
        let rel = [
            a[0].min(b[0]) / w,
            a[1].min(b[1]) / h,
            a[0].max(b[0]) / w,
            a[1].max(b[1]) / h,
        ];
        self.zone_form = Some(ZoneForm::Ask {
            page,
            rel,
            kind: Kind::Scale,
            all: true,
        });
    }

    fn read_zone(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        rel: [f64; 4],
        kind: Kind,
        all: bool,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let pages: Vec<usize> = if all {
            (0..self.sizes.len()).collect()
        } else {
            vec![page]
        };
        let (pdf, slot, ctx) = (project.pdf.clone(), self.zone_slot.clone(), ctx.clone());
        self.start_task(move || {
            Task::spawn(
                "Membaca area di lembar",
                pages.len(),
                ctx,
                move |progress| {
                    let doc = hayro::hayro_syntax::Pdf::new(pdf).map_err(|e| format!("{e:?}"))?;
                    let list = doc.pages();
                    let cache = hayro::hayro_interpret::InterpreterCache::new();
                    let settings = hayro::hayro_interpret::InterpreterSettings::default();
                    let mut rows = Vec::new();
                    for &p in &pages {
                        if progress.cancelled() {
                            break;
                        }
                        let value = list.get(p).and_then(|sheet| {
                            let (w, h) = sheet.render_dimensions();
                            let (w, h) = (f64::from(w), f64::from(h));
                            let area = [rel[0] * w, rel[1] * h, rel[2] * w, rel[3] * h];
                            let content = crate::extract::page_content(sheet, &cache, &settings);
                            let text = text_in(&content.chars, area);
                            match kind {
                                Kind::Scale => ratio(&text).map(|r| r.to_string()),
                                _ => Some(text).filter(|t| !t.trim().is_empty()),
                            }
                        });
                        rows.push(Row { page: p, value });
                        progress.step();
                    }
                    let read = rows.iter().filter(|r| r.value.is_some()).count();
                    if let Ok(mut slot) = slot.lock() {
                        *slot = Some((kind, rows));
                    }
                    Ok(format!("{read} lembar terbaca; tinjau lalu terapkan"))
                },
            )
        });
    }

    pub(crate) fn take_zone_result(&mut self) {
        if let Some((kind, rows)) = self.zone_slot.lock().ok().and_then(|mut s| s.take()) {
            self.zone_form = Some(ZoneForm::Review { kind, rows });
        }
    }

    pub(crate) fn zone_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.zone_form.take() else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(
            ctx,
            "baca-area",
            Size::Medium,
            "Baca area di semua lembar",
            |ui| {
                match &mut form {
                    ZoneForm::Ask { kind, all, .. } => {
                        dialog::text(
                            ui,
                            "Posisi area dipakai di lembar lain sebagai pecahan ukuran halaman; teks dibaca dari PDF (halaman pindaian belum terbaca).",
                        );
                        dialog::text(ui, "Isi area");
                        dialog::choices(
                            ui,
                            kind,
                            &[
                                (Kind::Scale, "Skala"),
                                (Kind::No, "Nomor"),
                                (Kind::Title, "Judul"),
                            ],
                        );
                        dialog::text(ui, "Baca di");
                        dialog::choices(
                            ui,
                            all,
                            &[(true, "Semua halaman"), (false, "Halaman ini saja")],
                        );
                    }
                    ZoneForm::Review { kind, rows } => {
                        let ok = rows.iter().filter(|r| r.value.is_some()).count();
                        dialog::text(
                            ui,
                            &format!(
                                "{}: {ok} dari {} halaman terbaca.",
                                kind.label(),
                                rows.len()
                            ),
                        );
                        for row in rows.iter().filter(|r| r.value.is_some()).take(12) {
                            let value = row.value.clone().unwrap_or_default();
                            let shown = if *kind == Kind::Scale {
                                format!("1:{value}")
                            } else {
                                value
                            };
                            dialog::text(ui, &format!("Hal. {}: {shown}", row.page + 1));
                        }
                        if ok > 12 {
                            dialog::text(ui, &format!("… dan {} halaman lain", ok - 12));
                        }
                        dialog::warning(
                            ui,
                            "Isian yang sudah ada di halaman itu akan diganti (bisa diurungkan untuk skala).",
                        );
                    }
                }
                ui.add_space(tokens::SPACE_2);
                let ok = match &form {
                    ZoneForm::Ask { .. } => true,
                    ZoneForm::Review { rows, .. } => rows.iter().any(|r| r.value.is_some()),
                };
                let label = if matches!(form, ZoneForm::Ask { .. }) {
                    "Baca"
                } else {
                    "Terapkan"
                };
                let (no, yes) = dialog::actions(ui, "Batal", (label, ok));
                apply = yes;
                cancel = no;
            },
        );
        if cancel || response.should_close() {
            return;
        }
        if !apply {
            self.zone_form = Some(form);
            return;
        }
        match form {
            ZoneForm::Ask {
                page,
                rel,
                kind,
                all,
            } => self.read_zone(ctx, page, rel, kind, all),
            ZoneForm::Review { kind, rows } => self.apply_zone(kind, rows),
        }
    }

    fn apply_zone(&mut self, kind: Kind, rows: Vec<Row>) {
        let Some(project) = &mut self.project else {
            return;
        };
        let mut done = 0;
        match kind {
            Kind::Scale => {
                let list: Vec<(usize, f64)> = rows
                    .iter()
                    .filter_map(|r| {
                        Some((
                            r.page,
                            f64::from(r.value.as_ref()?.parse::<u32>().ok()?) * M_PER_PAPER_PT,
                        ))
                    })
                    .collect();
                done = list.len();
                project.takeoff.set_scales(&list);
            }
            Kind::No | Kind::Title => {
                for row in rows {
                    let Some(value) = row.value else { continue };
                    let old = project.sheets.get(row.page).cloned().unwrap_or_default();
                    let (no, title) = if kind == Kind::No {
                        (value, old.title)
                    } else {
                        (old.no, value)
                    };
                    project.sheets.set(row.page, &no, &title, false);
                    done += 1;
                }
                project.sheets_rev += 1;
            }
        }
        self.toast(
            format!("{} diterapkan pada {done} halaman", kind.label()),
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hayro::kurbo::Point;

    #[test]
    fn scale_text_variants() {
        assert_eq!(ratio("SKALA 1:100"), Some(100));
        assert_eq!(ratio("SCALE 1/200"), Some(200));
        assert_eq!(ratio("1 : 50"), Some(50));
        assert_eq!(ratio("1:1,000"), Some(1000));
        assert_eq!(ratio("1:99999"), None);
        assert_eq!(ratio("A-101"), None);
    }

    #[test]
    fn only_letters_inside_the_area_are_read() {
        let word = |t: &str, x: f64, y: f64| -> Vec<Char> {
            t.chars()
                .enumerate()
                .map(|(i, c)| Char {
                    text: c.to_string(),
                    origin: Point::new(x + i as f64 * 6.0, y),
                    end: Point::new(x + (i + 1) as f64 * 6.0, y),
                    size: 10.0,
                })
                .collect()
        };
        let chars = [word("1:100", 10.0, 20.0), word("LUAR", 200.0, 20.0)].concat();
        assert_eq!(text_in(&chars, [0.0, 0.0, 60.0, 40.0]), "1:100");
    }
}
