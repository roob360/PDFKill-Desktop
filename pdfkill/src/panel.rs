//! Panel kanan Takeoff, dialog, pil alat, dan pemberitahuan singkat.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Key, Layout, Margin, Rect, Sense, Stroke, Ui, Vec2,
    pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::measure::{Tool, swatch};
use crate::pages::PageForm;
use crate::progress_dialog::SheetForm;
use crate::report::Report;
use crate::takeoff::{
    DimKind, Item, Kind, Unit, format_number, format_quantity, parse_length, parse_ratio,
    polyline_length, ratio_of,
};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, PanelTab, Viewer};

pub const WIDTH: f32 = 300.0;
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
    }
}

struct Properties {
    id: u64,
    name: String,
    height: String,
    thickness: String,
    waste: String,
    multiplier: String,
}

pub struct Toast {
    text: String,
    undo: bool,
    until: Instant,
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

fn primary(ui: &mut Ui, label: &str) -> egui::Response {
    let t = palette(ui.ctx());
    let text = egui::RichText::new(label).color(color(t.on_accent));
    ui.add(
        egui::Button::new(text)
            .fill(color(t.accent))
            .min_size(vec2(0.0, tokens::CONTROL_MD)),
    )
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
        self.mode == Mode::Engineering && self.right_panel && self.project.is_some()
    }

    /// Ruang di kanan kanvas yang tertutup panel.
    pub(crate) fn right_inset(&self) -> f32 {
        if self.takeoff_shown() {
            WIDTH + tokens::SPACE_4 + tokens::SPACE_3
        } else {
            0.0
        }
    }

    pub(crate) fn toast(&mut self, text: String, undo: bool) {
        self.toast = Some(Toast {
            text,
            undo,
            until: Instant::now() + TOAST,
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
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(WIDTH - 26.0);
                        ui.set_height(height - 26.0);
                        self.panel_tabs(ui);
                        ui.add_space(tokens::SPACE_2);
                        match self.tab {
                            PanelTab::Takeoff => self.takeoff_content(ui),
                            PanelTab::Progress => self.progress_content(ui),
                        }
                    });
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
                    for (label, tab) in [
                        ("Takeoff", Some(PanelTab::Takeoff)),
                        ("Progres", Some(PanelTab::Progress)),
                        ("Uji", None),
                    ] {
                        let selected = tab == Some(self.tab);
                        let response =
                            crate::sidebar::tab_button(ui, label, 88.0, selected, tab.is_some());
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
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (icon, kind) in [
                (Icon::Count, Kind::Count),
                (Icon::Linear, Kind::Linear),
                (Icon::Area, Kind::Area),
                (Icon::Segment, Kind::Segment),
                (Icon::Circle, Kind::Circle),
                (Icon::Arc, Kind::Arc),
            ] {
                let hint = format!("Tambah item {}", kind.label());
                if icons::button(ui, icon, &hint, false, true).clicked() {
                    if let Some(project) = &mut self.project {
                        project.takeoff.add_item(kind);
                    }
                    let tool = Tool::for_kind(kind);
                    self.set_tool(tool);
                }
            }
        });
        note(ui, "Tambah item");
        ui.add_space(tokens::SPACE_2);
        self.scale_box(ui);
        ui.add_space(tokens::SPACE_2);

