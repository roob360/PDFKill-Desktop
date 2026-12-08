//! Kisi halaman bercentang selebar jendela (desain "Halaman: kisi bercentang").
//! Perubahan bekerja di memori; "Simpan" menulis, "Batal" kembali ke isi saat kisi dibuka.

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::dialog;
use crate::pages::{PageForm, PageOp, parse_pages};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;
use crate::worker::Request;

const PANEL: f32 = 312.0;
const GAP: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

impl Size {
    fn cell(self) -> f32 {
        match self {
            Size::Small => 108.0,
            Size::Medium => 134.0,
            Size::Large => 200.0,
        }
    }
}

#[derive(Default)]
pub struct PageGrid {
    /// Nol berbasis.
    pub selected: BTreeSet<usize>,
    pub range: String,
    pub after: String,
    pub size: Size,
    /// Panjang riwayat halaman saat kisi dibuka: titik kembali untuk "Batal".
    pub base: usize,
    /// Dokumen yang dicentang; berganti berarti centang lama tidak berlaku.
    pdf: usize,
    anchor: Option<usize>,
    drag_from: Option<usize>,
    /// "Simpan" menunggu halaman hasil pindahan selesai dibaca.
    saving: bool,
}

enum Act {
    Move(Vec<usize>, BTreeSet<usize>),
    Open(usize),
    Save,
    Cancel,
    Close,
}

/// Nomor berurutan diringkas: {2, 3, 8} menjadi "3-4, 9".
fn ranges(selected: &BTreeSet<usize>) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &page in selected {
        match runs.last_mut() {
            Some((_, end)) if *end + 1 == page => *end = page,
            _ => runs.push((page, page)),
        }
    }
    let text: Vec<String> = runs
        .iter()
        .map(|&(a, b)| match a == b {
            true => (a + 1).to_string(),
            false => format!("{}-{}", a + 1, b + 1),
        })
        .collect();
    text.join(", ")
}

/// Urutan baru bila `selected` dipindah ke sesudah halaman nomor `after` (0 = paling depan),
/// beserta letak barunya.
fn moved_after(
    count: usize,
    selected: &BTreeSet<usize>,
    after: usize,
) -> (Vec<usize>, BTreeSet<usize>) {
    let mut order: Vec<usize> = (0..count).filter(|p| !selected.contains(p)).collect();
    let at = order.iter().filter(|&&p| p < after).count();
    order.splice(at..at, selected.iter().copied());
    (order, (at..at + selected.len()).collect())
}

impl Viewer {
    fn pdf_key(&self) -> usize {
        self.project
            .as_ref()
            .map_or(0, |p| std::sync::Arc::as_ptr(&p.pdf) as usize)
    }

    pub(crate) fn toggle_page_grid(&mut self) {
        if self.page_grid.take().is_none() && self.project.is_some() {
            self.set_tool(crate::measure::Tool::Select);
            self.page_grid = Some(PageGrid {
                base: self.page_history.len(),
                pdf: self.pdf_key(),
                ..PageGrid::default()
            });
        }
        // Gambar kecil dibuat ulang sesuai ukuran tampilannya.
        self.sidebar.thumbs.clear();
        self.sidebar.refresh();
    }

    pub(crate) fn page_grid_view(&mut self, ui: &mut Ui, area: Rect) {
        let Some(mut grid) = self.page_grid.take() else {
            return;
        };
        let count = self.sizes.len();
        if grid.pdf != self.pdf_key() {
            grid.pdf = self.pdf_key();
            grid.selected.clear();
            grid.range.clear();
        }
        grid.selected.retain(|&p| p < count);

        let mut act = grid.saving.then_some(Act::Save);
        let panel = Rect::from_min_max(
            pos2(area.right() - GAP - PANEL, area.top() + GAP),
            pos2(area.right() - GAP, area.bottom() - GAP),
        );
        let cells = Rect::from_min_max(area.min, pos2(panel.left(), area.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(cells), |ui| {
            self.grid_cells(ui, &mut grid, &mut act);
        });
        let size = grid.size;
        ui.scope_builder(UiBuilder::new().max_rect(panel), |ui| {
            grid_side(ui, &mut grid, count, &mut act);
        });
        if grid.size != size {
            // Gambar kecil diminta ulang oleh bingkai berikutnya.
            self.sidebar.thumbs.clear();
            self.sidebar.refresh();
        }
        let free = self.dialogs.pages.is_none() && ui.memory(|m| m.focused().is_none());
        if free && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            act = Some(Act::Close);
        }
        self.page_grid = Some(grid);
        if let Some(act) = act {
            self.grid_act(act);
        }
    }

