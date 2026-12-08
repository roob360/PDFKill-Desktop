//! Menu klik kanan di kanvas mode Baca dan Edit (desain: "Klik kanan halaman" dan
//! "Klik kanan objek"). Saat alat gambar aktif klik kanan berarti selesai, tanpa menu.

use eframe::egui::{self, Align2, FontId, Sense, vec2};

use crate::dock::Action;
use crate::icons::{self, Icon};
use crate::theme::{color, palette, tokens};
use crate::viewer::{Mode, Viewer};

/// Satu baris menu klik kanan (desain: "Menu item", "Garis", baris ikon di atas).
pub(crate) enum Row<'a> {
    /// Ikon 32x32 berjajar: segarkan, cetak, pilih, geser, zoom area.
    Icons(&'static [(Icon, &'static str, Action)]),
    Sep,
    /// Ikon, nama, pintasan; `None` = aksi khusus yang ditangani pemanggil.
    Item(Icon, &'a str, &'a str, Option<Action>),
}

const MENU_WIDTH: f32 = 244.0;

/// Gambar menu; hasilnya baris yang diklik (`Some(None)` = aksi khusus).
pub(crate) fn show_rows(ui: &mut egui::Ui, rows: &[Row]) -> Option<Option<Action>> {
    let t = palette(ui.ctx());
    ui.set_width(MENU_WIDTH);
    let mut chosen = None;
    for row in rows {
        match row {
            Row::Icons(icons_row) => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
                    for (icon, hint, action) in *icons_row {
                        if icons::button(ui, *icon, hint, false, true).clicked() {
                            chosen = Some(Some(*action));
                            ui.close();
                        }
                    }
                });
            }
            Row::Sep => {
                ui.add_space(tokens::SPACE_1);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(rect, 0.0, color(t.line));
                ui.add_space(tokens::SPACE_1);
            }
            Row::Item(icon, label, shortcut, action) => {
                let (rect, response) = ui.allocate_exact_size(
                    vec2(ui.available_width(), tokens::CONTROL_MD),
                    Sense::click(),
                );
                if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
                }
                let middle = rect.center().y;
                icons::paint(
                    ui,
                    *icon,
                    egui::Rect::from_center_size(
                        egui::pos2(rect.left() + 20.0, middle),
                        vec2(16.0, 16.0),
                    ),
                    16.0,
                    color(t.text),
                );
                ui.painter().text(
                    egui::pos2(rect.left() + 38.0, middle),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(tokens::FONT_BODY),
                    color(t.text),
                );
                if !shortcut.is_empty() {
                    ui.painter().text(
                        egui::pos2(rect.right() - 12.0, middle),
                        Align2::RIGHT_CENTER,
                        shortcut,
                        FontId::proportional(tokens::FONT_LABEL),
                        color(t.text_2),
                    );
                }
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *label));
                if response.clicked() {
                    chosen = Some(*action);
                    ui.close();
                }
            }
        }
    }
    chosen
}

/// Menu yang pilihannya dikenali dari urutan barisnya (bukan `Action`).
pub(crate) fn pick_row(ui: &mut egui::Ui, rows: &[Row]) -> Option<usize> {
    let mut pick = None;
    for (n, row) in rows.iter().enumerate() {
        if show_rows(ui, std::slice::from_ref(row)).is_some() {
            pick = Some(n);
        }
    }
    pick
}

const ICONS_PAGE: &[(Icon, &str, Action)] = &[
    (Icon::Print, "Cetak", Action::Print),
    (Icon::Select, "Pilih teks", Action::PickText),
    (Icon::Hand, "Geser", Action::Hand),
    (Icon::ZoomArea, "Zoom area", Action::ZoomArea),
];

const READ: &[Row] = &[
    Row::Icons(ICONS_PAGE),
    Row::Sep,
    Row::Item(Icon::Search, "Cari teks", "Ctrl F", Some(Action::Find)),
    Row::Sep,
    Row::Item(
        Icon::Bookmark,
        "Tambah bookmark",
        "",
        Some(Action::PageBookmarks),
    ),
    Row::Item(
        Icon::ImageCopy,
        "Ambil cuplikan",
        "",
        Some(Action::CopyArea),
    ),
    Row::Item(
        Icon::RotateRight,
        "Putar tampilan",
        "",
        Some(Action::TurnView),
    ),
    Row::Item(Icon::Pen, "Edit PDF ini", "", None),
];

