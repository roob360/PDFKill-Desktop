//! Baca tag: OCR halaman di latar, tag dikaitkan ke pengukuran terdekat, hasilnya ditinjau di panel
//! kanan. Tag baru ditulis ke pengukuran bila pemilik menekan Terapkan tag (bisa diurungkan).

use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Layout, Margin, Painter, Rect, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use serde_json::Value;

use crate::background::Task;
use crate::dialog::{self, Size};
use crate::icons::{self, Icon};
use crate::measure::Projection;
use crate::ocr::Line;
use crate::panel::width;
use crate::tags::{self, Assignment, Tag};
use crate::takeoff::Kind;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

const MM: f64 = 72.0 / 25.4;

/// Hasil dari utas OCR: (halaman, baris teks).
pub type Slot = Arc<Mutex<Option<(usize, Vec<Line>)>>>;

pub struct TagReview {
    page: usize,
    lines: Vec<Line>,
    tags: Vec<Tag>,
    assigned: Vec<Assignment>,
    unmatched: usize,
    selected: Option<String>,
}

/// Pengaturan baca tag: pola dan jarak terjauh tag dari elemennya.
pub struct TagSettings {
    pub pattern: String,
    pub distance_mm: f64,
}

impl Default for TagSettings {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            distance_mm: 10.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TagSetting {
    Pattern,
    Distance,
}

pub struct TagForm {
    pub which: TagSetting,
    pub text: String,
    pub error: String,
}

enum Done {
    Close,
    Apply,
    ApplySplit,
    Open(TagSetting),
}

impl Viewer {
    /// OCR halaman yang sedang dilihat di utas lain, lalu buka panel Hasil baca tag.
    pub(crate) fn open_tags(&mut self, ctx: &egui::Context) {
        let Some(project) = &self.project else {
            return;
        };
        if crate::ocr::Engine::locate().is_none() {
            self.toast(
                "Model OCR tidak ditemukan (folder model/ppocr di samping aplikasi)".into(),
                false,
            );
            return;
        }
        let (pdf, page) = (project.pdf.clone(), self.page_at(self.center.1));
        let (slot, ctx) = (self.tag_slot.clone(), ctx.clone());
        self.start_task(move || {
            Task::spawn("Membaca tag (OCR)", 1, ctx, move |progress| {
                let read = crate::ocr::read_pages_with(&pdf, &[page], 6000, true, |_| {
                    !progress.cancelled()
                })?;
                progress.step();
                let lines = read.into_iter().next().map(|(_, l)| l).unwrap_or_default();
                let count = lines.len();
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some((page, lines));
                }
                Ok(format!(
                    "{count} baris terbaca; tag ditinjau di panel kanan"
                ))
            })
        });
    }

    /// Bila utas OCR sudah menaruh hasil, hitung tag dan buka panel.
    pub(crate) fn take_tag_result(&mut self) {
        let Some((page, lines)) = self.tag_slot.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        let mut review = TagReview {
            page,
            lines,
            tags: Vec::new(),
            assigned: Vec::new(),
            unmatched: 0,
            selected: None,
        };
        if let Err(error) = self.assign_tags(&mut review) {
            self.toast(error, false);
            return;
        }
        self.tag_review = Some(review);
        self.go_to(page);
    }

    /// Cari tag di baris hasil OCR dan kaitkan ke pengukuran satu halaman.
    fn assign_tags(&self, review: &mut TagReview) -> Result<(), String> {
        let re = tags::compile(&self.tag_settings.pattern)?;
        review.tags = tags::find(&review.lines, &re);
        let takeoff = &self.project.as_ref().ok_or("Belum ada dokumen")?.takeoff;
        let measures: Vec<_> = takeoff
            .data
            .measures
            .iter()
            .filter(|m| m.page == review.page && !m.deduct)
            .collect();
        let shapes: Vec<_> = measures
            .iter()
            .map(|m| tags::Shape {
                id: m.id,
                pts: &m.pts,
                closed: takeoff
                    .item(m.item_id)
                    .is_some_and(|i| i.kind == Kind::Area),
            })
            .collect();
        let (assigned, _) = tags::assign(&shapes, &review.tags, self.tag_settings.distance_mm * MM);
        review.unmatched = measures.len() - assigned.len();
        review.assigned = assigned;
        Ok(())
    }

    pub(crate) fn open_tag_setting(&mut self, which: TagSetting) {
        let text = match which {
            TagSetting::Pattern => self.tag_settings.pattern.clone(),
            TagSetting::Distance => format!("{}", self.tag_settings.distance_mm),
        };
        self.tag_form = Some(TagForm {
            which,
            text,
            error: String::new(),
        });
    }

