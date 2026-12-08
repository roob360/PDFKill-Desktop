//! Panel lembar di kiri: tab Halaman (thumbnail) dan Isi (bookmark).

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::outline::{self, Entry};
use crate::pages::PageOp;
use crate::project::Bytes;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, Viewer};
use crate::worker::Request;

static WIDTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(312.0f32.to_bits());

/// Lebar panel lembar di kiri; bisa diseret di tepi dalamnya.
pub fn width() -> f32 {
    f32::from_bits(WIDTH.load(std::sync::atomic::Ordering::Relaxed))
}
/// Kotak thumbnail dalam titik layar.
pub const THUMB: Vec2 = vec2(100.0, 142.0);
const THUMB_ROW: f32 = 176.0;
const ENTRY_ROW: f32 = 34.0;
/// Thumbnail di luar jarak ini dari yang terlihat dibuang.
const KEEP: usize = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Pages,
    Sheets,
    Contents,
}

#[derive(Default)]
pub enum Contents {
    #[default]
    Unread,
    Reading(Receiver<Result<Vec<Entry>, String>>),
    Ready {
        entries: Vec<Entry>,
        open: Vec<bool>,
    },
    Failed(String),
}

pub struct Sidebar {
    pub shown: bool,
    pub tab: Tab,
    pub thumbs: HashMap<usize, egui::TextureHandle>,
    /// Permintaan thumbnail terakhir, agar tidak dikirim berulang.
    pub(crate) requested: Vec<usize>,
    pub contents: Contents,
    pub filter: String,
    pub sheet_filter: String,
    /// Halaman saat panel terakhir digulir otomatis.
    followed: Option<usize>,
    /// Halaman terpilih (Ctrl atau Shift + klik), nol berbasis.
    pub selected: BTreeSet<usize>,
    anchor: Option<usize>,
    drag_from: Option<usize>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            shown: false,
            tab: Tab::Pages,
            thumbs: HashMap::new(),
            requested: Vec::new(),
            contents: Contents::Unread,
            filter: String::new(),
            sheet_filter: String::new(),
            followed: None,
            selected: BTreeSet::new(),
            anchor: None,
            drag_from: None,
        }
    }
}

impl Tab {
    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn from_index(n: u8) -> Self {
        match n {
            1 => Tab::Sheets,
            2 => Tab::Contents,
            _ => Tab::Pages,
        }
    }
}

impl Sidebar {
    pub fn new(shown: bool) -> Self {
        Self {
            shown,
            ..Self::default()
        }
    }

    /// Gulir ke halaman aktif dan minta ulang thumbnail yang belum ada.
    pub fn refresh(&mut self) {
        self.followed = None;
        self.requested.clear();
    }

    /// Buang semua yang menyangkut dokumen; pilihan tampil dan tab tetap.
    pub fn reset(&mut self) {
        *self = Self {
            shown: self.shown,
            tab: self.tab,
            ..Self::default()
        };
    }
}

pub(crate) fn tab_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let t = palette(ui.ctx());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if selected {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.surface));
    }
    let tint = if selected {
        color(t.text)
    } else if enabled {
        color(t.text_2)
    } else {
        color(t.text_2).gamma_multiply(0.5)
    };
    let font = if selected {
        theme::strong(tokens::FONT_BODY)
    } else {
        theme::body(tokens::FONT_LABEL)
    };
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, tint);
    response
}

/// Urutan baru bila `moved` dipindah ke sebelum `target` (nol berbasis).
fn dragged_order(count: usize, moved: Vec<usize>, target: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).filter(|p| !moved.contains(p)).collect();
    let at = order
        .iter()
        .position(|&p| p == target)
        .unwrap_or(order.len());
    order.splice(at..at, moved);
    order
}

impl Viewer {
    /// Seret thumbnail ke atas thumbnail lain: halaman (atau pilihan) pindah ke sebelumnya.
    /// Hasilnya dibuka sebagai dialog Susun ulang agar bisa dicek sebelum ditulis.
    fn reorder_by_drag(&mut self, from: usize, target: usize, count: usize) {
        let moved: Vec<usize> = if self.sidebar.selected.contains(&from) {
            self.sidebar.selected.iter().copied().collect()
        } else {
            vec![from]
        };
        if moved.contains(&target) {
            return;
        }
        let order = dragged_order(count, moved, target);
        let list: Vec<String> = order.iter().map(|p| (p + 1).to_string()).collect();
        let mut form = crate::pages::PageForm::new(PageOp::Reorder);
        form.pages = list.join(",");
        match self.apply_in_place(&form) {
            Ok(()) => self.toast("Halaman dipindah".into(), true),
            Err(error) => self.toast(error, false),
        }
    }