/// Klik kanan kanvas Engineering tanpa ukuran terpilih.
const TAKEOFF_EMPTY: &[Row] = &[
    Row::Icons(&[
        (Icon::Select, "Pilih (V)", Action::Select),
        (Icon::Hand, "Geser (H)", Action::Hand),
        (Icon::ZoomArea, "Zoom area", Action::ZoomArea),
    ]),
    Row::Sep,
    Row::Item(Icon::Scale, "Kalibrasi skala", "S", Some(Action::Calibrate)),
    Row::Item(Icon::Ratio, "Deteksi skala", "", Some(Action::DetectScale)),
    Row::Item(Icon::Search, "Cari simbol", "", Some(Action::FindSymbol)),
];

const PROGRESS_EMPTY: &[Row] = &[
    Row::Icons(&[
        (Icon::Select, "Pilih (V)", Action::Select),
        (Icon::Hand, "Geser (H)", Action::Hand),
        (Icon::ZoomArea, "Zoom area", Action::ZoomArea),
    ]),
    Row::Sep,
    Row::Item(Icon::Select, "Pilih semua", "", Some(Action::SelectMarks)),
    Row::Item(
        Icon::StageTable,
        "Atur lembar dan tahap",
        "",
        Some(Action::SheetSetup),
    ),
    Row::Item(Icon::Report, "Tabel tahap", "", Some(Action::ProgressTable)),
];

const EDIT: &[Row] = &[
    Row::Icons(ICONS_PAGE),
    Row::Sep,
    Row::Item(Icon::Highlight, "Sorot", "", Some(Action::Highlight)),
    Row::Item(Icon::Underline, "Garis bawah", "", Some(Action::Underline)),
    Row::Item(Icon::Strike, "Coret", "", Some(Action::Strike)),
    Row::Sep,
    Row::Item(Icon::Note, "Catatan", "", Some(Action::MarkNote)),
    Row::Item(Icon::Text, "Tambah teks", "", Some(Action::InsertText)),
    Row::Item(Icon::Pin, "Tambahkan tautan", "", Some(Action::InsertLink)),
];

impl Viewer {
    /// Menu hanya muncul bila tidak ada alat gambar yang sedang dipakai.
    pub(crate) fn canvas_menu(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        view: &crate::measure::Projection,
    ) {
        let idle =
            self.markup_state.tool.is_none() && !self.measuring() && self.drag_tool.is_none();
        let entries = match self.mode {
            Mode::Read => READ,
            Mode::Edit => EDIT,
            Mode::Engineering => {
                let idle = idle && !self.dialogs.any_open() && self.app_form.is_none();
                if self.tab == crate::viewer::PanelTab::Progress {
                    if idle {
                        self.progress_menu(ctx, response, view);
                    }
                } else {
                    self.measure_menu(ctx, response);
                }
                return;
            }
        };
        if !idle || self.dialogs.any_open() || self.app_form.is_some() {
            return;
        }
        let mut chosen: Option<Option<Action>> = None;
        let mut image_row = None;
        let on_image = self.image_hit.is_some();
        response.context_menu(|ui| {
            if on_image {
                image_row = pick_row(ui, &crate::image_menu::IMAGE_ROWS);
                show_rows(ui, &[Row::Sep]);
            }
            chosen = show_rows(ui, entries);
        });
        if let Some(row) = image_row {
            self.image_action(row);
        }
        match chosen {
            Some(Some(action)) => self.run(ctx, action),
            Some(None) => self.set_mode(Mode::Edit),
            None => {}
        }
    }
}

impl Viewer {
    fn empty_engineering_menu(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        entries: &[Row],
    ) {
        let mut chosen = None;
        response.context_menu(|ui| {
            chosen = show_rows(ui, entries).flatten();
        });
        if let Some(action) = chosen {
            self.run(ctx, action);
        }
    }