    fn grid_act(&mut self, act: Act) {
        match act {
            Act::Move(order, selected) => {
                self.grid_reorder(order, selected);
            }
            Act::Open(page) => {
                self.toggle_page_grid();
                self.go_to(page);
            }
            Act::Close => self.toggle_page_grid(),
            Act::Cancel => {
                let base = self.page_grid.as_ref().map_or(0, |g| g.base);
                self.toggle_page_grid();
                if self.page_history.len() > base {
                    self.page_history.truncate(base + 1);
                    if let Some(old) = self.page_history.pop() {
                        self.restore_pages(old);
                        if !self.dirty() {
                            self.forget_recovery();
                        }
                    }
                }
            }
            Act::Save => {
                let count = self.sizes.len();
                let Some(grid) = &mut self.page_grid else {
                    return;
                };
                // Isian "Pindahkan" yang belum diterapkan ikut dikerjakan dulu; menyimpan
                // menunggu sampai halaman hasilnya terbaca.
                if !grid.saving && !grid.after.trim().is_empty() && !grid.selected.is_empty() {
                    match grid.after.trim().parse().ok().filter(|&n| n <= count) {
                        Some(after) => {
                            grid.saving = true;
                            grid.after.clear();
                            let (order, selected) = moved_after(count, &grid.selected, after);
                            if self.grid_reorder(order, selected) {
                                return;
                            }
                        }
                        None => {
                            self.toast(
                                format!("Pindahkan ke sesudah: isi 0 sampai {count}"),
                                false,
                            );
                            return;
                        }
                    }
                }
                self.toggle_page_grid();
                if self
                    .project
                    .as_ref()
                    .is_some_and(|p| p.dirty() || p.pdf_changed)
                {
                    self.save(false);
                }
            }
        }
    }

    /// `false` bila urutannya tidak berubah; `true` bila dokumen diganti atau gagal diganti.
    fn grid_reorder(&mut self, order: Vec<usize>, selected: BTreeSet<usize>) -> bool {
        if order.iter().enumerate().all(|(i, &p)| i == p) {
            return false;
        }
        let mut form = PageForm::new(PageOp::Reorder);
        let list: Vec<String> = order.iter().map(|p| (p + 1).to_string()).collect();
        form.pages = list.join(",");
        if let Err(error) = self.apply_in_place(&form) {
            self.toast(error, false);
            if let Some(grid) = &mut self.page_grid {
                grid.saving = false;
            }
            return true;
        }
        let key = self.pdf_key();
        if let Some(grid) = &mut self.page_grid {
            grid.pdf = key;
            grid.range = ranges(&selected);
            grid.selected = selected;
        }
        self.toast("Halaman dipindah".into(), true);
        true
    }

