//! Tab Progres: penanda di gambar, legenda tahap, dan daftar elemen di panel kanan.
//! Tampilan sesuai `desain/README.md` (bagian Progres).

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::measure::{Projection, chip, contains, fill_polygon, segment_distance, swatch};
use crate::progress::{Marker, Progress, Shape as MarkShape, is_iso_date};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

/// Belum bertanggal: garis putus kuning.
const PENDING: Color32 = Color32::from_rgb(0xf5, 0xa6, 0x23);
const SELECTED: Color32 = Color32::from_rgb(0x0a, 0x84, 0xff);
/// Bertanggal pada lembar tanpa tahap (warna tunggal aplikasi lama).
const SINGLE: Color32 = Color32::from_rgb(0xf2, 0x6b, 0x73);
/// Jari-jari bawaan penanda titik, satuan PDF.
const DEFAULT_RADIUS: f64 = 9.0;
const ROW: f32 = 28.0;

/// Pilihan tampilan; tidak ikut tersimpan.
#[derive(Default)]
pub struct ProgressView {
    pub selected: BTreeSet<u64>,
    /// Daftar hanya yang belum bertanggal.
    pub pending_only: bool,
    pub all_sheets: bool,
}

impl ProgressView {
    fn toggle(&mut self, id: u64) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
    }
}

/// "20-11" dari "2026-11-20".
fn short_date(iso: &str) -> String {
    if !is_iso_date(iso) {
        return String::new();
    }
    format!("{}-{}", &iso[8..10], &iso[5..7])
}

/// Warna penanda: tahap terakhir yang selesai; tanpa tahap, warna tunggal.
fn marker_color(progress: &Progress, m: &Marker) -> Option<Color32> {
    match progress.sheet(m.page) {
        Some(sheet) => sheet.last_stage(&m.st).map(|s| swatch(&s.color)),
        None => m.date.as_deref().filter(|d| is_iso_date(d)).map(|_| SINGLE),
    }
}

/// Teks label di samping penanda; kosong bila tidak ada yang perlu ditulis.
fn marker_text(m: &Marker) -> String {
    let date = m.date.as_deref().map(short_date).unwrap_or_default();
    match (
        m.label.as_deref().filter(|l| !l.is_empty()),
        date.is_empty(),
    ) {
        (Some(label), true) => label.to_owned(),
        (Some(label), false) => format!("{label} · {date}"),
        (None, _) => date,
    }
}

/// Penanda dalam koordinat layar.
struct OnScreen {
    points: Vec<Pos2>,
    /// Jari-jari titik atau tebal garis.
    size: f32,
}

impl Viewer {
    fn marker_on_screen(&self, view: &Projection, m: &Marker) -> Option<OnScreen> {
        if m.page >= self.sizes.len() || m.pts.len() < m.shape.min_points() {
            return None;
        }
        let points = m
            .pts
            .iter()
            .map(|&p| self.to_screen(view, m.page, p))
            .collect();
        let number = |key: &str| m.extra.get(key).and_then(|v| v.as_f64());
        let size = match m.shape {
            MarkShape::Point => (number("r").unwrap_or(DEFAULT_RADIUS) * view.zoom).max(3.0) as f32,
            // Tebal sendiri ikut membesar; otomatis tetap di layar.
            _ => number("w").map_or(5.0, |w| (w * view.zoom).max(1.0) as f32),
        };
        Some(OnScreen { points, size })
    }

    /// Penanda di bawah penunjuk.
    pub(crate) fn marker_at(&self, view: &Projection, pointer: Pos2) -> Option<u64> {
        let progress = &self.project.as_ref()?.progress;
        if !progress.data.show {
            return None;
        }
        progress.data.items.iter().rev().find_map(|m| {
            let s = self.marker_on_screen(view, m)?;
            let hit = match m.shape {
                MarkShape::Point => s.points[0].distance(pointer) <= s.size + 3.0,
                MarkShape::Line => s
                    .points
                    .windows(2)
                    .any(|w| segment_distance(pointer, w[0], w[1]) <= s.size / 2.0 + 4.0),
                MarkShape::Poly => contains(&s.points, pointer),
            };
            hit.then_some(m.id)
        })
    }