        let bottom = 44.0
            + if self.drawing.selected.is_some() {
                96.0
            } else {
                0.0
            };
        let list = (ui.available_height() - bottom).max(60.0);
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.item_list(ui);
                self.dimension_list(ui);
            });
        self.selected_box(ui);
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let has_items = self
                .project
                .as_ref()
                .is_some_and(|p| !p.takeoff.data.items.is_empty());
            let button = egui::Button::new("Salin tabel")
                .min_size(vec2(ui.available_width(), tokens::CONTROL_MD));
            if ui.add_enabled(has_items, button).clicked() {
                ui.ctx().copy_text(self.table());
                self.toast("Tabel disalin".into(), false);
            }
            let button = egui::Button::new("Ekspor Excel")
                .min_size(vec2(ui.available_width(), tokens::CONTROL_MD));
            if ui.add_enabled(has_items, button).clicked() {
                self.ask_export(Report::Takeoff);
            }
        });
    }

    fn scale_box(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let page = self.page_at(self.center.1);
        let count = self.sizes.len();
        Frame::new()
            .fill(color(t.surface_2))
            .corner_radius(CornerRadius::same(tokens::RADIUS_MD as u8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let Some(project) = &self.project else {
                    return;
                };
                let mut calibrate = false;
                let mut ratio = false;
                ui.horizontal(|ui| {
                    let text = match project.takeoff.scale_of(page) {
                        Some(s) => ratio_of(s)
                            .map_or("Skala khusus".to_owned(), |n| format!("Skala 1:{n}")),
                        None => "Skala belum diatur".to_owned(),
                    };
                    ui.label(egui::RichText::new(text).font(theme::strong(tokens::FONT_BODY)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ratio = ui.button("1:n").clicked();
                        calibrate = ui.button("Kalibrasi").clicked();
                    });
                });
                let mut all = project.takeoff.data.apply_all;
                let changed = ui.checkbox(&mut all, "Terapkan ke semua halaman").changed();
                note(ui, &format!("Halaman {} dari {count}", page + 1));
                if changed && let Some(project) = &mut self.project {
                    project.takeoff.set_apply_all(all);
                }
                if calibrate {
                    self.set_tool(Tool::Calibrate);
                }
                if ratio {
                    self.open_ratio();
                }
            });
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
            .map(|g| (Some(g.name.clone()), Some(g.id)))
            .chain([(None, None)]);
        let rows: Vec<(Option<String>, Vec<Item>)> = sections
            .map(|(title, id)| {
                let items = takeoff
                    .data
                    .items
                    .iter()
                    .filter(|i| known(i.group_id) == id)
                    .cloned()
                    .collect();
                (title, items)
            })
            .collect();
        let active = takeoff.data.active_item;
        for (title, items) in rows {
            if let Some(title) = title {
                ui.add_space(tokens::SPACE_2);
                ui.label(egui::RichText::new(title).font(theme::strong(tokens::FONT_BODY)));
            }
            for item in items {
                self.item_row(ui, &item, active == Some(item.id));
            }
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
        if active {
            self.item_actions(ui, item);
        }
    }

    fn item_actions(&mut self, ui: &mut Ui, item: &Item) {
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let eye = if item.hidden { Icon::EyeOff } else { Icon::Eye };
            if icons::button(ui, eye, "Tampil atau sembunyi", item.hidden, true).clicked()
                && let Some(project) = &mut self.project
            {
                project
                    .takeoff
                    .update_item(item.id, |i| i.hidden = !i.hidden);
            }
            if icons::button(ui, Icon::Lock, "Kunci item", item.locked, true).clicked()
                && let Some(project) = &mut self.project
            {
                project
                    .takeoff
                    .update_item(item.id, |i| i.locked = !i.locked);
            }
            if icons::button(ui, Icon::Gear, "Properti item", false, true).clicked() {
                self.dialogs.properties = Some(Properties {
                    id: item.id,
                    name: item.name.clone(),
                    height: number_field(item.height),
                    thickness: number_field(item.thickness),
                    waste: number_field(item.waste),
                    multiplier: number_field(item.multiplier),
                });
                self.dialogs.error.clear();
            }
            if icons::button(ui, Icon::Delete, "Hapus item", false, true).clicked()
                && let Some(project) = &mut self.project
            {
                project.takeoff.remove_item(item.id);
                self.drawing.selected = None;
                self.drawing.cancel();
                self.toast(format!("Item \"{}\" dihapus", item.name), true);
            }
        });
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
        if ui.button("Hapus ukuran").clicked() {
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
        if !self.measuring() || self.project.is_none() {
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
                            ratio = ui.button("Isi 1:n").clicked();
                            calibrate = ui.button("Kalibrasi sekarang").clicked();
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
        let (text, undo) = (toast.text.clone(), toast.undo);
        let middle = self.focus_point(canvas).x;
        let mut clicked = false;
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(middle, canvas.bottom() - 68.0))
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.horizontal(|ui| {
                        ui.label(text);
                        if undo {
                            clicked = ui.button("Urungkan").clicked();
                        }
                    });
                });
            });
        if clicked {
            self.toast = None;
            self.undo();
        }
    }

    pub(crate) fn takeoff_dialogs(&mut self, ctx: &egui::Context) {
        self.dialogs.calibrating = self.drawing.calibration.is_some();
        self.calibration_dialog(ctx);
        self.ratio_dialog(ctx);
        self.sheet_dialog(ctx);
        self.page_dialog(ctx);
        self.properties_dialog(ctx);
        self.unsaved_dialog(ctx);
        self.recovery_dialog(ctx);
    }

    fn recovery_dialog(&mut self, ctx: &egui::Context) {
        let Some(entry) = &self.recoverable else {
            return;
        };
        let when = entry
            .written
            .get(..16)
            .unwrap_or(&entry.written)
            .replace('T', " ");
        let count = entry.takeoff.measures.len();
        let (mut restore, mut discard) = (false, false);
        // Harus dijawab: Esc atau klik di luar tidak menutup, agar salinan tidak tertimpa.
        egui::Modal::new(egui::Id::unique("pemulihan")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(
                egui::RichText::new("Pulihkan takeoff?").font(theme::strong(tokens::FONT_TITLE)),
            );
            ui.label(format!(
                "Ada perubahan yang belum disimpan ({count} ukuran, {when} UTC)."
            ));
            ui.add_space(tokens::SPACE_3);
            ui.horizontal(|ui| {
                discard = ui.button("Buang salinan").clicked();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    restore = primary(ui, "Pulihkan").clicked();
                });
            });
        });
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
        let response = egui::Modal::new(egui::Id::unique("kalibrasi")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                egui::RichText::new("Kalibrasi skala").font(theme::strong(tokens::FONT_TITLE)),
            );
            note(ui, "Jarak sebenarnya antara dua titik yang diklik.");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.dialogs.length)
                    .desired_width(f32::INFINITY)
                    .hint_text("mis. 12 m, 250 cm"),
            );
            field.request_focus();
            apply |= ui.input(|i| i.key_pressed(Key::Enter));
            ui.checkbox(&mut all, "Terapkan ke semua halaman");
            ui.colored_label(color(palette(ui.ctx()).accent), &self.dialogs.error);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                apply |= primary(ui, "Terapkan").clicked();
                cancel = ui.button("Batal").clicked();
            });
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
        let response = egui::Modal::new(egui::Id::unique("skala")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(egui::RichText::new("Skala 1:n").font(theme::strong(tokens::FONT_TITLE)));
            note(ui, "Skala cetak yang tertulis di gambar.");
            if let Some(text) = &mut self.dialogs.ratio {
                let field = ui.add(
                    egui::TextEdit::singleline(text)
                        .desired_width(f32::INFINITY)
                        .hint_text("1:100"),
                );
                field.request_focus();
            }
            apply |= ui.input(|i| i.key_pressed(Key::Enter));
            ui.colored_label(color(palette(ui.ctx()).accent), &self.dialogs.error);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                apply |= primary(ui, "Terapkan").clicked();
                cancel = ui.button("Batal").clicked();
            });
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

    fn properties_dialog(&mut self, ctx: &egui::Context) {
        let Some(form) = &mut self.dialogs.properties else {
            return;
        };
        let error = self.dialogs.error.clone();
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("properti")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(egui::RichText::new("Properti item").font(theme::strong(tokens::FONT_TITLE)));
            for (label, value) in [
                ("Nama", &mut form.name),
                ("Tinggi (m)", &mut form.height),
                ("Tebal atau kedalaman (m)", &mut form.thickness),
                ("Sisa (%)", &mut form.waste),
                ("Pengali", &mut form.multiplier),
            ] {
                note(ui, label);
                let field = ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY));
                field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
            }
            apply |= ui.input(|i| i.key_pressed(Key::Enter));
            ui.colored_label(color(palette(ui.ctx()).accent), error);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                apply |= primary(ui, "Simpan perubahan").clicked();
                cancel = ui.button("Batal").clicked();
            });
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
                parse_field(&form.height)?,
                parse_field(&form.thickness)?,
                parse_field(&form.waste)?,
                parse_field(&form.multiplier)?,
            ))
        })();
        match parsed {
            Ok((id, name, height, thickness, waste, multiplier)) => {
                if let Some(project) = &mut self.project {
                    project.takeoff.update_item(id, |i| {
                        i.name = name;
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

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        if !self.dialogs.unsaved {
            return;
        }
        let (mut save, mut discard, mut cancel) = (false, false, false);
        let response = egui::Modal::new(egui::Id::unique("belum-disimpan")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                egui::RichText::new("Simpan perubahan?").font(theme::strong(tokens::FONT_TITLE)),
            );
            ui.label("Takeoff berubah dan belum disimpan ke berkas .pkp.");
            ui.add_space(tokens::SPACE_3);
            ui.horizontal(|ui| {
                discard = ui.button("Jangan simpan").clicked();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    save = primary(ui, "Simpan").clicked();
                    cancel = ui.button("Batal").clicked();
                });
            });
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
            if self.save(false) {
                self.proceed(ctx);
            } else {
                self.pending = None;
            }
        }
    }
}