    fn grid_cells(&mut self, ui: &mut Ui, grid: &mut PageGrid, act: &mut Option<Act>) {
        let t = palette(ui.ctx());
        let count = self.sizes.len();
        let side = grid.size.cell();
        let cell = vec2(side, side + 8.0);
        let width = ui.available_width() - 2.0 * GAP;
        let cols = (((width + GAP) / (side + GAP)).floor() as usize).max(1);
        let row = cell.y + GAP;
        let mut wanted = Vec::new();
        let mut visible = 0..0;
        let mut drop_on = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(GAP);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row, count.div_ceil(cols), |ui, range| {
                visible = range.start * cols..(range.end * cols).min(count);
                for line in range {
                    let (strip, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
                    let used = cols as f32 * side + (cols - 1) as f32 * GAP;
                    let start = strip.left() + (strip.width() - used) / 2.0;
                    for page in line * cols..((line + 1) * cols).min(count) {
                        let x = start + (page % cols) as f32 * (side + GAP);
                        let card = Rect::from_min_size(pos2(x, strip.top()), cell);
                        let response = ui.interact(
                            card,
                            ui.scope_id().with(("kisi", page)),
                            Sense::click_and_drag(),
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("Lembar {}", page + 1),
                            )
                        });
                        let chosen = grid.selected.contains(&page);
                        if chosen {
                            ui.painter().rect_filled(
                                card,
                                tokens::RADIUS_CONTROL,
                                color(t.accent_soft),
                            );
                        } else if response.hovered() {
                            ui.painter()
                                .rect_filled(card, tokens::RADIUS_CONTROL, color(t.hover));
                        }
                        let room = Rect::from_min_size(
                            card.min + vec2(8.0, 8.0),
                            Vec2::splat(side - 16.0),
                        );
                        let (w, h) = self.sizes[page];
                        let scale = (room.width() / w).min(room.height() / h);
                        let paper = Rect::from_center_size(room.center(), vec2(w, h) * scale);
                        match self.sidebar.thumbs.get(&page) {
                            Some(texture) => {
                                ui.painter().rect_filled(paper, 0.0, Color32::WHITE);
                                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                                ui.painter().image(texture.id(), paper, uv, Color32::WHITE);
                            }
                            None => {
                                ui.painter().rect_filled(paper, 0.0, color(t.surface_2));
                                wanted.push(page);
                            }
                        }
                        let edge = if chosen { t.accent } else { t.line };
                        ui.painter().rect_stroke(
                            paper,
                            0.0,
                            Stroke::new(1.0, color(edge)),
                            StrokeKind::Outside,
                        );
                        ui.painter().text(
                            pos2(card.center().x, card.bottom() - 8.0),
                            Align2::CENTER_CENTER,
                            page + 1,
                            theme::body(tokens::FONT_CAPTION),
                            color(if chosen { t.accent } else { t.text_2 }),
                        );
                        let mut on = chosen;
                        let toggle;
                        let tick =
                            Rect::from_min_size(paper.min + vec2(4.0, 4.0), Vec2::splat(16.0));
                        {
                            // Anak lepas: kotak centang tidak boleh menggeser baris kisi.
                            let mut over = ui.new_child(UiBuilder::new().max_rect(tick));
                            let ui = &mut over;
                            let check = dialog::check(ui, &mut on, "");
                            check.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::CheckBox,
                                    true,
                                    chosen,
                                    format!("Centang halaman {}", page + 1),
                                )
                            });
                            toggle = check.clicked();
                        }
                        if response.double_clicked() {
                            *act = Some(Act::Open(page));
                        }
                        if toggle || response.clicked() {
                            let from = grid.anchor.filter(|_| ui.input(|i| i.modifiers.shift));
                            if let Some(from) = from {
                                grid.selected
                                    .extend(from.min(page)..=from.max(page).min(count - 1));
                            } else if !grid.selected.remove(&page) {
                                grid.selected.insert(page);
                            }
                            grid.anchor = Some(page);
                            grid.range = ranges(&grid.selected);
                        }
                        if response.drag_started() {
                            grid.drag_from = Some(page);
                        }
                        let pointer = ui.input(|i| i.pointer.hover_pos());
                        if let Some(from) = grid.drag_from
                            && pointer.is_some_and(|p| card.expand(GAP / 2.0).contains(p))
                        {
                            drop_on = Some(page);
                            if from != page {
                                let bar = Rect::from_min_size(
                                    card.left_top() - vec2(GAP / 2.0 + 1.5, 0.0),
                                    vec2(3.0, card.height()),
                                );
                                ui.painter().rect_filled(bar, 1.5, color(t.accent));
                            }
                        }
                    }
                }
            });

        if let Some(from) = grid.drag_from
            && ui.input(|i| i.pointer.any_released())
        {
            grid.drag_from = None;
            let moved: BTreeSet<usize> = match grid.selected.contains(&from) {
                true => grid.selected.clone(),
                false => [from].into(),
            };
            if let Some(target) = drop_on.filter(|target| !moved.contains(target)) {
                let (order, selected) = moved_after(count, &moved, target);
                *act = Some(Act::Move(order, selected));
            }
        }
        self.sidebar
            .thumbs
            .retain(|&p, _| p + 120 >= visible.start && p < visible.end + 120);
        if wanted != self.sidebar.requested {
            self.sidebar.requested = wanted.clone();
            // Pekerja menggambar sebesar thumbnail panel (lebar 100); diperbesar sesuai kisi.
            let density = ui.ctx().pixels_per_point() * (side - 16.0) / crate::sidebar::THUMB.x;
            self.send(Request::Thumbs(wanted, density));
        }
    }
}