    pub(crate) fn click_marker(&mut self, view: &Projection, pointer: Pos2, add: bool) {
        match self.marker_at(view, pointer) {
            Some(id) => {
                if !add && !self.marks.selected.contains(&id) {
                    self.marks.selected.clear();
                }
                self.marks.toggle(id);
            }
            None if !add => self.marks.selected.clear(),
            None => {}
        }
    }

    pub(crate) fn draw_markers(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: std::ops::RangeInclusive<usize>,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let progress = &project.progress;
        if !progress.data.show {
            return;
        }
        for m in &progress.data.items {
            if !pages.contains(&m.page) {
                continue;
            }
            let Some(s) = self.marker_on_screen(view, m) else {
                continue;
            };
            let selected = self.marks.selected.contains(&m.id);
            let own = marker_color(progress, m);
            let tint = if selected {
                SELECTED
            } else {
                own.unwrap_or(PENDING)
            };
            // Belum bertanggal digambar putus-putus.
            let solid = own.is_some();
            let stroke = |width: f32| Stroke::new(width, tint);
            let outline = |points: Vec<Pos2>, width: f32| {
                if solid {
                    painter.add(Shape::line(points, stroke(width)));
                } else {
                    painter.extend(Shape::dashed_line(&points, stroke(width), 8.0, 5.0));
                }
            };
            match m.shape {
                MarkShape::Point => {
                    let fill = tint.gamma_multiply(if solid { 0.55 } else { 0.18 });
                    if m.extra.get("style").and_then(|v| v.as_str()) == Some("kotak") {
                        let square = Rect::from_center_size(s.points[0], Vec2::splat(s.size * 2.0));
                        painter.rect(square, 1.0, fill, stroke(2.0), StrokeKind::Middle);
                    } else {
                        painter.circle(s.points[0], s.size, fill, stroke(2.0));
                    }
                }
                MarkShape::Line => outline(s.points.clone(), s.size),
                MarkShape::Poly => {
                    fill_polygon(painter, &s.points, tint.gamma_multiply(0.25));
                    let mut closed = s.points.clone();
                    closed.push(s.points[0]);
                    outline(closed, 2.0);
                }
            }
            let text = marker_text(m);
            if !text.is_empty() {
                let middle = s.points.iter().fold(Vec2::ZERO, |sum, p| sum + p.to_vec2())
                    / s.points.len() as f32;
                chip(painter, middle.to_pos2() + vec2(0.0, -s.size - 13.0), &text);
            }
        }
        self.draw_legends(painter, view, pages);
    }

