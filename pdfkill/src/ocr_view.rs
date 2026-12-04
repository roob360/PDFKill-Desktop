//! Tinjau OCR: hasil baca ditampilkan di panel kanan, baris yang kurang yakin ditandai,
//! koreksi disimpan sebagai lapisan teks tak terlihat pada salinan PDF.

use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Layout, Margin, Painter, Rect, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};

use crate::dialog;
use crate::icons::{self, Icon};
use crate::measure::Projection;
use crate::ocr::Line;
use crate::overlay_text;
use crate::panel::width;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

/// Keyakinan di bawah ini ditandai "perlu dicek".
const DOUBT: f32 = 0.8;

/// Hasil dari utas OCR: (simpan lapisan teks?, baris per halaman).
pub type Slot = Arc<Mutex<Option<(bool, Vec<(usize, Vec<Line>)>)>>>;

pub struct Entry {
    line: Line,
    text: String,
    checked: bool,
}

impl Entry {
    fn doubtful(&self) -> bool {
        self.line.conf < DOUBT && !self.checked && self.text == self.line.text
    }
}

pub struct Review {
    pages: Vec<(usize, Vec<Entry>)>,
    selected: Option<(usize, usize)>,
    layer: bool,
}

impl Review {
    fn doubts(&self) -> usize {
        self.pages
            .iter()
            .flat_map(|(_, lines)| lines)
            .filter(|e| e.doubtful())
            .count()
    }

    fn count(&self) -> usize {
        self.pages.iter().map(|(_, lines)| lines.len()).sum()
    }
}

impl Viewer {
    /// Bila utas OCR sudah menaruh hasil, buka panel tinjau.
    pub(crate) fn take_ocr_result(&mut self) {
        let Some((layer, pages)) = self.ocr_slot.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        let pages: Vec<_> = pages
            .into_iter()
            .map(|(page, lines)| {
                let entries = lines
                    .into_iter()
                    .map(|line| Entry {
                        text: line.text.clone(),
                        line,
                        checked: false,
                    })
                    .collect();
                (page, entries)
            })
            .collect();
        let first = pages.first().map(|(page, _)| *page);
        self.ocr_review = Some(Review {
            pages,
            selected: None,
            layer,
        });
        if let Some(page) = first {
            self.go_to(page);
        }
    }

    /// Kotak baris di atas halaman: biru, jingga bila perlu dicek, tebal bila terpilih.
    pub(crate) fn draw_ocr(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some(review) = &self.ocr_review else {
            return;
        };
        let t = palette(painter.ctx());
        for (p, (page, entries)) in review.pages.iter().enumerate() {
            if !pages.contains(page) {
                continue;
            }
            let Some(&(w, _)) = self.sizes.get(*page) else {
                continue;
            };
            for (i, e) in entries.iter().enumerate() {
                let at = |x: f32, y: f32| {
                    view.screen(
                        f64::from(x) - f64::from(w) / 2.0,
                        f64::from(y) + self.tops[*page],
                    )
                };
                let rect = Rect::from_two_pos(at(e.line.x0, e.line.y0), at(e.line.x1, e.line.y1));
                let tone = if e.doubtful() { t.warning } else { t.accent };
                let chosen = review.selected == Some((p, i));
                painter.rect(
                    rect,
                    CornerRadius::same(2),
                    color([tone[0], tone[1], tone[2], if chosen { 70 } else { 28 }]),
                    Stroke::new(if chosen { 2.0 } else { 1.0 }, color(tone)),
                    StrokeKind::Inside,
                );
            }
        }
    }