fn grid_side(ui: &mut Ui, grid: &mut PageGrid, count: usize, act: &mut Option<Act>) {
    let t = palette(ui.ctx());
    let height = ui.available_height();
    Frame::new()
        .fill(color(t.surface))
        .stroke(Stroke::new(1.0, color(t.line)))
        .corner_radius(CornerRadius::same(tokens::RADIUS_LG as u8))
        .shadow(theme::shadow())
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(PANEL - 38.0);
            ui.set_height(height - 38.0);
            ui.label(RichText::new("Susun halaman").font(theme::strong(tokens::FONT_BODY)));
            dialog::caption(ui, &format!("{} halaman terpilih", grid.selected.len()));
            ui.add_space(tokens::SPACE_4);

            dialog::caption(ui, "Pilih halaman");
            let field = dialog::wide_field(ui, &mut grid.range, "mis. 1, 8, 10-12");
            field.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Pilih halaman")
            });
            if field.changed() {
                // Isian setengah jadi ("3-") tidak menghapus centang yang ada.
                match parse_pages(&grid.range, count) {
                    Ok(pages) => grid.selected = pages.iter().map(|&n| n as usize - 1).collect(),
                    Err(_) if grid.range.trim().is_empty() => grid.selected.clear(),
                    Err(_) => {}
                }
            }
            ui.add_space(tokens::SPACE_2);
            let mut all = grid.selected.len() == count;
            ui.horizontal(|ui| {
                if dialog::check(ui, &mut all, "Semua halaman").clicked() {
                    grid.selected = if all {
                        (0..count).collect()
                    } else {
                        BTreeSet::new()
                    };
                    grid.range = ranges(&grid.selected);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    dialog::caption(ui, &count.to_string());
                });
            });
            ui.add_space(tokens::SPACE_4);

            dialog::caption(ui, "Pindahkan ke sesudah");
            let field = dialog::wide_field(ui, &mut grid.after, "nomor halaman, 0 = paling depan");
            field.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Pindahkan ke sesudah")
            });
            if field.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !grid.selected.is_empty()
                && let Some(after) = grid.after.trim().parse().ok().filter(|&n| n <= count)
            {
                let (order, selected) = moved_after(count, &grid.selected, after);
                grid.after.clear();
                *act = Some(Act::Move(order, selected));
            }
            ui.add_space(tokens::SPACE_4);

            dialog::caption(ui, "Ukuran gambar");
            dialog::choices(
                ui,
                &mut grid.size,
                &[
                    (Size::Small, "Kecil"),
                    (Size::Medium, "Sedang"),
                    (Size::Large, "Besar"),
                ],
            );

            ui.add_space((ui.available_height() - tokens::CONTROL_MD).max(0.0));
            let (save, cancel) = dialog::pair(ui, ("Simpan", true), ("Batal", true));
            if save {
                *act = Some(Act::Save);
            }
            if cancel {
                *act = Some(Act::Cancel);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{moved_after, ranges};

    #[test]
    fn ranges_and_moves() {
        assert_eq!(ranges(&[2, 3, 8].into()), "3-4, 9");
        assert_eq!(ranges(&[].into()), "");
        let (order, now) = moved_after(5, &[1, 3].into(), 5);
        assert_eq!(order, [0, 2, 4, 1, 3]);
        assert_eq!(now, [3, 4].into());
        assert_eq!(moved_after(4, &[2].into(), 0).0, [2, 0, 1, 3]);
        // Sesudah halaman yang ikut dipilih.
        assert_eq!(moved_after(4, &[1, 2].into(), 2).0, [0, 1, 2, 3]);
    }
}