    /// Dialog kecil Pola tag atau Jarak tag.
    pub(crate) fn tag_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.tag_form.take() else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        let (title, help, hint) = match form.which {
            TagSetting::Pattern => (
                "Pola tag",
                "Ekspresi reguler yang menentukan teks mana yang dianggap tag.",
                "Kosong = bawaan.",
            ),
            TagSetting::Distance => (
                "Jarak tag",
                "Jarak terjauh tag dari elemennya, diukur di kertas (mm).",
                "Contoh: 10",
            ),
        };
        let response = dialog::show(ctx, "tag-setting", Size::Medium, title, |ui| {
            dialog::text(ui, help);
            let width = ui.available_width();
            dialog::field(ui, &mut form.text, hint, width);
            apply |= dialog::enter(ui);
            dialog::error(ui, &form.error);
            ui.add_space(tokens::SPACE_2);
            let (no, yes) = dialog::actions(ui, "Batal", ("Simpan", true));
            apply |= yes;
            cancel = no;
        });
        if cancel || response.should_close() {
            return;
        }
        if apply {
            match self.save_tag_setting(&form) {
                Ok(()) => return,
                Err(message) => form.error = message,
            }
        }
        self.tag_form = Some(form);
    }

    fn save_tag_setting(&mut self, form: &TagForm) -> Result<(), String> {
        match form.which {
            TagSetting::Pattern => {
                tags::compile(&form.text)?;
                self.tag_settings.pattern = form.text.trim().to_owned();
            }
            TagSetting::Distance => {
                let mm = form.text.trim().replace(',', ".").parse::<f64>().ok();
                self.tag_settings.distance_mm = mm
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .ok_or("Jarak harus angka mm lebih dari 0")?;
            }
        }
        if let Some(mut review) = self.tag_review.take() {
            let result = self.assign_tags(&mut review);
            self.tag_review = Some(review);
            result?;
        }
        Ok(())
    }

    /// Kotak di sekitar tiap tag: biru bila terkait elemen, abu bila tidak; tebal bila terpilih.
    pub(crate) fn draw_tags(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some(review) = &self.tag_review else {
            return;
        };
        let Some(&(w, _)) = self.sizes.get(review.page) else {
            return;
        };
        if !pages.contains(&review.page) {
            return;
        }
        let t = palette(painter.ctx());
        for tag in &review.tags {
            let linked = review.assigned.iter().any(|a| a.tag == tag.text);
            let chosen = review.selected.as_deref() == Some(tag.text.as_str());
            let half = vec2(tag.text.chars().count() as f32 * 3.4 + 4.0, 7.0);
            let centre =
                |x: f64, y: f64| view.screen(x - f64::from(w) / 2.0, y + self.tops[review.page]);
            let a = centre(tag.cx - f64::from(half.x), tag.cy - f64::from(half.y));
            let b = centre(tag.cx + f64::from(half.x), tag.cy + f64::from(half.y));
            let tone = if linked { t.accent } else { t.text_2 };
            painter.rect(
                Rect::from_two_pos(a, b),
                CornerRadius::same(3),
                color([tone[0], tone[1], tone[2], if chosen { 70 } else { 24 }]),
                Stroke::new(if chosen { 2.0 } else { 1.0 }, color(tone)),
                StrokeKind::Inside,
            );
        }
    }

    pub(crate) fn tag_panel(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.tag_review.is_none() {
            return;
        }
        let t = palette(ui.ctx());
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        let mut done = None;
        egui::Area::new(egui::Id::unique("panel-tag"))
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
                        done = self.tag_content(ui);
                    });
            });
        match done {
            Some(Done::Close) => self.tag_review = None,
            Some(Done::Apply) => self.apply_tags(),
            Some(Done::ApplySplit) => self.apply_tags_with(true),
            Some(Done::Open(which)) => self.open_tag_setting(which),
            None => {}
        }
    }

    fn tag_content(&mut self, ui: &mut Ui) -> Option<Done> {
        let t = palette(ui.ctx());
        let review = self.tag_review.as_mut()?;
        ui.label(egui::RichText::new("Hasil baca tag").font(theme::strong(tokens::FONT_HEADING)));
        let counts = tags::count(&review.assigned);
        let mut summary = format!("{} tag terkait ke elemen", counts.len());
        if review.unmatched > 0 {
            summary += &format!(" · {} elemen tanpa tag", review.unmatched);
        }
        ui.label(
            egui::RichText::new(summary)
                .color(color(t.text_2))
                .size(tokens::FONT_CAPTION),
        );
        ui.add_space(tokens::SPACE_2);

        let mut open = None;
        let list = (ui.available_height() - tokens::CONTROL_MD - tokens::SPACE_2).max(60.0);
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (name, n) in &counts {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    let chosen = review.selected.as_deref() == Some(name.as_str());
                    row_back(ui, rect, &response, chosen);
                    let tone = color(if chosen { t.accent } else { t.text });
                    row_icon(ui, rect, Icon::Tag, tone);
                    ui.painter().text(
                        pos2(rect.left() + 36.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        theme::body(tokens::FONT_BODY),
                        tone,
                    );
                    ui.painter().text(
                        pos2(rect.right() - 8.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        format!("{n} elemen"),
                        theme::body(tokens::FONT_CAPTION),
                        color(t.text_2),
                    );
                    if response.clicked() {
                        review.selected = if chosen { None } else { Some(name.clone()) };
                    }
                }
                for (icon, label, which) in [
                    (Icon::Pattern, "Pola tag…", TagSetting::Pattern),
                    (Icon::TagDistance, "Jarak tag…", TagSetting::Distance),
                ] {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    row_back(ui, rect, &response, false);
                    row_icon(ui, rect, icon, color(t.text));
                    ui.painter().text(
                        pos2(rect.left() + 36.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        theme::body(tokens::FONT_BODY),
                        color(t.text),
                    );
                    if response.clicked() {
                        open = Some(which);
                    }
                }
            });

        let can_apply = !review.assigned.is_empty();
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut split = false;
        let (close, apply) = ui
            .with_layout(Layout::bottom_up(Align::Min), |ui| {
                let pair = dialog::actions(ui, "Tutup", ("Terapkan tag", can_apply));
                ui.add_space(tokens::SPACE_2);
                ui.add_enabled_ui(can_apply, |ui| {
                    split = dialog::button(ui, dialog::Kind::Plain, "Terapkan dan pisah per item")
                        .clicked();
                });
                pair
            })
            .inner;
        if close || escape {
            Some(Done::Close)
        } else if split {
            Some(Done::ApplySplit)
        } else if apply {
            Some(Done::Apply)
        } else {
            open.map(Done::Open)
        }
    }

    /// Tulis tag ke pengukuran (kunci `tag`, dikenal aplikasi lama), lalu tutup panel.
    fn apply_tags(&mut self) {
        self.apply_tags_with(false);
    }

    fn apply_tags_with(&mut self, split: bool) {
        let Some(review) = self.tag_review.take() else {
            return;
        };
        let Some(project) = &mut self.project else {
            return;
        };
        let mut done = 0;
        for a in &review.assigned {
            let tag = Value::String(a.tag.clone());
            done += usize::from(project.takeoff.edit_measure(a.id, |m| {
                m.extra.insert("tag".into(), tag);
            }));
        }
        let mut made = 0;
        if split {
            let mut items: Vec<u64> = review
                .assigned
                .iter()
                .filter_map(|a| project.takeoff.data.measures.iter().find(|m| m.id == a.id))
                .map(|m| m.item_id)
                .collect();
            items.sort_unstable();
            items.dedup();
            for id in items {
                made += project.takeoff.split_by_tag(id);
            }
        }
        if split {
            self.toast(
                format!("{done} pengukuran diberi tag, {made} item baru dibuat"),
                true,
            );
        } else {
            self.toast(format!("{done} pengukuran diberi tag"), true);
        }
    }
}

fn row_back(ui: &Ui, rect: Rect, response: &egui::Response, chosen: bool) {
    let t = palette(ui.ctx());
    if chosen {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.accent_soft));
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
    }
}

fn row_icon(ui: &Ui, rect: Rect, icon: Icon, tone: egui::Color32) {
    let c = pos2(rect.left() + 18.0, rect.center().y);
    icons::paint(
        ui,
        icon,
        Rect::from_center_size(c, vec2(tokens::ICON, tokens::ICON)),
        16.0,
        tone,
    );
}

#[cfg(test)]
impl TagReview {
    pub(crate) fn tag_names(&self) -> Vec<String> {
        tags::count(&self.assigned)
            .into_iter()
            .map(|(n, _)| n)
            .collect()
    }
}

#[cfg(test)]
impl Viewer {
    pub(crate) fn apply_tags_for_test(&mut self) {
        self.apply_tags();
    }
}
