//! Panel kanan Takeoff, dialog, pil alat, dan pemberitahuan singkat.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Layout, Margin, Rect, Sense, Stroke, Ui, Vec2, pos2,
    vec2,
};

use crate::canvas_menu::{Row, pick_row};
use crate::dialog::{self, Kind as Button, Size};
use crate::icons::{self, Icon};
use crate::measure::{Tool, swatch};
use crate::pages::PageForm;
use crate::progress_dialog::SheetForm;
use crate::report::Report;
use crate::takeoff::{
    DimKind, Item, Kind, Unit, format_number, format_quantity, parse_length, parse_ratio,
    polyline_length, ratio_of,
};
use crate::takeoff_list::{self, View};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, PanelTab, Viewer};

/// Judul kelompok (id, nama) dan item di dalamnya.
type Section = (Option<(u64, String)>, Vec<Item>);

static WIDTH: AtomicU32 = AtomicU32::new(312.0f32.to_bits());
const WIDTH_RANGE: (f32, f32) = (260.0, 520.0);

/// Lebar panel kanan; bisa diseret di tepi dalamnya.
pub fn width() -> f32 {
    f32::from_bits(WIDTH.load(Ordering::Relaxed))
}

/// Lebar baru dari seretan: `grow` positif memperlebar. Dibatasi 260 sampai 520.
pub fn resize(width: &AtomicU32, grow: f32) {
    let now = f32::from_bits(width.load(Ordering::Relaxed));
    let next = (now + grow).clamp(WIDTH_RANGE.0, WIDTH_RANGE.1);
    width.store(next.to_bits(), Ordering::Relaxed);
}

/// Garis seret setinggi panel di tepi `x`. Hasilnya seretan mendatar bingkai ini (piksel).
pub fn edge_drag(ui: &mut Ui, id: &str, x: f32, top: f32, height: f32) -> f32 {
    let handle = Rect::from_min_size(pos2(x - 4.0, top), vec2(8.0, height));
    let response = ui.interact(handle, egui::Id::NULL.with(id), Sense::drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    response.drag_delta().x
}

pub fn set_right(grow: f32) {
    resize(&WIDTH, grow);
}
const TOAST: Duration = Duration::from_secs(5);

/// Isian dialog yang sedang terbuka.
#[derive(Default)]
pub struct Dialogs {
    /// Jarak nyata untuk kalibrasi.
    pub length: String,
    ratio: Option<String>,
    properties: Option<Properties>,
    error: String,
    /// Dialog kalibrasi diisi oleh `Drawing::calibration`.
    pub calibrating: bool,
    pub unsaved: bool,
    /// Pilihan Timpa berkas asli atau Simpan sebagai (susunan halaman berubah).
    pub save_choice: bool,
    pub sheet: Option<SheetForm>,
    pub pages: Option<PageForm>,
}

impl Dialogs {
    pub fn any_open(&self) -> bool {
        self.ratio.is_some()
            || self.properties.is_some()
            || self.sheet.is_some()
            || self.pages.is_some()
            || self.calibrating
            || self.unsaved
            || self.save_choice
    }
}

struct Properties {
    id: u64,
    title: String,
    name: String,
    location: String,
    height: String,
    thickness: String,
    waste: String,
    multiplier: String,
    pitch: String,
    color: String,
}

pub struct Toast {
    text: String,
    undo: bool,
    /// Hasil yang baru ditulis: toast menawarkan Buka dan Folder.
    file: Option<std::path::PathBuf>,
    until: Instant,
}

/// Buka `path` dengan aplikasi bawaan Windows.
fn shell_open(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// Tampilkan `path` di File Explorer dengan berkas terpilih.
fn shell_reveal(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}

fn number_field(value: Option<f64>) -> String {
    value
        .filter(|v| *v != 0.0)
        .map_or(String::new(), |v| v.to_string().replace('.', ","))
}

/// Angka tidak negatif; kosong berarti tidak diisi.
fn parse_field(text: &str) -> Result<Option<f64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.replace(',', ".").parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(Some(v)),
        _ => Err(format!("\"{text}\" bukan angka yang sah")),
    }
}

fn note(ui: &mut Ui, text: &str) {
    let tint = color(palette(ui.ctx()).text_2);
    ui.label(
        egui::RichText::new(text)
            .color(tint)
            .size(tokens::FONT_CAPTION),
    );
}

fn value_row(ui: &mut Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        note(ui, label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(value);
        });
    });
}

impl Viewer {
    pub(crate) fn takeoff_shown(&self) -> bool {
        self.mode == Mode::Engineering
            && self.right_panel
            && self.project.is_some()
            && self.ocr_review.is_none()
            && self.grid_review.is_none()
            && self.tag_review.is_none()
            && self.layers.is_none()
            && !self.comments_shown()
            && !self.markup_tab_active()
    }

    /// Ruang di kanan kanvas yang tertutup panel.
    pub(crate) fn right_inset(&self) -> f32 {
        if self.takeoff_shown()
            || self.ocr_review.is_some()
            || self.grid_review.is_some()
            || self.tag_review.is_some()
            || self.layers.is_some()
            || self.comments_shown()
            || self.object_panel_open()
        {
            width() + 2.0 * tokens::SPACE_4
        } else {
            0.0
        }
    }

    pub(crate) fn toast(&mut self, text: String, undo: bool) {
        self.toast = Some(Toast {
            text,
            undo,
            file: None,
            until: Instant::now() + TOAST,
        });
    }

    /// Toast untuk berkas hasil (ekspor, salinan baru): ada tombol Buka dan Folder.
    pub(crate) fn toast_file(&mut self, text: String, path: &std::path::Path) {
        self.toast = Some(Toast {
            text,
            undo: false,
            file: Some(path.to_path_buf()),
            until: Instant::now() + TOAST * 2,
        });
    }