    /// Baris tombol di atas daftar thumbnail: operasi langsung pada halaman terpilih
    /// (atau halaman yang tampil), bisa diurungkan.
    fn page_tools(&mut self, ui: &mut Ui, current: usize) {
        let targets: Vec<usize> = if self.sidebar.selected.is_empty() {
            vec![current]
        } else {
            self.sidebar.selected.iter().copied().collect()
        };
        let keep_one = targets.len() < self.sizes.len();
        let mut run = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_1;
            let tools = [
                (
                    Icon::RotateLeft,
                    "Putar kiri 90°",
                    PageOp::Rotate,
                    -90,
                    true,
                ),
                (
                    Icon::RotateRight,
                    "Putar kanan 90°",
                    PageOp::Rotate,
                    90,
                    true,
                ),
                (
                    Icon::Duplicate,
                    "Duplikat halaman",
                    PageOp::Duplicate,
                    0,
                    true,
                ),
                (
                    Icon::Blank,
                    "Sisipkan halaman kosong sesudahnya",
                    PageOp::Blank,
                    0,
                    true,
                ),
                (Icon::Delete, "Hapus halaman", PageOp::Delete, 0, keep_one),
            ];
            for (icon, hint, op, degrees, enabled) in tools {
                if icons::button(ui, icon, hint, false, enabled).clicked() {
                    run = Some((op, degrees));
                }
            }
        });
        if let Some((op, degrees)) = run {
            self.pages_now(op, &targets, degrees);
        }
    }

    pub(crate) fn sidebar_panel(&mut self, ui: &mut Ui, canvas: Rect) {
        if !self.sidebar.shown {
            return;
        }
        let t = palette(ui.ctx());
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.min + vec2(tokens::SPACE_4, tokens::SPACE_4);
        egui::Area::new(egui::Id::unique("panel-lembar"))
            .order(egui::Order::Middle)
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
                        self.sidebar_tabs(ui);
                        ui.add_space(tokens::SPACE_2);
                        match self.sidebar.tab {
                            Tab::Pages => self.thumbnails(ui),
                            Tab::Sheets => self.sheets_tab(ui),
                            Tab::Contents => self.contents(ui),
                        }
                    });
                let edge = at.x + width();
                crate::panel::resize(
                    &WIDTH,
                    crate::panel::edge_drag(ui, "tepi-kiri", edge, at.y, height),
                );
            });
    }

    fn sidebar_tabs(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        Frame::new()
            .fill(color(t.surface_2))
            .corner_radius(CornerRadius::same(tokens::RADIUS_CONTROL as u8))
            .inner_margin(Margin::same(2))
            .show(ui, |ui| {
                // Lembar hanya berguna di Engineering; Isi hanya bila PDF punya bookmark.
                let sheets = self.mode == Mode::Engineering;
                self.poll_contents(ui.ctx());
                let has_contents = matches!(&self.sidebar.contents, Contents::Ready { entries, .. } if !entries.is_empty());
                if (self.sidebar.tab == Tab::Sheets && !sheets)
                    || (self.sidebar.tab == Tab::Contents && !has_contents)
                {
                    self.sidebar.tab = Tab::Pages;
                }
                let shown = 1 + usize::from(sheets) + usize::from(has_contents);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    let tab = self.sidebar.tab;
                    let each = ((ui.available_width() - 2.0) / shown as f32).floor();
                    if tab_button(ui, "Halaman", each, tab == Tab::Pages, true).clicked() {
                        self.sidebar.tab = Tab::Pages;
                    }
                    if sheets && tab_button(ui, "Lembar", each, tab == Tab::Sheets, true).clicked() {
                        self.sidebar.tab = Tab::Sheets;
                    }
                    if has_contents && tab_button(ui, "Isi", each, tab == Tab::Contents, true).clicked() {
                        self.sidebar.tab = Tab::Contents;
                    }
                });
            });
    }

    fn thumbnails(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let count = self.sizes.len();
        let current = self.page_at(self.center.1);
        self.page_tools(ui, current);
        // Alat halaman membongkar dokumen: ukuran halaman kosong sampai yang baru terbaca.
        if self.sizes.len() != count {
            ui.ctx().request_repaint();
            return;
        }
        ui.add_space(tokens::SPACE_2);
        ui.spacing_mut().item_spacing.y = 0.0;
        // Kolom mengikuti lebar panel (sisakan tempat bilah gulir).
        let cols =
            (((ui.available_width() - 14.0 + 12.0) / (THUMB.x + 12.0)).floor() as usize).max(1);
        let rows = count.div_ceil(cols);

        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        // Ikuti halaman aktif hanya saat berganti, agar panel tetap bisa digulir bebas.
        if self.sidebar.followed != Some(current) {
            self.sidebar.followed = Some(current);
            let offset = (current / cols) as f32 * THUMB_ROW - ui.available_height() / 2.0;
            area = area.vertical_scroll_offset((offset + THUMB_ROW / 2.0).max(0.0));
        }

        let mut wanted = Vec::new();
        let mut visible = 0..0;
        let mut jump = None;
        let mut tool = None;
        let mut drop_on = None;
        let count_now = count;
        self.sidebar.selected.retain(|&p| p < count_now);
        area.show_rows(ui, THUMB_ROW, rows, |ui, range| {
            visible = range.start * cols..(range.end * cols).min(count);
            for row in range {
                let (line, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), THUMB_ROW), Sense::hover());
                for column in 0..cols {
                    let page = row * cols + column;
                    if page >= count {
                        break;
                    }
                    let pair = cols as f32 * THUMB.x + (cols - 1) as f32 * 12.0;
                    let x = line.left()
                        + (line.width() - pair) / 2.0
                        + column as f32 * (THUMB.x + 12.0);
                    let cell = Rect::from_min_size(pos2(x, line.top() + 6.0), THUMB);
                    let response = ui.interact(
                        cell,
                        ui.scope_id().with(("halaman", page)),
                        Sense::click_and_drag(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Halaman {}", page + 1),
                        )
                    });
                    if response.clicked() {
                        let (command, shift) =
                            ui.input(|i| (i.modifiers.command, i.modifiers.shift));
                        if command {
                            if !self.sidebar.selected.remove(&page) {
                                self.sidebar.selected.insert(page);
                            }
                            self.sidebar.anchor = Some(page);
                        } else if shift {
                            let from = self.sidebar.anchor.unwrap_or(current);
                            self.sidebar.selected = (from.min(page)..=from.max(page)).collect();
                        } else {
                            self.sidebar.selected.clear();
                            self.sidebar.anchor = Some(page);
                            jump = Some(page);
                        }
                    }
                    if response.drag_started() {
                        self.sidebar.drag_from = Some(page);
                    }
                    if self.sidebar.drag_from.is_some()
                        && ui
                            .input(|i| i.pointer.hover_pos())
                            .is_some_and(|p| cell.expand(6.0).contains(p))
                    {
                        drop_on = Some(page);
                    }
                    response.context_menu(|ui| {
                        let chosen = if self.sidebar.selected.contains(&page) {
                            self.sidebar.selected.iter().copied().collect()
                        } else {
                            vec![page]
                        };
                        use crate::canvas_menu::{Row, pick_row};
                        // (operasi, derajat, langsung?, ikon, nama)
                        let ops = [
                            (
                                PageOp::Rotate,
                                90,
                                true,
                                Icon::RotateRight,
                                "Putar kanan 90°",
                            ),
                            (
                                PageOp::Rotate,
                                -90,
                                true,
                                Icon::RotateLeft,
                                "Putar kiri 90°",
                            ),
                            (PageOp::Duplicate, 0, true, Icon::Duplicate, "Duplikat"),
                            (
                                PageOp::Extract,
                                0,
                                false,
                                Icon::Extract,
                                "Ekstrak ke berkas baru",
                            ),
                            (
                                PageOp::Blank,
                                0,
                                true,
                                Icon::Blank,
                                "Sisipkan halaman kosong",
                            ),
                            (
                                PageOp::InsertPdf,
                                0,
                                false,
                                Icon::InsertPdf,
                                "Sisipkan PDF…",
                            ),
                            (PageOp::Delete, 0, true, Icon::Delete, "Hapus"),
                        ];
                        let rows: Vec<Row> = ops
                            .iter()
                            .map(|(_, _, _, icon, label)| Row::Item(*icon, label, "", None))
                            .collect();
                        if let Some(n) = pick_row(ui, &rows) {
                            let (op, degrees, direct, ..) = ops[n];
                            tool = Some((op, degrees, direct, chosen.clone()));
                        }
                    });
                    if self.sidebar.selected.contains(&page) {
                        ui.painter().rect_stroke(
                            cell.expand(6.0),
                            tokens::RADIUS_CONTROL,
                            Stroke::new(2.0, color(t.accent)),
                            StrokeKind::Inside,
                        );
                    }
                    if let (Some(from), Some(target)) = (self.sidebar.drag_from, drop_on)
                        && target == page
                        && from != page
                    {
                        let bar = Rect::from_min_size(
                            cell.left_top() - vec2(8.0, 0.0),
                            vec2(3.0, cell.height()),
                        );
                        ui.painter().rect_filled(bar, 1.5, color(t.accent));
                    }
                    if page == current {
                        ui.painter().rect_filled(
                            cell.expand(6.0),
                            tokens::RADIUS_CONTROL,
                            color(t.accent_soft),
                        );
                    }
                    let Some(&(w, h)) = self.sizes.get(page) else {
                        continue;
                    };
                    let scale = (THUMB.x / w).min(THUMB.y / h);
                    let paper = Rect::from_center_size(cell.center(), vec2(w, h) * scale);
                    // Kerangka abu-abu selama thumbnail belum datang.
                    let ready = self.sidebar.thumbs.contains_key(&page);
                    let paper_color = if ready {
                        Color32::WHITE
                    } else {
                        color(t.surface_2)
                    };
                    ui.painter().rect_filled(paper, 0.0, paper_color);
                    match self.sidebar.thumbs.get(&page) {
                        Some(texture) => {
                            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                            ui.painter().image(texture.id(), paper, uv, Color32::WHITE);
                        }
                        None => wanted.push(page),
                    }
                    ui.painter().rect_stroke(
                        paper,
                        0.0,
                        Stroke::new(1.0, color(t.line)),
                        StrokeKind::Outside,
                    );
                    ui.painter().text(
                        pos2(cell.center().x, cell.bottom() + 16.0),
                        Align2::CENTER_CENTER,
                        page + 1,
                        theme::body(tokens::FONT_CAPTION),
                        color(t.text_2),
                    );
                }
            }
        });

        // Kaki panel: berapa yang dipilih, atau berapa yang tampak dari seluruhnya.
        let text = if self.sidebar.selected.is_empty() {
            format!("{} dari {count} halaman", visible.len())
        } else {
            format!(
                "{} dari {count} halaman dipilih",
                self.sidebar.selected.len()
            )
        };
        ui.painter().text(
            pos2(ui.max_rect().center().x, ui.max_rect().bottom() - 8.0),
            Align2::CENTER_CENTER,
            text,
            theme::body(tokens::FONT_LABEL),
            color(t.text_2),
        );
        if let Some(page) = jump {
            self.go_to(page);
            // Klik di panel tidak perlu menggulir panel.
            self.sidebar.followed = Some(page);
        }
        // Dialog alat halaman mengambil halaman yang dipilih, atau yang sedang tampil.
        if let Some((op, degrees, direct, pages)) = tool {
            if direct {
                self.pages_now(op, &pages, degrees);
            } else {
                self.go_to(pages[0]);
                let list: Vec<String> = pages.iter().map(|p| (p + 1).to_string()).collect();
                self.open_page_tool_with(op, list.join(","));
            }
        }
        if let Some(from) = self.sidebar.drag_from
            && ui.input(|i| i.pointer.any_released())
        {
            self.sidebar.drag_from = None;
            if let Some(target) = drop_on {
                self.reorder_by_drag(from, target, count);
            }
        }
        self.sidebar
            .thumbs
            .retain(|&p, _| p + KEEP >= visible.start && p < visible.end + KEEP);
        if wanted != self.sidebar.requested {
            self.sidebar.requested = wanted.clone();
            let ppp = ui.ctx().pixels_per_point();
            self.send(Request::Thumbs(wanted, ppp));
        }
    }

    /// Bookmark dibaca di thread sendiri, hanya saat tab Isi pertama dibuka.
    fn read_contents(&mut self, ctx: &egui::Context, pdf: Bytes) {
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = sender.send(outline::load(&pdf));
            ctx.request_repaint();
        });
        self.sidebar.contents = Contents::Reading(receiver);
    }

    /// Mulai membaca daftar isi bila belum, dan ambil hasilnya bila sudah selesai.
    fn poll_contents(&mut self, ctx: &egui::Context) {
        if let Contents::Unread = self.sidebar.contents
            && let Some(project) = &self.project
        {
            let pdf = project.pdf.clone();
            self.read_contents(ctx, pdf);
        }
        if let Contents::Reading(receiver) = &self.sidebar.contents
            && let Ok(result) = receiver.try_recv()
        {
            self.sidebar.contents = match result {
                Ok(entries) => Contents::Ready {
                    open: entries.iter().map(|e| e.open).collect(),
                    entries,
                },
                Err(error) => Contents::Failed(error),
            };
        }
    }

    fn contents(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        self.poll_contents(ui.ctx());

        let current = self.page_at(self.center.1);
        let mut jump = None;
        let note = |ui: &mut Ui, text: &str| {
            ui.label(
                egui::RichText::new(text)
                    .color(color(t.text_2))
                    .size(tokens::FONT_CAPTION),
            );
        };
        match &mut self.sidebar.contents {
            Contents::Unread | Contents::Reading(_) => note(ui, "Membaca daftar isi…"),
            Contents::Failed(error) => note(ui, &format!("Daftar isi tidak terbaca: {error}")),
            Contents::Ready { entries, .. } if entries.is_empty() => {
                note(ui, "PDF ini tidak punya bookmark.");
            }
            Contents::Ready { entries, open } => {
                ui.add(
                    egui::TextEdit::singleline(&mut self.sidebar.filter)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(8, 6))
                        .hint_text("Cari di daftar isi…"),
                );
                ui.add_space(tokens::SPACE_2);
                let shown = outline::visible(entries, open, &self.sidebar.filter);
                // Entri aktif: yang tampil terakhir dengan halaman tidak melewati halaman ini.
                let active = shown
                    .iter()
                    .copied()
                    .filter(|&i| entries[i].page.is_some_and(|p| p <= current))
                    .max_by_key(|&i| (entries[i].page, i));
                let filtering = !self.sidebar.filter.trim().is_empty();
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, ENTRY_ROW, shown.len(), |ui, range| {
                        for &i in &shown[range] {
                            let entry = &entries[i];
                            let (row, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), ENTRY_ROW),
                                Sense::click(),
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, true, &entry.title)
                            });
                            if Some(i) == active {
                                ui.painter().rect_filled(
                                    row,
                                    tokens::RADIUS_CONTROL,
                                    color(t.accent_soft),
                                );
                            } else if response.hovered() {
                                ui.painter().rect_filled(
                                    row,
                                    tokens::RADIUS_CONTROL,
                                    color(t.hover),
                                );
                            }
                            let indent = if filtering { 0 } else { entry.depth.min(6) };
                            let left = row.left() + 4.0 + indent as f32 * 16.0;
                            let triangle =
                                Rect::from_min_size(pos2(left, row.top()), vec2(16.0, ENTRY_ROW));
                            let toggles = entry.has_children && !filtering;
                            if toggles {
                                // Tertutup: menunjuk ke kanan.
                                let angle = if open[i] {
                                    0.0
                                } else {
                                    -std::f32::consts::FRAC_PI_2
                                };
                                let tint = color(t.text_2);
                                icons::paint_rotated(
                                    ui,
                                    Icon::Chevron,
                                    triangle,
                                    14.0,
                                    tint,
                                    angle,
                                );
                            }
                            let font = if entry.depth == 0 {
                                theme::strong(tokens::FONT_BODY)
                            } else {
                                theme::body(tokens::FONT_BODY)
                            };
                            let title = Rect::from_min_max(
                                pos2(left + 18.0, row.top()),
                                pos2(row.right() - 38.0, row.bottom()),
                            );
                            ui.painter_at(title).text(
                                title.left_center(),
                                Align2::LEFT_CENTER,
                                &entry.title,
                                font,
                                color(t.text),
                            );
                            if let Some(page) = entry.page {
                                ui.painter().text(
                                    pos2(row.right() - 8.0, row.center().y),
                                    Align2::RIGHT_CENTER,
                                    page + 1,
                                    theme::body(tokens::FONT_CAPTION),
                                    color(t.text_2),
                                );
                            }
                            if response.clicked() {
                                let on_triangle = response
                                    .interact_pointer_pos()
                                    .is_some_and(|p| triangle.contains(p));
                                if toggles && (on_triangle || entry.page.is_none()) {
                                    open[i] = !open[i];
                                } else {
                                    jump = entry.page;
                                }
                            }
                        }
                    });
            }
        }
        if let Some(page) = jump {
            self.go_to(page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::dragged_order;

    #[test]
    fn drag_moves_before_target() {
        assert_eq!(dragged_order(5, vec![3], 1), [0, 3, 1, 2, 4]);
        assert_eq!(dragged_order(5, vec![0, 1], 4), [2, 3, 0, 1, 4]);
        assert_eq!(dragged_order(3, vec![2], 0), [2, 0, 1]);
    }
}