    /// Legenda tahap di tiap lembar bertahap yang tampil.
    fn draw_legends(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: std::ops::RangeInclusive<usize>,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let progress = &project.progress;
        let legend = progress.data.extra.get("legend");
        if legend.and_then(|l| l["on"].as_bool()) == Some(false) {
            return;
        }
        let scale = legend
            .and_then(|l| l["scale"].as_f64())
            .unwrap_or(1.0)
            .clamp(0.5, 4.0) as f32;
        for page in pages {
            let Some(sheet) = progress.sheet(page).filter(|_| page < self.sizes.len()) else {
                continue;
            };
            let summary = progress.summary(page);
            if summary.total == 0 {
                continue;
            }
            // Warna menurut tahap terakhir, sama dengan warna di gambar.
            let mut rows: Vec<(Color32, String)> = sheet
                .stages
                .iter()
                .map(|stage| {
                    let count = progress
                        .data
                        .items
                        .iter()
                        .filter(|m| m.page == page)
                        .filter(|m| sheet.last_stage(&m.st).is_some_and(|s| s.id == stage.id))
                        .count();
                    (swatch(&stage.color), format!("{} ({count})", stage.name))
                })
                .collect();
            let pending = progress
                .data
                .items
                .iter()
                .filter(|m| m.page == page && sheet.last_stage(&m.st).is_none())
                .count();
            if pending > 0 {
                rows.push((PENDING, format!("Belum bertahap ({pending})")));
            }
            let at = legend
                .map(|l| &l["pos"][page.to_string()])
                .and_then(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
                .unwrap_or([12.0, 12.0]);
            let origin = self.to_screen(view, page, at);
            let font = theme::body(12.0 * scale);
            let title = painter.layout_no_wrap(
                sheet.work.clone(),
                theme::strong(13.0 * scale),
                Color32::BLACK,
            );
            let labels: Vec<_> = rows
                .iter()
                .map(|(_, text)| painter.layout_no_wrap(text.clone(), font.clone(), Color32::BLACK))
                .collect();
            let line = 18.0 * scale;
            let widest = labels
                .iter()
                .map(|g| g.size().x + 18.0 * scale)
                .fold(title.size().x, f32::max);
            let area = Rect::from_min_size(
                origin,
                vec2(
                    widest + 20.0 * scale,
                    (rows.len() as f32 + 1.0) * line + 12.0 * scale,
                ),
            );
            painter.rect(
                area,
                6.0,
                Color32::from_white_alpha(235),
                Stroke::new(1.0, Color32::from_gray(150)),
                StrokeKind::Inside,
            );
            let left = origin.x + 10.0 * scale;
            painter.galley(pos2(left, origin.y + 6.0 * scale), title, Color32::BLACK);
            for (i, ((tint, _), galley)) in rows.iter().zip(labels).enumerate() {
                let y = origin.y + 6.0 * scale + (i as f32 + 1.0) * line;
                let key =
                    Rect::from_min_size(pos2(left, y + 3.0 * scale), Vec2::splat(11.0 * scale));
                painter.rect_filled(key, 2.0, *tint);
                painter.galley(pos2(left + 18.0 * scale, y), galley, Color32::BLACK);
            }
        }
    }

    pub(crate) fn progress_content(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let page = self.page_at(self.center.1);
        let Some(project) = &self.project else {
            return;
        };
        let progress = &project.progress;
        let sheet = progress.sheet(page);
        let summary = progress.summary(page);
        let note = |ui: &mut Ui, text: String| {
            ui.label(
                egui::RichText::new(text)
                    .color(color(t.text_2))
                    .size(tokens::FONT_CAPTION),
            );
        };

        ui.label(
            egui::RichText::new(format!("Lembar {}", page + 1))
                .font(theme::strong(tokens::FONT_HEADING)),
        );
        note(
            ui,
            sheet.map_or("Lembar belum bertahap".into(), |s| {
                format!("{} · {} tahap", s.work, s.stages.len())
            }),
        );
        ui.add_space(tokens::SPACE_2);

        let headline = match summary.overall {
            Some(percent) => format!("{} elemen · {percent}% selesai", summary.total),
            None => format!("{} elemen · {} bertanggal", summary.total, summary.dated),
        };
        ui.label(headline);
        let fraction = match summary.overall {
            Some(percent) => percent as f32 / 100.0,
            None if summary.total > 0 => summary.dated as f32 / summary.total as f32,
            None => 0.0,
        };
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        ui.painter().rect_filled(bar, 3.0, color(t.surface_2));
        let mut filled = bar;
        filled.set_width(bar.width() * fraction);
        ui.painter().rect_filled(filled, 3.0, color(t.success));

        if let Some(sheet) = sheet {
            ui.add_space(tokens::SPACE_2);
            for (stage, &count) in sheet.stages.iter().zip(&summary.stage_counts) {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().rect_filled(dot, 3.0, swatch(&stage.color));
                    ui.label(&stage.name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let share = count as f64 / summary.total.max(1) as f64;
                        let percent = (share * 100.0).round();
                        ui.label(format!("{percent}%"));
                        note(ui, format!("{count} elemen"));
                    });
                });
            }
        }

        ui.separator();
        let mut pending_only = self.marks.pending_only;
        let mut all_sheets = self.marks.all_sheets;
        let mut shown = progress.data.show;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Elemen").font(theme::strong(tokens::FONT_BODY)));
            if ui.selectable_label(!pending_only, "Semua").clicked() {
                pending_only = false;
            }
            if ui.selectable_label(pending_only, "Belum").clicked() {
                pending_only = true;
            }
        });
        ui.checkbox(&mut all_sheets, "Semua lembar");
        ui.checkbox(&mut shown, "Tampilkan di gambar");

        let rows: Vec<(u64, usize, String, String)> = progress
            .data
            .items
            .iter()
            .filter(|m| all_sheets || m.page == page)
            .filter(|m| !pending_only || m.date.is_none())
            .map(|m| {
                let state = match progress.sheet(m.page) {
                    Some(s) => s
                        .last_stage(&m.st)
                        .map_or("Belum bertahap".into(), |s| s.name.clone()),
                    None => m
                        .date
                        .as_deref()
                        .map_or("Belum bertanggal".into(), short_date),
                };
                let name = if all_sheets {
                    format!("{} · hal {}", m.name(), m.page + 1)
                } else {
                    m.name()
                };
                (m.id, m.page, name, state)
            })
            .collect();
        let empty = progress.data.items.is_empty();
        let chosen = self.marks.selected.len();

        let footer = if chosen > 0 { 26.0 } else { 40.0 };
        let list = (ui.available_height() - footer).max(60.0);
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show_rows(ui, ROW, rows.len(), |ui, range| {
                for (id, page, name, state) in &rows[range] {
                    let (row, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    let picked = self.marks.selected.contains(id);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, name)
                    });
                    if picked {
                        ui.painter().rect_filled(
                            row,
                            CornerRadius::same(tokens::RADIUS_SM as u8),
                            color(t.accent_soft),
                        );
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(row, tokens::RADIUS_SM, color(t.hover));
                    }
                    let tick = Rect::from_center_size(
                        pos2(row.left() + 12.0, row.center().y),
                        Vec2::splat(13.0),
                    );
                    ui.painter().rect(
                        tick,
                        3.0,
                        if picked {
                            color(t.accent)
                        } else {
                            Color32::TRANSPARENT
                        },
                        Stroke::new(1.0, color(t.line)),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        pos2(row.left() + 26.0, row.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        theme::body(tokens::FONT_BODY),
                        color(t.text),
                    );
                    ui.painter().text(
                        pos2(row.right() - 8.0, row.center().y),
                        Align2::RIGHT_CENTER,
                        state,
                        theme::body(tokens::FONT_CAPTION),
                        color(t.text_2),
                    );
                    if response.clicked() {
                        clicked = Some((*id, *page, picked));
                    }
                }
            });
        if chosen > 0 {
            note(ui, format!("{chosen} elemen dipilih"));
        } else if empty {
            note(
                ui,
                "Belum ada penanda. Alat menandai belum tersedia.".into(),
            );
        } else {
            note(
                ui,
                "Klik elemen di daftar atau di gambar untuk memilih.".into(),
            );
        }

        self.marks.pending_only = pending_only;
        self.marks.all_sheets = all_sheets;
        if let Some(project) = &mut self.project {
            project.progress.set_shown(shown);
        }
        if let Some((id, page, picked)) = clicked {
            self.marks.toggle(id);
            if !picked {
                self.go_to(page);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(short_date("2026-11-05"), "05-11");
        assert_eq!(short_date("x"), "");
        let mut m: Marker = serde_json::from_value(serde_json::json!(
            { "id": 1, "page": 0, "shape": "point", "pts": [[0, 0]], "date": "2026-11-20" }
        ))
        .unwrap();
        assert_eq!(marker_text(&m), "20-11");
        m.label = Some("D-01".into());
        assert_eq!(marker_text(&m), "D-01 · 20-11");
        m.date = None;
        assert_eq!(marker_text(&m), "D-01");
        m.label = None;
        assert_eq!(marker_text(&m), "");
    }
}