    /// Klik kanan di Progres: pada elemen ada Salin ke lembar; pada garis juga Potong di sini,
    /// dan Gabung garis bila dua garis atau lebih terpilih; di tempat kosong menu biasa.
    fn progress_menu(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        view: &crate::measure::Projection,
    ) {
        if response.secondary_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.marks.menu_at = None;
            if let Some(id) = self.marker_at(view, at) {
                if !self.marks.selected.contains(&id) {
                    self.marks.selected = [id].into_iter().collect();
                }
                self.marks.menu_at = self.locate(view, at).map(|(_, p)| (id, p));
            }
        }
        let Some(project) = &self.project else { return };
        let is_line = |id: &u64| {
            project
                .progress
                .marker(*id)
                .is_some_and(|m| m.shape == crate::progress::Shape::Line)
        };
        let cut = self.marks.menu_at.filter(|(id, _)| is_line(id));
        let lines: Vec<u64> = self
            .marks
            .selected
            .iter()
            .copied()
            .filter(|id| is_line(id))
            .collect();
        if self.marks.menu_at.is_none() {
            self.empty_engineering_menu(ctx, response, PROGRESS_EMPTY);
            return;
        }
        let mut rows = vec![Row::Item(Icon::Extract, "Salin ke lembar", "", None)];
        if cut.is_some() {
            rows.push(Row::Item(Icon::SplitTag, "Potong di sini", "", None));
        }
        if lines.len() > 1 {
            rows.push(Row::Item(Icon::Merge, "Gabung garis", "", None));
        }
        let selected: Vec<u64> = self.marks.selected.iter().copied().collect();
        let grouped = selected
            .iter()
            .any(|&id| project.progress.members(id).len() > 1);
        // Sudah persis satu kelompok: tidak ada yang perlu digabungkan lagi.
        let one_group = selected
            .first()
            .is_some_and(|&id| project.progress.members(id).len() == selected.len());
        if selected.len() > 1 && !one_group {
            rows.push(Row::Item(Icon::Layers, "Kelompokkan", "Ctrl G", None));
        }
        if grouped {
            rows.push(Row::Item(
                Icon::SplitTag,
                "Pisahkan kelompok",
                "Ctrl Shift G",
                None,
            ));
        }
        let mut pick = None;
        response.context_menu(|ui| {
            pick = pick_row(ui, &rows);
        });
        let Some(row) = pick else { return };
        let Some(&Row::Item(_, label, ..)) = rows.get(row) else {
            return;
        };
        let result = match (label, cut) {
            ("Salin ke lembar", _) => return self.open_copy_marks(),
            ("Kelompokkan", _) => return self.group_selected(false),
            ("Pisahkan kelompok", _) => return self.group_selected(true),
            ("Potong di sini", Some((id, at))) => self.cut_mark(id, at).map(|_| "Garis dipotong"),
            _ => self.join_marks(&lines).map(|_| "Garis digabung"),
        };
        match result {
            Ok(done) => self.toast(done.into(), true),
            Err(error) => self.toast(error, false),
        }
    }

    /// Klik kanan ukuran Takeoff: duplikat, salin ke halaman, deduct, kunci, properti, hapus.
    fn measure_menu(&mut self, ctx: &egui::Context, response: &egui::Response) {
        let idle =
            self.markup_state.tool.is_none() && !self.measuring() && self.drag_tool.is_none();
        if !idle
            || self.tab != crate::viewer::PanelTab::Takeoff
            || self.dialogs.any_open()
            || self.app_form.is_some()
        {
            return;
        }
        let Some(project) = &self.project else { return };
        let Some(m) = self
            .drawing
            .selected
            .and_then(|id| project.takeoff.data.measures.iter().find(|m| m.id == id))
            .cloned()
        else {
            self.empty_engineering_menu(ctx, response, TAKEOFF_EMPTY);
            return;
        };
        let Some(item) = project.takeoff.item(m.item_id).cloned() else {
            return;
        };
        let mut pick = None;
        let rows = [
            Row::Item(Icon::Duplicate, "Duplikat", "Ctrl D", None),
            Row::Item(Icon::Extract, "Salin ke halaman", "", None),
            Row::Item(
                Icon::Deduct,
                if m.deduct {
                    "Jadikan tambahan"
                } else {
                    "Jadikan deduct"
                },
                "D",
                None,
            ),
            Row::Item(
                Icon::Lock,
                if item.locked { "Buka kunci" } else { "Kunci" },
                "",
                None,
            ),
            Row::Item(Icon::Gear, "Properti", "", None),
            Row::Item(Icon::Delete, "Hapus", "Del", None),
        ];
        response.context_menu(|ui| {
            pick = pick_row(ui, &rows);
        });
        if let Some(n) = pick {
            self.measure_action(ctx, &m, &item, n);
        }
    }

    /// Aksi atas satu ukuran, urutan sama dengan menu klik kanan dan mini toolbar:
    /// 0 duplikat, 1 salin ke halaman, 2 deduct, 3 kunci, 4 properti, 5 hapus.
    fn measure_action(
        &mut self,
        ctx: &egui::Context,
        m: &crate::takeoff::Measure,
        item: &crate::takeoff::Item,
        n: usize,
    ) {
        let Some(project) = &mut self.project else {
            return;
        };
        match n {
            0 => {
                let moved = m.pts.iter().map(|p| [p[0] + 12.0, p[1] + 12.0]).collect();
                if let Some(id) = project
                    .takeoff
                    .add_measure(m.item_id, m.page, moved, m.deduct)
                {
                    let (height, depth, extra) = (m.height, m.depth, m.extra.clone());
                    project.takeoff.edit_measure(id, |c| {
                        c.height = height;
                        c.depth = depth;
                        c.extra = extra;
                    });
                    self.drawing.selected = Some(id);
                }
            }
            1 => self.run(ctx, Action::CopyPages),
            2 => {
                project.takeoff.edit_measure(m.id, |c| c.deduct = !c.deduct);
            }
            3 => project
                .takeoff
                .update_item(item.id, |i| i.locked = !i.locked),
            4 => self.open_item_properties(item),
            5 => self.delete_selected(),
            _ => {}
        }
    }

    /// Mini toolbar di atas ukuran Takeoff yang dipilih: aksi yang sama dengan klik kanan,
    /// satu klik. Tidak tampil saat menggambar, menyeret titik, atau ada dialog.
    pub(crate) fn selection_bar(
        &mut self,
        ctx: &egui::Context,
        projection: &crate::measure::Projection,
        canvas: egui::Rect,
    ) {
        let idle = self.markup_state.tool.is_none()
            && !self.measuring()
            && self.drag_tool.is_none()
            && self.drawing.drag.is_none()
            && !self.dialogs.any_open()
            && self.app_form.is_none();
        if !idle || self.mode != Mode::Engineering || self.tab != crate::viewer::PanelTab::Takeoff {
            return;
        }
        let Some(project) = &self.project else { return };
        let Some(m) = self
            .drawing
            .selected
            .and_then(|id| project.takeoff.data.measures.iter().find(|m| m.id == id))
            .cloned()
        else {
            return;
        };
        let Some(item) = project.takeoff.item(m.item_id).cloned() else {
            return;
        };
        if self.only_page().is_some_and(|p| p != m.page) || m.page >= self.sizes.len() {
            return;
        }
        let points = self.screen_points(projection, &m);
        let Some(top) = points.iter().map(|p| p.y).reduce(f32::min) else {
            return;
        };
        let (left, right) = points
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        let at = egui::pos2(
            ((left + right) / 2.0).clamp(canvas.left() + 120.0, canvas.right() - 120.0),
            (top - tokens::SPACE_3).max(canvas.top() + tokens::CONTROL_MD + tokens::SPACE_4),
        );
        let buttons = [
            (Icon::Duplicate, "Duplikat (Ctrl D)", false),
            (Icon::Extract, "Salin ke halaman", false),
            (Icon::Deduct, "Jadikan deduct atau tambahan (D)", m.deduct),
            (Icon::Lock, "Kunci atau buka kunci item", item.locked),
            (Icon::Gear, "Properti item", false),
            (Icon::Delete, "Hapus (Del)", false),
        ];
        let mut pick = None;
        egui::Area::new(egui::Id::unique("mini-ukuran"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(at)
            .show(ctx, |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
                    ui.horizontal(|ui| {
                        for (n, (icon, hint, on)) in buttons.iter().enumerate() {
                            if n == 5 {
                                ui.separator();
                            }
                            if icons::button(ui, *icon, hint, *on, true).clicked() {
                                pick = Some(n);
                            }
                        }
                    });
                });
            });
        if let Some(n) = pick {
            self.measure_action(ctx, &m, &item, n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_follow_design_lists() {
        let items = |rows: &[Row]| rows.iter().filter(|r| matches!(r, Row::Item(..))).count();
        assert_eq!(items(READ), 5); // Pilih teks pindah ke baris ikon
        assert_eq!(items(EDIT), 6);
    }
}