    pub(crate) fn takeoff_panel(&mut self, ui: &mut Ui, canvas: Rect) {
        if !self.takeoff_shown() {
            return;
        }
        let t = palette(ui.ctx());
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        egui::Area::new(egui::Id::unique("panel-takeoff"))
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
                        self.panel_tabs(ui);
                        ui.add_space(tokens::SPACE_2);
                        match self.tab {
                            PanelTab::Takeoff => self.takeoff_content(ui),
                            PanelTab::Progress => self.progress_content(ui),
                            PanelTab::Test => self.mapping_content(ui),
                        }
                    });
                let left = at.x - width();
                set_right(-edge_drag(ui, "tepi-kanan", left, at.y, height));
            });
    }

    /// Tab panel kanan: Takeoff, Progres, Uji.
    fn panel_tabs(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        Frame::new()
            .fill(color(t.surface_2))
            .corner_radius(CornerRadius::same(tokens::RADIUS_CONTROL as u8))
            .inner_margin(Margin::same(2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    // Tab membagi lebar panel rata, berapa pun lebar yang diseret pengguna.
                    let each = ((ui.available_width() - 2.0) / 3.0).floor();
                    for (label, tab) in [
                        ("Takeoff", Some(PanelTab::Takeoff)),
                        ("Progres", Some(PanelTab::Progress)),
                        ("Uji", Some(PanelTab::Test)),
                    ] {
                        let selected = tab == Some(self.tab);
                        let response =
                            crate::sidebar::tab_button(ui, label, each, selected, tab.is_some());
                        match tab {
                            Some(tab) if response.clicked() => self.show_tab(tab),
                            Some(_) => {}
                            None => {
                                response.on_hover_text("Belum tersedia di versi Rust");
                            }
                        }
                    }
                });
            });
    }

    pub(crate) fn show_tab(&mut self, tab: PanelTab) {
        // Ribbon ikut ke tab yang sama.
        self.ribbon.other = None;
        if self.tab != tab {
            self.tab = tab;
            self.drawing.cancel();
            self.drawing.selected = None;
            // Alat milik tab lain dilepas.
            let mark = matches!(self.drawing.tool, Tool::Mark(_));
            if self.drawing.tool.places_points() && mark != (tab == PanelTab::Progress) {
                self.drawing.tool = Tool::Select;
            }
        }
    }

    fn takeoff_content(&mut self, ui: &mut Ui) {
        self.top_controls(ui);
        ui.add_space(tokens::SPACE_2);

        let bottom = 80.0
            + if self.drawing.selected.is_some() {
                120.0
            } else {
                0.0
            };
        let list = (ui.available_height() - bottom).max(60.0);
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.takeoff_state.view == View::Item {
                    self.item_list(ui);
                    self.dimension_list(ui);
                } else if self.takeoff_state.view == View::Measures {
                    self.measure_list(ui);
                } else {
                    self.summary_list(ui);
                }
            });
        self.selected_box(ui);
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let has_items = self
                .project
                .as_ref()
                .is_some_and(|p| !p.takeoff.data.items.is_empty());
            let (export, copy) =
                dialog::pair(ui, ("Ekspor Excel", has_items), ("Salin tabel", has_items));
            if copy {
                ui.ctx().copy_text(self.table());
                self.toast("Tabel disalin".into(), false);
            }
            if export {
                self.ask_export(Report::Takeoff);
            }
        });
    }

    /// Bagian atas panel menurut desain: pilihan tampilan dan skala (kotak kecil),
    /// tambah item dan kelompok, lalu kotak cari.
    fn top_controls(&mut self, ui: &mut Ui) {
        let page = self.page_at(self.center.1);
        let scale_text = match self.project.as_ref().and_then(|p| p.takeoff.scale_of(page)) {
            Some(s) => ratio_of(s).map_or("Skala khusus".to_owned(), |n| format!("Skala 1:{n}")),
            None => "Skala: belum diatur".to_owned(),
        };
        let view_text = match self.takeoff_state.view {
            View::Item => "Item",
            View::Page => "Halaman",
            View::Group => "Kelompok",
            View::Location => "Lokasi",
            View::Measures => "Ukuran",
        };
        let width = (ui.available_width() - tokens::SPACE_2) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            let show = dialog::wide_button(
                ui,
                dialog::Kind::Plain,
                &format!("Tampil: {view_text}"),
                width,
            );
            egui::Popup::menu(&show).show(|ui| {
                for (view, label) in [
                    (View::Item, "Item"),
                    (View::Page, "Halaman"),
                    (View::Group, "Kelompok"),
                    (View::Location, "Lokasi"),
                    (View::Measures, "Ukuran"),
                ] {
                    if ui
                        .selectable_label(self.takeoff_state.view == view, label)
                        .clicked()
                    {
                        self.takeoff_state.view = view;
                        ui.close();
                    }
                }
            });
            let scale = dialog::wide_button(ui, dialog::Kind::Plain, &scale_text, width);
            egui::Popup::menu(&scale)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_width(260.0);
                    self.scale_box(ui);
                });
        });
        let mut new_group = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            let add = dialog::wide_button(ui, dialog::Kind::Primary, "+ Item", width);
            egui::Popup::menu(&add).show(|ui| {
                for (icon, kind) in [
                    (Icon::Count, Kind::Count),
                    (Icon::Linear, Kind::Linear),
                    (Icon::Area, Kind::Area),
                    (Icon::Segment, Kind::Segment),
                    (Icon::Circle, Kind::Circle),
                    (Icon::Arc, Kind::Arc),
                ] {
                    let hint = format!("Tambah item {}", kind.label());
                    ui.horizontal(|ui| {
                        if icons::button(ui, icon, &hint, false, true).clicked() {
                            if let Some(project) = &mut self.project {
                                project.takeoff.add_item(kind);
                            }
                            let tool = Tool::for_kind(kind);
                            self.set_tool(tool);
                            ui.close();
                        }
                        ui.label(kind.label());
                    });
                }
            });
            new_group = dialog::wide_button(ui, dialog::Kind::Plain, "+ Kelompok", width).clicked();
        });
        if new_group {
            self.open_group_form(None);
        }
        if self.takeoff_state.view == View::Item {
            let query = &mut self.takeoff_state.query;
            let wide = ui.available_width();
            let field = dialog::field(ui, query, "Cari item", wide);
            let tint = color(palette(ui.ctx()).text_2);
            let spot = Rect::from_center_size(
                pos2(field.rect.right() - tokens::SPACE_4, field.rect.center().y),
                Vec2::splat(tokens::ICON),
            );
            icons::paint(ui, Icon::Search, spot, tokens::ICON, tint);
        }
    }

    /// Semua ukuran satu per satu; klik untuk melompat ke sana.
    fn measure_list(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let takeoff = &project.takeoff;
        if takeoff.data.measures.is_empty() {
            ui.add_space(tokens::SPACE_4);
            note(ui, "Belum ada ukuran.");
            return;
        }
        let mut jump = None;
        // Hanya baris yang terlihat yang disusun; proyek besar punya ribuan ukuran.
        let rows = &takeoff.data.measures;
        for m in rows {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
            if response.clicked() {
                jump = Some((m.id, m.item_id, m.page));
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let Some(item) = takeoff.item(m.item_id) else {
                continue;
            };
            let t = palette(ui.ctx());
            if self.drawing.selected == Some(m.id) || response.hovered() {
                ui.painter()
                    .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
            }
            let tag = m.extra.get("tag").and_then(|v| v.as_str()).unwrap_or("");
            let name = format!("{} · {} {tag}", m.page + 1, item.name);
            let value = takeoff.quantity(m).map_or("tanpa skala".to_owned(), |q| {
                format_quantity(q, item.kind.unit())
            });
            let sign = if m.deduct { "−" } else { "" };
            let font = theme::body(tokens::FONT_LABEL);
            let left = Rect::from_min_max(rect.min, pos2(rect.right() - 90.0, rect.bottom()));
            ui.painter_at(left).text(
                pos2(rect.left() + 6.0, rect.center().y),
                Align2::LEFT_CENTER,
                name,
                font.clone(),
                color(t.text),
            );
            ui.painter().text(
                pos2(rect.right() - 6.0, rect.center().y),
                Align2::RIGHT_CENTER,
                format!("{sign}{value}"),
                font,
                color(t.text),
            );
        }
        if let Some((id, item, page)) = jump {
            self.drawing.selected = Some(id);
            if let Some(project) = &mut self.project {
                project.takeoff.set_active(item);
            }
            self.go_to(page);
        }
    }

    /// Total per halaman, kelompok, atau lokasi.
    fn summary_list(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let sections = takeoff_list::sections(&project.takeoff, self.takeoff_state.view);
        if sections.is_empty() {
            ui.add_space(tokens::SPACE_4);
            note(ui, "Belum ada ukuran berskala untuk diringkas.");
            return;
        }
        let mut jump = None;
        for section in sections {
            ui.add_space(tokens::SPACE_2);
            let title = egui::RichText::new(&section.title).font(theme::strong(tokens::FONT_BODY));
            ui.label(title);
            for (id, name, amount, unit) in &section.rows {
                let response = ui
                    .horizontal(|ui| {
                        let label = egui::Label::new(name).truncate().sense(Sense::click());
                        let clicked = ui.add(label).clicked();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(format_quantity(*amount, *unit));
                        });
                        clicked
                    })
                    .inner;
                if response {
                    jump = Some(*id);
                }
            }
            for (unit, sum) in section.totals() {
                value_row(ui, "Jumlah", format_quantity(sum, unit));
            }
        }
        if let Some(id) = jump
            && let Some(project) = &mut self.project
        {
            project.takeoff.set_active(id);
            self.takeoff_state.view = View::Item;
        }
    }

    /// Kotak skala menurut desain: judul, status, Kalibrasi | Isi 1:n, Verifikasi, terapkan ke semua.
    fn scale_box(&mut self, ui: &mut Ui) {
        let page = self.page_at(self.center.1);
        let count = self.sizes.len();
        let Some(project) = &self.project else {
            return;
        };
        let title = match project.takeoff.scale_of(page) {
            Some(s) => ratio_of(s).map_or("Skala khusus".to_owned(), |n| format!("Skala 1:{n}")),
            None => "Skala belum diatur".to_owned(),
        };
        let status = if project.takeoff.is_verified(page) {
            "Skala sudah diverifikasi"
        } else {
            "Skala belum diverifikasi"
        };
        let mut all = project.takeoff.data.apply_all;
        ui.label(egui::RichText::new(title).font(theme::strong(tokens::FONT_HEADING)));
        note(ui, status);
        let (calibrate, ratio) = dialog::pair_plain(ui, ("Kalibrasi", true), ("Isi 1:n", true));
        let verify = dialog::wide_button(
            ui,
            dialog::Kind::Plain,
            "Verifikasi skala",
            ui.available_width(),
        )
        .clicked();
        let changed = ui.checkbox(&mut all, "Terapkan ke semua halaman").changed();
        note(ui, &format!("Halaman {} dari {count}", page + 1));
        if changed && let Some(project) = &mut self.project {
            project.takeoff.set_apply_all(all);
        }
        if calibrate {
            self.set_tool(Tool::Calibrate);
        }
        if verify {
            self.set_tool(Tool::Verify);
        }
        if ratio {
            self.open_ratio();
        }
    }

    pub(crate) fn open_ratio(&mut self) {
        self.dialogs.ratio = Some(String::new());
        self.dialogs.error.clear();
    }

    fn item_list(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let takeoff = &project.takeoff;
        if takeoff.data.items.is_empty() {
            ui.add_space(tokens::SPACE_4);
            ui.label("Belum ada item.");
            note(ui, "Pilih Hitung, Garis, atau Luas lalu klik di gambar.");
            return;
        }
        // Kelompok dulu (urutan tersimpan), item tanpa kelompok di akhir.
        let groups = &takeoff.data.groups;
        let known = |id: Option<u64>| id.filter(|id| groups.iter().any(|g| g.id == *id));
        let sections = groups
            .iter()
            .map(|g| (Some((g.id, g.name.clone())), Some(g.id)))
            .chain([(None, None)]);
        let query = &self.takeoff_state.query;
        let rows: Vec<Section> = sections
            .map(|(title, id)| {
                let items = takeoff
                    .data
                    .items
                    .iter()
                    .filter(|i| known(i.group_id) == id)
                    .filter(|i| takeoff_list::matches(takeoff, i, query))
                    .cloned()
                    .collect();
                (title, items)
            })
            .collect();
        let searching = !query.trim().is_empty();
        let active = takeoff.data.active_item;
        let mut rename = None;
        for (title, items) in rows {
            if searching && items.is_empty() {
                continue;
            }
            let mut open = true;
            if let Some((id, title)) = title {
                let summary = self.group_summary(&items);
                let key = ui.make_persistent_id(("kelompok-terbuka", id));
                open = ui.data(|d| d.get_temp(key)).unwrap_or(true) || searching;
                let (clicked, renamed) = group_header(ui, &title, &summary, open);
                if clicked {
                    open = !open;
                    ui.data_mut(|d| d.insert_temp(key, open));
                }
                if renamed {
                    rename = Some(id);
                }
            }
            if !open {
                continue;
            }
            for item in items {
                self.item_row(ui, &item, active == Some(item.id));
            }
        }
        if rename.is_some() {
            self.open_group_form(rename);
        }
    }

    /// Jumlah satu kelompok: satu satuan dijumlah, campuran cukup menyebut banyaknya item.
    fn group_summary(&self, items: &[Item]) -> String {
        let Some(project) = &self.project else {
            return String::new();
        };
        let mut sums = std::collections::BTreeMap::new();
        for item in items {
            let totals = project.takeoff.totals(item.id);
            let unit = totals.unit.unwrap_or(item.kind.unit());
            *sums.entry(unit).or_insert(0.0) += totals.amount;
        }
        match sums.into_iter().collect::<Vec<_>>().as_slice() {
            [(unit, sum)] => format_quantity(*sum, *unit),
            _ => format!("{} item", items.len()),
        }
    }

    fn dimension_list(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let takeoff = &project.takeoff;
        if takeoff.data.dimensions.is_empty() {
            return;
        }
        let mut shown = takeoff.dimensions_shown();
        let rows: Vec<(u64, usize, String, String)> = takeoff
            .data
            .dimensions
            .iter()
            .map(|d| {
                let name = format!("Hal {} · {}", d.page + 1, d.kind().label());
                (d.id, d.page, name, takeoff.dimension_text(d))
            })
            .collect();
        ui.add_space(tokens::SPACE_2);
        ui.separator();
        let mut toggled = false;
        ui.horizontal(|ui| {
            let title = format!("Dimensi ({})", rows.len());
            ui.label(egui::RichText::new(title).font(theme::strong(tokens::FONT_BODY)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggled = ui.checkbox(&mut shown, "Tampilkan").changed();
            });
        });
        if toggled && let Some(project) = &mut self.project {
            project.takeoff.show_dimensions(shown);
        }
        for (id, page, name, value) in rows {
            ui.horizontal(|ui| {
                let tint = color(palette(ui.ctx()).text_2);
                let label = egui::RichText::new(name)
                    .color(tint)
                    .size(tokens::FONT_CAPTION);
                let jump = ui
                    .add(egui::Label::new(label).sense(Sense::click()))
                    .clicked();
                if jump {
                    self.drawing.selected = Some(id);
                    self.go_to(page);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let remove = ui.add(egui::Button::new("×").frame(false));
                    if remove.on_hover_text("Hapus dimensi").clicked() {
                        self.drawing.selected = Some(id);
                        self.delete_selected();
                    }
                    ui.label(value);
                });
            });
        }
    }

    fn item_row(&mut self, ui: &mut Ui, item: &Item, active: bool) {
        let t = palette(ui.ctx());
        let Some(project) = &self.project else {
            return;
        };
        let totals = project.takeoff.totals(item.id);
        let amount = format_quantity(totals.amount, totals.unit.unwrap_or(item.kind.unit()));
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
        if active {
            ui.painter()
                .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.accent_soft));
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
        }
        let dot =
            Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), Vec2::splat(10.0));
        ui.painter().rect_filled(dot, 3.0, swatch(&item.color));
        let fade = if item.hidden { 0.45 } else { 1.0 };
        let name = Rect::from_min_max(
            pos2(rect.left() + 28.0, rect.top()),
            pos2(rect.right() - 108.0, rect.bottom()),
        );
        ui.painter_at(name).text(
            name.left_center(),
            Align2::LEFT_CENTER,
            &item.name,
            theme::body(tokens::FONT_BODY),
            color(t.text).gamma_multiply(fade),
        );
        let value = if totals.unscaled > 0 && totals.unscaled == totals.count {
            "tanpa skala".to_owned()
        } else {
            amount
        };
        ui.painter().text(
            pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            value,
            theme::body(tokens::FONT_BODY),
            color(t.text).gamma_multiply(fade),
        );
        if response.clicked() {
            if let Some(project) = &mut self.project {
                project.takeoff.set_active(item.id);
            }
            // Alat ikut tipe item agar klik berikutnya masuk ke item ini.
            if self.drawing.tool.kind().is_some() {
                self.set_tool(Tool::for_kind(item.kind));
            }
        }
        self.item_menu(&response, item);
        if active {
            self.item_actions(ui, item);
        }
    }

    /// Menu klik kanan item (desain: "Klik kanan item takeoff").
    fn item_menu(&mut self, response: &egui::Response, item: &Item) {
        let Some(project) = &self.project else {
            return;
        };
        let groups: Vec<(u64, String)> = project
            .takeoff
            .data
            .groups
            .iter()
            .map(|g| (g.id, g.name.clone()))
            .collect();
        let hidden_label = if item.hidden {
            "Tampilkan item"
        } else {
            "Sembunyikan item"
        };
        let lock_label = if item.locked {
            "Buka kunci item"
        } else {
            "Kunci item"
        };
        let mut rows = vec![
            Row::Item(Icon::Assembly, "Komponen…", "", None),
            Row::Item(Icon::Library, "Simpan ke pustaka", "", None),
            Row::Sep,
            Row::Item(Icon::Eye, hidden_label, "", None),
            Row::Item(Icon::Lock, lock_label, "", None),
            Row::Item(Icon::Crosshair, "Tampilkan hanya item ini", "", None),
            Row::Item(Icon::Gear, "Properti item", "", None),
            Row::Item(Icon::Delete, "Hapus item", "", None),
            Row::Sep,
        ];
        let first_group = rows.len();
        for (_, name) in &groups {
            rows.push(Row::Item(Icon::MoveIn, name, "", None));
        }
        rows.push(Row::Item(Icon::MoveIn, "Tanpa kelompok", "", None));
        let mut pick = None;
        response.context_menu(|ui| {
            pick = pick_row(ui, &rows);
        });
        let mut target = None;
        let (mut parts, mut keep) = (false, false);
        match pick {
            Some(0) => parts = true,
            Some(1) => keep = true,
            Some(3) => {
                if let Some(project) = &mut self.project {
                    project
                        .takeoff
                        .update_item(item.id, |i| i.hidden = !i.hidden);
                }
            }
            Some(4) => {
                if let Some(project) = &mut self.project {
                    project
                        .takeoff
                        .update_item(item.id, |i| i.locked = !i.locked);
                }
            }
            Some(5) => {
                let solo = self.takeoff_state.solo == Some(item.id);
                self.takeoff_state.solo = (!solo).then_some(item.id);
            }
            Some(6) => self.open_item_properties(item),
            Some(7) => {
                if let Some(project) = &mut self.project {
                    project.takeoff.remove_item(item.id);
                    self.drawing.selected = None;
                    self.drawing.cancel();
                    self.toast(format!("Item \"{}\" dihapus", item.name), true);
                }
            }
            Some(n) if n >= first_group => {
                target = Some(groups.get(n - first_group).map(|(id, _)| *id));
            }
            _ => {}
        }
        if let Some(group) = target
            && let Some(project) = &mut self.project
        {
            project.takeoff.update_item(item.id, |i| i.group_id = group);
        }
        if parts {
            self.open_components(item.id);
        }
        if keep {
            self.save_to_library(item.id);
        }
    }

    fn item_actions(&mut self, ui: &mut Ui, item: &Item) {
        let (mut open_props, mut toggle_hidden, mut remove) = (false, false, false);
        let solo = self.takeoff_state.solo == Some(item.id);
        let kind = |on: bool| {
            if on {
                dialog::Kind::Primary
            } else {
                dialog::Kind::Plain
            }
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            let more = tokens::CONTROL_MD;
            let width = (ui.available_width() - more - 3.0 * tokens::SPACE_2) / 3.0;
            ui.spacing_mut().button_padding.x = 2.0;
            open_props = dialog::wide_button(ui, dialog::Kind::Plain, "Properti", width).clicked();
            if dialog::wide_button(ui, kind(solo), "Solo", width).clicked() {
                self.takeoff_state.solo = (!solo).then_some(item.id);
            }
            if dialog::wide_button(ui, kind(item.locked), "Kunci", width).clicked()
                && let Some(project) = &mut self.project
            {
                project
                    .takeoff
                    .update_item(item.id, |i| i.locked = !i.locked);
            }
            let button = dialog::wide_button(ui, dialog::Kind::Plain, "...", more);
            egui::Popup::menu(&button).show(|ui| {
                let label = if item.hidden {
                    "Tampilkan item"
                } else {
                    "Sembunyikan item"
                };
                toggle_hidden =
                    crate::dialog::button(ui, crate::dialog::Kind::Plain, label).clicked();
                remove =
                    crate::dialog::button(ui, crate::dialog::Kind::Plain, "Hapus item").clicked();
            });
        });
        if toggle_hidden && let Some(project) = &mut self.project {
            project
                .takeoff
                .update_item(item.id, |i| i.hidden = !i.hidden);
        }
        if open_props {
            self.open_item_properties(item);
        }
        if remove && let Some(project) = &mut self.project {
            project.takeoff.remove_item(item.id);
            self.drawing.selected = None;
            self.drawing.cancel();
            self.toast(format!("Item \"{}\" dihapus", item.name), true);
        }
        let extra = match (&self.project, item.kind) {
            (Some(project), Kind::Count) => project.takeoff.duplicate_points(item.id),
            _ => 0,
        };
        if extra > 0 {
            let tint = color(palette(ui.ctx()).warning);
            let text = format!("{extra} titik tampak dobel");
            ui.label(
                egui::RichText::new(text)
                    .color(tint)
                    .size(tokens::FONT_CAPTION),
            );
        }
    }

    fn selected_box(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let Some(m) = self
            .drawing
            .selected
            .and_then(|id| project.takeoff.data.measures.iter().find(|m| m.id == id))
        else {
            return;
        };
        let Some(item) = project.takeoff.item(m.item_id) else {
            return;
        };
        let value = project.takeoff.quantity(m);
        let around = (item.kind == Kind::Area)
            .then(|| project.takeoff.scale_at(m.page, m.pts.first().copied()))
            .flatten()
            .map(|s| {
                let closed = polyline_length(&m.pts)
                    + crate::takeoff::distance(m.pts[0], m.pts[m.pts.len() - 1]);
                closed * s
            });
        let name = item.name.clone();
        let unit = item.kind.unit();
        let deduct = m.deduct;
        ui.separator();
        ui.label(egui::RichText::new("Terpilih").font(theme::strong(tokens::FONT_BODY)));
        value_row(
            ui,
            if deduct { "Deduct" } else { &name },
            value.map_or("tanpa skala".into(), |q| format_quantity(q, unit)),
        );
        if let Some(around) = around {
            value_row(ui, "Keliling", format_quantity(around, Unit::Metre));
        }
        let id = self.drawing.selected;
        let (mut detail, mut remove) = (false, false);
        ui.horizontal(|ui| {
            remove =
                crate::dialog::button(ui, crate::dialog::Kind::Plain, "Hapus ukuran").clicked();
            detail = crate::dialog::button(ui, crate::dialog::Kind::Plain, "Rincian…").clicked();
        });
        if detail && let Some(id) = id {
            self.open_measure_form(id);
        }
        if remove {
            self.delete_selected();
        }
    }

    /// Tabel item dipisah tab, untuk ditempel ke Excel.
    pub(crate) fn table(&self) -> String {
        let mut out = String::from("Item\tTipe\tKuantitas\tSatuan\tSisa %\tPesan\n");
        let Some(project) = &self.project else {
            return out;
        };
        for item in &project.takeoff.data.items {
            let t = project.takeoff.totals(item.id);
            // Tanpa titik ribuan agar terbaca sebagai angka.
            let plain = |v: f64| format_number(v, 2).replace('.', "");
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\n",
                item.name.replace(['\t', '\n', '\r'], " "),
                item.kind.label(),
                plain(t.amount),
                t.unit.unwrap_or(item.kind.unit()).label(),
                plain(item.waste.unwrap_or(0.0)),
                plain(t.order),
            ));
        }
        out
    }

    /// Pil di atas kanvas: alat aktif, item tujuan, petunjuk, dan peringatan skala.
    pub(crate) fn tool_pill(&mut self, ui: &mut Ui, canvas: Rect) {
        if !self.measuring() || self.project.is_none() || self.find_flow.is_some() {
            return;
        }
        // "Tahap aktif" sudah menempati tempat itu.
        if self.mark_tool_selected() && self.marks.active.is_some() {
            return;
        }
        let t = palette(ui.ctx());
        let page = self.page_at(self.center.1);
        let tool = self.drawing.tool;
        let at = pos2(
            canvas.left() + self.left_inset(),
            canvas.top() + tokens::SPACE_4,
        );
        let mut ratio = false;
        let mut calibrate = false;
        egui::Area::new(egui::Id::unique("pil-alat"))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.horizontal(|ui| {
                        let Some(project) = &self.project else {
                            return;
                        };
                        let name = if self.drawing.deduct && tool != Tool::Calibrate {
                            format!("{} · Deduct", tool.label())
                        } else {
                            tool.label().to_owned()
                        };
                        ui.label(egui::RichText::new(name).color(color(t.accent)));
                        if tool != Tool::Calibrate
                            && let Some(item) = project
                                .takeoff
                                .active()
                                .filter(|i| Some(i.kind) == tool.kind())
                        {
                            ui.label(format!("Item: {}", item.name));
                        }
                        note(ui, tool.hint());
                        let needs_scale = !matches!(
                            tool,
                            Tool::Count
                                | Tool::Calibrate
                                | Tool::Dimension(DimKind::Angle)
                                | Tool::Mark(_)
                        );
                        if needs_scale && project.takeoff.scale_of(page).is_none() {
                            ui.separator();
                            ui.label(
                                egui::RichText::new("Skala belum diatur").color(color(t.warning)),
                            );
                            ratio =
                                crate::dialog::button(ui, crate::dialog::Kind::Plain, "Isi 1:n")
                                    .clicked();
                            calibrate = crate::dialog::button(
                                ui,
                                crate::dialog::Kind::Plain,
                                "Kalibrasi sekarang",
                            )
                            .clicked();
                        }
                    });
                });
            });
        if ratio {
            self.open_ratio();
        }
        if calibrate {
            self.set_tool(Tool::Calibrate);
        }
    }

    pub(crate) fn toast_pill(&mut self, ui: &mut Ui, canvas: Rect) {
        let Some(toast) = &self.toast else {
            return;
        };
        let left = toast.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.toast = None;
            return;
        }
        ui.ctx().request_repaint_after(left);
        let (text, undo, file) = (toast.text.clone(), toast.undo, toast.file.clone());
        let middle = self.focus_point(canvas).x;
        let mut clicked = false;
        let (mut open, mut reveal) = (false, false);
        // Bilah Cari simbol menempati dasar kanvas; toast duduk di atasnya, bukan menimpanya.
        let lift = if self.find_flow.is_some() { 56.0 } else { 0.0 };
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(middle, canvas.bottom() - 68.0 - lift))
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.horizontal(|ui| {
                        ui.label(text);
                        if undo {
                            clicked =
                                crate::dialog::button(ui, crate::dialog::Kind::Plain, "Urungkan")
                                    .clicked();
                        }
                        if file.is_some() {
                            open = crate::dialog::button(ui, crate::dialog::Kind::Primary, "Buka")
                                .clicked();
                            reveal =
                                crate::dialog::button(ui, crate::dialog::Kind::Plain, "Folder")
                                    .clicked();
                        }
                    });
                });
            });
        if clicked {
            self.toast = None;
            self.undo();
        }
        if let Some(path) = file {
            if open {
                self.toast = None;
                let is_pdf = path.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("pdf") || e.eq_ignore_ascii_case("pkp")
                });
                if is_pdf {
                    // Tab baru, agar dokumen yang sedang dikerjakan tidak tertimpa.
                    self.new_tab_request = Some(path);
                } else {
                    shell_open(&path);
                }
            } else if reveal {
                shell_reveal(&path);
            }
        }
    }

    pub(crate) fn takeoff_dialogs(&mut self, ctx: &egui::Context) {
        self.dialogs.calibrating = self.drawing.calibration.is_some();
        self.calibration_dialog(ctx);
        self.ratio_dialog(ctx);
        self.sheet_dialog(ctx);
        self.page_dialog(ctx);
        self.properties_dialog(ctx);
        self.takeoff_tool_dialog(ctx);
        self.progress_tool_dialog(ctx);
        self.report_dialog(ctx);
        self.unsaved_dialog(ctx);
        self.save_choice_dialog(ctx);
        self.recovery_dialog(ctx);
    }

    fn recovery_dialog(&mut self, ctx: &egui::Context) {
        let Some(entry) = &self.recoverable else {
            return;
        };
        let when = crate::progress_dialog::local_time(&entry.written);
        let mut counts = Vec::new();
        let measures = entry.takeoff.measures.len();
        if measures > 0 {
            counts.push(format!("{measures} ukuran takeoff"));
        }
        let marks = entry.progress.items.len();
        if marks > 0 {
            counts.push(format!("{marks} penanda progres"));
        }
        let mut body = format!("“{}” punya perubahan yang belum disimpan", self.name);
        if !counts.is_empty() {
            body = format!("{body}: {}", counts.join(" dan "));
        }
        body.push('.');
        let (mut restore, mut discard) = (false, false);
        // Harus dijawab: Esc atau klik di luar tidak menutup, agar salinan tidak tertimpa.
        dialog::show(
            ctx,
            "pemulihan",
            Size::Medium,
            "Pulihkan perubahan?",
            |ui| {
                dialog::text(ui, &body);
                dialog::caption(ui, &format!("Salinan dibuat {when}."));
                dialog::footer(
                    ui,
                    |ui| discard = dialog::button(ui, Button::Danger, "Buang salinan").clicked(),
                    |ui| restore = dialog::button(ui, Button::Primary, "Pulihkan").clicked(),
                );
                restore |= !discard && dialog::enter(ui);
            },
        );
        if restore || discard {
            self.answer_recovery(restore);
        }
    }

    fn calibration_dialog(&mut self, ctx: &egui::Context) {
        let Some((page, length)) = self.drawing.calibration else {
            return;
        };
        let count = self.sizes.len();
        let mut apply = false;
        let mut cancel = false;
        let mut all = self
            .project
            .as_ref()
            .is_some_and(|p| p.takeoff.data.apply_all);
        let before = all;
        let response = dialog::show(ctx, "kalibrasi", Size::Small, "Kalibrasi skala", |ui| {
            dialog::text(ui, "Jarak sebenarnya antara dua titik yang diklik.");
            let field = dialog::wide_field(ui, &mut self.dialogs.length, "mis. 12 m, 250 cm");
            apply |= dialog::enter(ui);
            dialog::autofocus(ui, &field);
            dialog::check(ui, &mut all, "Terapkan ke semua halaman");
            dialog::error(ui, &self.dialogs.error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Terapkan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if all != before
            && let Some(project) = &mut self.project
        {
            project.takeoff.set_apply_all(all);
        }
        if cancel || response.should_close() {
            self.drawing.calibration = None;
            self.dialogs.error.clear();
        } else if apply {
            match parse_length(&self.dialogs.length) {
                Ok(metres) => {
                    if let Some(project) = &mut self.project {
                        project.takeoff.set_scale(page, metres / length, count);
                    }
                    self.drawing.calibration = None;
                    self.dialogs.error.clear();
                    self.set_tool(Tool::Select);
                }
                Err(error) => self.dialogs.error = error,
            }
        }
    }

    fn ratio_dialog(&mut self, ctx: &egui::Context) {
        if self.dialogs.ratio.is_none() {
            return;
        }
        let page = self.page_at(self.center.1);
        let count = self.sizes.len();
        let mut apply = false;
        let mut cancel = false;
        let response = dialog::show(ctx, "skala", Size::Small, "Skala 1:n", |ui| {
            dialog::text(ui, "Skala cetak yang tertulis di gambar.");
            if let Some(text) = &mut self.dialogs.ratio {
                let field = dialog::wide_field(ui, text, "1:100");
                apply |= dialog::enter(ui);
                dialog::autofocus(ui, &field);
            }
            dialog::error(ui, &self.dialogs.error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Terapkan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            self.dialogs.ratio = None;
        } else if apply {
            let text = self.dialogs.ratio.clone().unwrap_or_default();
            match parse_ratio(&text) {
                Ok(scale) => {
                    if let Some(project) = &mut self.project {
                        project.takeoff.set_scale(page, scale, count);
                    }
                    self.dialogs.ratio = None;
                }
                Err(error) => self.dialogs.error = error,
            }
        }
    }

    /// Buka dialog properti item.
    pub(crate) fn open_item_properties(&mut self, item: &Item) {
        self.dialogs.properties = Some(Properties {
            location: item
                .extra
                .get("location")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned(),
            id: item.id,
            title: format!("Properti: {}", item.name),
            name: item.name.clone(),
            height: number_field(item.height),
            thickness: number_field(item.thickness),
            waste: number_field(item.waste),
            multiplier: number_field(item.multiplier),
            pitch: number_field(item.extra.get("pitch").and_then(|v| v.as_f64())),
            color: item.color.clone(),
        });
        self.dialogs.error.clear();
    }

    fn properties_dialog(&mut self, ctx: &egui::Context) {
        let Some(form) = &mut self.dialogs.properties else {
            return;
        };
        let error = self.dialogs.error.clone();
        let title = form.title.clone();
        let mut apply = false;
        let mut cancel = false;
        let response = dialog::show(ctx, "properti", Size::Medium, &title, |ui| {
            for (label, value) in [
                ("Nama", &mut form.name),
                ("Lokasi atau fase", &mut form.location),
                ("Tinggi (m)", &mut form.height),
                ("Tebal atau kedalaman (m)", &mut form.thickness),
                ("Sisa (%)", &mut form.waste),
                ("Pengali", &mut form.multiplier),
                ("Kemiringan (derajat)", &mut form.pitch),
            ] {
                dialog::form_row(ui, label, value);
            }
            ui.horizontal(|ui| {
                let size = egui::vec2(dialog::LABEL_WIDTH, tokens::CONTROL_MD);
                ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(dialog::LABEL_WIDTH);
                        dialog::text(ui, "Warna");
                    },
                );
                crate::color_pick::button(ui, &mut form.color, tokens::CONTROL_MD);
            });
            apply |= dialog::enter(ui);
            dialog::error(ui, &error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Simpan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            self.dialogs.properties = None;
            return;
        }
        if !apply {
            return;
        }
        let parsed = (|| {
            let name = form.name.trim().to_owned();
            if name.is_empty() {
                return Err("Nama tidak boleh kosong".to_owned());
            }
            Ok((
                form.id,
                name,
                crate::color_pick::parse_hex(&form.color).unwrap_or_else(|| form.color.clone()),
                form.location.trim().chars().take(60).collect::<String>(),
                parse_field(&form.height)?,
                parse_field(&form.thickness)?,
                parse_field(&form.waste)?,
                parse_field(&form.multiplier)?,
                match parse_field(&form.pitch)? {
                    Some(p) if p >= 89.0 => return Err("Kemiringan harus di bawah 89°".to_owned()),
                    p => p,
                },
            ))
        })();
        match parsed {
            Ok((id, name, color, location, height, thickness, waste, multiplier, pitch)) => {
                if let Some(project) = &mut self.project {
                    project.takeoff.update_item(id, |i| {
                        i.name = name;
                        i.color = color;
                        match pitch.filter(|&p| p > 0.0) {
                            Some(p) => i.extra.insert("pitch".into(), p.into()),
                            None => i.extra.remove("pitch"),
                        };
                        if location.is_empty() {
                            i.extra.remove("location");
                        } else {
                            i.extra.insert("location".into(), location.into());
                        }
                        i.height = height;
                        i.thickness = thickness;
                        i.waste = Some(waste.unwrap_or(0.0));
                        i.multiplier = Some(multiplier.unwrap_or(1.0));
                    });
                }
                self.dialogs.properties = None;
            }
            Err(error) => self.dialogs.error = error,
        }
    }

    /// Susunan halaman berubah pada PDF biasa: timpa berkas asli atau simpan sebagai.
    fn save_choice_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.save_choice {
            return;
        }
        let (has_data, decrypted) = (
            self.has_page_data(),
            self.project.as_ref().is_some_and(|p| p.decrypted),
        );
        let body = format!("Susunan halaman “{}” berubah.", self.name);
        let can_overwrite = !has_data && !decrypted;
        let (mut overwrite, mut save_as, mut cancel) = (false, false, false);
        let response = dialog::show(
            ctx,
            "simpan-pilihan",
            Size::Medium,
            "Simpan perubahan",
            |ui| {
                dialog::text(ui, &body);
                if has_data {
                    dialog::text(
                        ui,
                        "Takeoff, progres, dan markup hanya ikut bila disimpan sebagai .pkp.",
                    );
                } else if decrypted {
                    dialog::text(ui, "PDF ini bersandi; berkas asli tidak ditimpa.");
                } else {
                    dialog::caption(
                        ui,
                        "Timpa berkas asli mengganti PDF-nya dan tidak bisa dibatalkan.",
                    );
                }
                dialog::footer(
                    ui,
                    |ui| {
                        ui.add_enabled_ui(can_overwrite, |ui| {
                            overwrite =
                                dialog::button(ui, Button::Plain, "Timpa berkas asli").clicked();
                        });
                    },
                    |ui| {
                        save_as = dialog::button(ui, Button::Primary, "Simpan sebagai…").clicked();
                        cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                    },
                );
                save_as |= !overwrite && !cancel && dialog::enter(ui);
            },
        );
        let mut done = false;
        if cancel || response.should_close() {
            self.dialogs.save_choice = false;
            self.pending = None;
        } else if overwrite {
            let target = self.project.as_ref().map(|p| p.source_path.clone());
            if let Some(target) = target {
                match self.write_pdf(&target) {
                    Ok(()) => done = true,
                    Err(error) => self.toast(format!("Gagal menyimpan: {error}"), false),
                }
            }
        } else if save_as {
            done = self.save_as_picker();
        }
        if done {
            self.dialogs.save_choice = false;
            self.proceed(ctx);
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.unsaved {
            return;
        }
        let body = format!(
            "Perubahan pada “{}” akan hilang jika tidak disimpan.",
            self.name
        );
        let (mut save, mut discard, mut cancel) = (false, false, false);
        let title = "Simpan perubahan?";
        let response = dialog::show(ctx, "belum-disimpan", Size::Medium, title, |ui| {
            dialog::text(ui, &body);
            dialog::footer(
                ui,
                |ui| discard = dialog::button(ui, Button::Danger, "Jangan simpan").clicked(),
                |ui| {
                    save = dialog::button(ui, Button::Primary, "Simpan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
            save |= !discard && !cancel && dialog::enter(ui);
        });
        if cancel || response.should_close() {
            self.dialogs.unsaved = false;
            self.pending = None;
        } else if discard {
            self.dialogs.unsaved = false;
            self.forget_recovery();
            self.proceed(ctx);
        } else if save {
            self.dialogs.unsaved = false;
            if self.needs_save_choice() {
                // Tindakan yang tertunda (tutup, buka lain) jalan setelah pilihan disimpan.
                self.dialogs.save_choice = true;
            } else if self.save(false) {
                self.proceed(ctx);
            } else {
                self.pending = None;
            }
        }
    }
}

/// Kepala kelompok: panah, nama, jumlah di kanan. Klik melipat, klik ganda mengubah kelompok.
/// Mengembalikan (diklik, klik ganda).
pub(crate) fn group_header(ui: &mut Ui, title: &str, summary: &str, open: bool) -> (bool, bool) {
    let t = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
    }
    let c = pos2(rect.left() + 14.0, rect.center().y);
    let stroke = Stroke::new(1.4, color(t.text_2));
    let points = if open {
        [
            c + vec2(-4.0, -2.0),
            c + vec2(0.0, 2.0),
            c + vec2(4.0, -2.0),
        ]
    } else {
        [
            c + vec2(-2.0, -4.0),
            c + vec2(2.0, 0.0),
            c + vec2(-2.0, 4.0),
        ]
    };
    ui.painter().line(points.to_vec(), stroke);
    ui.painter().text(
        pos2(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        theme::strong(tokens::FONT_BODY),
        color(t.text),
    );
    ui.painter().text(
        pos2(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        summary,
        theme::body(tokens::FONT_CAPTION),
        color(t.text_2),
    );
    let response = response.on_hover_text("Klik ganda untuk mengubah kelompok");
    (response.clicked(), response.double_clicked())
}

#[cfg(test)]
mod width_tests {
    use super::*;

    #[test]
    fn dragged_width_stays_within_limits() {
        let w = AtomicU32::new(312.0f32.to_bits());
        resize(&w, 40.0);
        assert_eq!(f32::from_bits(w.load(Ordering::Relaxed)), 352.0);
        resize(&w, 1000.0);
        assert_eq!(f32::from_bits(w.load(Ordering::Relaxed)), 520.0);
        resize(&w, -1000.0);
        assert_eq!(f32::from_bits(w.load(Ordering::Relaxed)), 260.0);
    }
}