    pub(crate) fn ocr_panel(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.ocr_review.is_none() {
            return;
        }
        let t = palette(ui.ctx());
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        let mut jump = None;
        let (mut cancel, mut save, mut write) = (false, false, None);
        egui::Area::new(egui::Id::unique("panel-ocr"))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(color(t.surface))
                    .stroke(Stroke::new(1.0, color(t.line)))
                    .corner_radius(CornerRadius::same(tokens::RADIUS_LG as u8))
                    .shadow(theme::shadow())
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(width() - 38.0);
                        ui.set_height(height - 38.0);
                        (jump, cancel, save, write) = self.ocr_content(ui);
                    });
            });
        if let Some(page) = jump {
            self.go_to(page);
        }
        if let Some((p, i)) = write {
            self.write_ocr_line(p, i);
        }
        if cancel {
            self.ocr_review = None;
        } else if save {
            self.save_ocr_review();
        }
    }

    /// Tulis teks hasil koreksi baris (p, i) ke halaman: dokumen diganti, bisa diurungkan.
    fn write_ocr_line(&mut self, p: usize, i: usize) {
        let Some((page, entry)) = self
            .ocr_review
            .as_ref()
            .and_then(|r| r.pages.get(p))
            .and_then(|(page, l)| l.get(i).map(|e| (*page, e)))
        else {
            return;
        };
        let l = &entry.line;
        let rect = [l.x0, l.y0, l.x1, l.y1].map(f64::from);
        let text = entry.text.clone();
        match self.rewrite_scan_line(page, rect, &text) {
            Ok(()) => {
                if let Some(e) = self
                    .ocr_review
                    .as_mut()
                    .and_then(|r| r.pages.get_mut(p))
                    .and_then(|(_, l)| l.get_mut(i))
                {
                    // Baris ini sudah tertulis di halaman; sekarang ia bacaan aslinya.
                    e.line.text = text;
                    e.checked = true;
                }
                self.toast("Teks ditulis ke halaman".into(), true);
            }
            Err(error) => self.toast(error, false),
        }
    }

    /// Isi panel; hasilnya (lompat ke halaman, batal, simpan, baris yang ditulis ke halaman).
    #[allow(clippy::type_complexity)]
    fn ocr_content(&mut self, ui: &mut Ui) -> (Option<usize>, bool, bool, Option<(usize, usize)>) {
        let t = palette(ui.ctx());
        let Some(review) = &mut self.ocr_review else {
            return (None, false, false, None);
        };
        ui.label(egui::RichText::new("Tinjau OCR").font(theme::strong(tokens::FONT_HEADING)));
        let doubts = review.doubts();
        let summary = if doubts == 0 {
            format!("{} baris", review.count())
        } else {
            format!("{} baris · {doubts} perlu dicek", review.count())
        };
        ui.label(
            egui::RichText::new(summary)
                .color(color(t.text_2))
                .size(tokens::FONT_CAPTION),
        );
        ui.add_space(tokens::SPACE_2);

        let mut jump = None;
        let mut write = None;
        let editor = if review.selected.is_some() { 80.0 } else { 0.0 };
        let list =
            (ui.available_height() - 2.0 * tokens::CONTROL_MD - 3.0 * tokens::SPACE_2 - editor)
                .max(60.0);
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (p, (page, entries)) in review.pages.iter_mut().enumerate() {
                    for (i, e) in entries.iter_mut().enumerate() {
                        let (rect, response) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                        let chosen = review.selected == Some((p, i));
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &e.text)
                        });
                        if chosen {
                            ui.painter().rect_filled(
                                rect,
                                tokens::RADIUS_CONTROL,
                                color(t.accent_soft),
                            );
                        } else if response.hovered() {
                            ui.painter()
                                .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
                        }
                        let c = pos2(rect.left() + 18.0, rect.center().y);
                        if e.doubtful() {
                            let spot = Rect::from_center_size(c, vec2(tokens::ICON, tokens::ICON));
                            icons::paint(ui, Icon::Info, spot, 16.0, color(t.warning));
                        } else {
                            let stroke = Stroke::new(1.6, color(t.success));
                            let tick = vec![
                                c + vec2(-5.0, 0.0),
                                c + vec2(-1.5, 3.5),
                                c + vec2(5.0, -4.0),
                            ];
                            ui.painter().line(tick, stroke);
                        }
                        let name = Rect::from_min_max(
                            pos2(rect.left() + 36.0, rect.top()),
                            pos2(rect.right() - 52.0, rect.bottom()),
                        );
                        ui.painter_at(name).text(
                            name.left_center(),
                            Align2::LEFT_CENTER,
                            &e.text,
                            theme::body(tokens::FONT_BODY),
                            color(if chosen { t.accent } else { t.text }),
                        );
                        ui.painter().text(
                            pos2(rect.right() - 8.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            format!("{:.0}%", e.line.conf * 100.0),
                            theme::body(tokens::FONT_CAPTION),
                            color(t.text_2),
                        );
                        if response.clicked() {
                            review.selected = Some((p, i));
                            e.checked = true;
                            jump = Some(*page);
                        }
                    }
                }
            });

        if let Some((p, i)) = review.selected
            && let Some(entry) = review.pages.get_mut(p).and_then(|(_, l)| l.get_mut(i))
        {
            ui.add_space(tokens::SPACE_2);
            let width = ui.available_width();
            dialog::field(ui, &mut entry.text, "Teks baris", width);
            if entry.text != entry.line.text {
                ui.add_space(tokens::SPACE_1);
                if dialog::button(ui, dialog::Kind::Plain, "Tulis ke halaman").clicked() {
                    write = Some((p, i));
                }
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let (cancel, save) = dialog::actions(ui, "Batal", ("Simpan koreksi", review.layer));
            (jump, cancel, save, write)
        })
        .inner
    }

    /// Tulis salinan PDF dengan teks hasil koreksi.
    fn save_ocr_review(&mut self) {
        let Some(review) = &self.ocr_review else {
            return;
        };
        let Some(project) = &self.project else {
            return;
        };
        let layers: Vec<_> = review
            .pages
            .iter()
            .map(|(page, entries)| {
                let lines = entries
                    .iter()
                    .map(|e| {
                        let l = &e.line;
                        ([l.x0, l.y0, l.x1, l.y1].map(f64::from), e.text.clone())
                    })
                    .collect();
                (*page, lines)
            })
            .collect();
        let Some(path) = self.save_picker("ocr", "pdf") else {
            return;
        };
        let result = overlay_text::add_text_layer(&project.pdf, &layers)
            .and_then(|bytes| self.write_copy(&path, &bytes));
        match result {
            Ok(()) => {
                self.toast_file("PDF dengan lapisan teks disimpan".into(), &path);
                self.ocr_review = None;
            }
            Err(error) => self.toast(error, false),
        }
    }
}

#[cfg(test)]
impl Review {
    /// Untuk foto layar: pilih baris ke-`i` di halaman pertama.
    pub(crate) fn select_for_photo(&mut self, i: usize) {
        self.selected = Some((0, i));
    }
}
