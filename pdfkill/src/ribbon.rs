//! Ribbon mode Engineering: penuh, atau diciutkan menjadi tombol kelompok yang membuka
//! flyout, ditambah akses cepat (di bar judul atau di bawah ribbon).
//! Desain: `PDFKill-Rust-UI-ribbon.figcraft`, halaman "5 Ribbon".

use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::dock::{self, Action};
use crate::icons::{self, Icon};
use crate::measure::Tool;
use crate::progress::MarkTool;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, PanelTab, Viewer};

const TABS_HEIGHT: f32 = 30.0;
const BODY_HEIGHT: f32 = 94.0;
const COMPACT_HEIGHT: f32 = 36.0;
const QUICK_HEIGHT: f32 = 34.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Home,
    Takeoff,
    Progress,
    Auto,
    Markup,
    Report,
    View,
}

const TABS: [(Tab, &str); 7] = [
    (Tab::Home, "Beranda"),
    (Tab::Takeoff, "Takeoff"),
    (Tab::Progress, "Progres"),
    (Tab::Auto, "Otomatis"),
    (Tab::Markup, "Markup"),
    (Tab::Report, "Laporan"),
    (Tab::View, "Tampilan"),
];

/// Apa yang dilakukan sebuah tombol.
#[derive(Clone, Copy, PartialEq)]
pub enum Act {
    Do(Action),
    /// Daftar "Sampai tanggal".
    Until,
    /// Warna, label, persen, dan legenda.
    Display,
    /// Belum diporting.
    Soon,
}

#[derive(Clone, Copy)]
pub struct Item {
    pub icon: Icon,
    pub label: &'static str,
    pub act: Act,
}

pub struct Group {
    pub title: &'static str,
    pub icon: Icon,
    /// Tombol besar di depan.
    pub big: Vec<Item>,
    /// Sisanya kecil, tiga per kolom.
    pub small: Vec<Item>,
}

impl Group {
    fn items(&self) -> impl Iterator<Item = &Item> {
        self.big.iter().chain(&self.small)
    }
}

fn item(icon: Icon, label: &'static str, action: Action) -> Item {
    Item {
        icon,
        label,
        act: Act::Do(action),
    }
}

fn other(icon: Icon, label: &'static str, act: Act) -> Item {
    Item { icon, label, act }
}

fn soon(icon: Icon, label: &'static str) -> Item {
    other(icon, label, Act::Soon)
}

fn group(title: &'static str, icon: Icon, big: Vec<Item>, small: Vec<Item>) -> Group {
    Group {
        title,
        icon,
        big,
        small,
    }
}

fn pointer_group() -> Group {
    group(
        "Pilih",
        Icon::Select,
        vec![
            item(Icon::Select, "Pilih", Action::Select),
            item(Icon::Hand, "Geser", Action::Hand),
        ],
        Vec::new(),
    )
}

/// Kelompok dock yang belum punya desain ribbon sendiri: semua alatnya kecil.
fn from_dock(title: &'static str) -> Vec<Group> {
    dock::groups(Mode::Engineering)
        .iter()
        .filter(|g| g.label == title)
        .map(|g| {
            let small = g
                .tools
                .iter()
                .map(|t| other(t.icon, t.label, t.action.map_or(Act::Soon, Act::Do)))
                .collect();
            group(g.label, g.icon, Vec::new(), small)
        })
        .collect()
}

pub fn groups(tab: Tab) -> Vec<Group> {
    use MarkTool::{Arc, Area, Circle, Free, Line, Point, Rect};
    match tab {
        Tab::Takeoff => vec![
            pointer_group(),
            group(
                "Skala",
                Icon::Scale,
                vec![item(Icon::Scale, "Kalibrasi", Action::Calibrate)],
                vec![
                    item(Icon::Ratio, "Skala 1:n", Action::Ratio),
                    soon(Icon::Verify, "Verifikasi"),
                ],
            ),
            group(
                "Ukur",
                Icon::Ruler,
                vec![
                    item(Icon::Linear, "Garis", Action::Linear),
                    item(Icon::Area, "Luas", Action::Area),
                    item(Icon::Count, "Hitung", Action::Count),
                ],
                vec![
                    item(Icon::Segment, "Ruas", Action::Segment),
                    item(Icon::Circle, "Lingkaran", Action::Circle),
                    item(Icon::Arc, "Busur", Action::Arc),
                    item(Icon::Deduct, "Deduct", Action::Deduct),
                    soon(Icon::Assembly, "Assembly"),
                    soon(Icon::Library, "Pustaka"),
                ],
            ),
            group(
                "Dimensi",
                Icon::Dimension,
                vec![item(Icon::Dimension, "Dimensi", Action::Dimension)],
                vec![
                    item(Icon::Radius, "Jari-jari", Action::Radius),
                    item(Icon::Diameter, "Diameter", Action::Diameter),
                    item(Icon::Angle, "Sudut", Action::Angle),
                ],
            ),
            group(
                "Hasil",
                Icon::Excel,
                vec![
                    item(Icon::Excel, "Ekspor Excel", Action::ExcelTakeoff),
                    item(Icon::CopyTable, "Salin tabel", Action::CopyTable),
                ],
                Vec::new(),
            ),
        ],
        Tab::Progress => vec![
            pointer_group(),
            group(
                "Tandai",
                Icon::Count,
                vec![
                    item(Icon::Count, "Titik", Action::Mark(Point)),
                    item(Icon::Line, "Garis", Action::Mark(Line)),
                    item(Icon::Area, "Area", Action::Mark(Area)),
                ],
                vec![
                    item(Icon::Arc, "Lengkung", Action::Mark(Arc)),
                    item(Icon::Pen, "Bebas", Action::Mark(Free)),
                    item(Icon::Rectangle, "Persegi", Action::Mark(Rect)),
                    item(Icon::Circle, "Lingkaran", Action::Mark(Circle)),
                    soon(Icon::Crosshair, "Area otomatis"),
                ],
            ),
            group(
                "Tanggal",
                Icon::CalendarEdit,
                vec![
                    item(Icon::CalendarEdit, "Beri tanggal", Action::GiveDate),
                    item(Icon::Calendar, "Tahap aktif", Action::ActiveStage),
                ],
                vec![
                    item(Icon::Gear, "Atur lembar", Action::SheetSetup),
                    other(Icon::CalendarFilter, "Sampai tanggal", Act::Until),
                    soon(Icon::SplitTag, "Pecah dua sisi"),
                ],
            ),
            group(
                "Tampilan",
                Icon::Eye,
                vec![other(Icon::Eye, "Legenda dan warna", Act::Display)],
                Vec::new(),
            ),
            group(
                "Hasil",
                Icon::Excel,
                vec![
                    item(Icon::Excel, "Rekap Excel", Action::ExcelProgress),
                    item(Icon::PdfMarkup, "Ekspor PDF", Action::ExportPdf),
                ],
                Vec::new(),
            ),
        ],
        Tab::Home => std::iter::once(pointer_group())
            .chain(from_dock("Siapkan"))
            .collect(),
        Tab::Auto => from_dock("Otomatis"),
        Tab::Markup => from_dock("Markup"),
        Tab::Report => from_dock("Laporan"),
        Tab::View => from_dock("Tampilan"),
    }
}

fn shortcut(action: Action) -> &'static str {
    use MarkTool::{Arc, Area, Circle, Free, Line, Point, Rect};
    match action {
        Action::Select => "V",
        Action::Calibrate => "S",
        Action::Count | Action::Mark(Point) => "C",
        Action::Linear | Action::Mark(Line) => "L",
        Action::Area | Action::Mark(Area) => "A",
        Action::Segment => "G",
        Action::Circle | Action::Mark(Circle) => "O",
        Action::Arc | Action::Mark(Arc) => "B",
        Action::Dimension => "M",
        Action::Radius => "J",
        Action::Diameter => "I",
        Action::Angle => "N",
        Action::Deduct => "D",
        Action::Mark(Free) => "F",
        Action::Mark(Rect) => "R",
        _ => "",
    }
}

/// Pilihan yang diingat di komputer ini.
#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub collapsed: bool,
    pub quick_below: bool,
    /// Nama warna aksen; kosong = bawaan.
    pub accent: String,
    /// Alat di akses cepat, sebagai "Tab/Label". Bawaan kosong.
    pub favorites: Vec<String>,
}

#[derive(Default)]
pub struct Ribbon {
    /// Tab selain Takeoff dan Progres; dua itu mengikuti panel kanan.
    pub other: Option<Tab>,
    pub open: Option<usize>,
    pub pinned: bool,
    pub settings: Settings,
    file: Option<PathBuf>,
}

impl Ribbon {
    pub fn load() -> Self {
        // Tes tidak boleh menyentuh pengaturan pengguna.
        let file = (!cfg!(test))
            .then(|| std::env::var_os("LOCALAPPDATA"))
            .flatten()
            .map(|base| {
                PathBuf::from(base)
                    .join("PDFKill-Rust")
                    .join("pengaturan.json")
            });
        let settings = file
            .as_deref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            settings,
            file,
            ..Self::default()
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.settings) {
            // Pengaturan hilang bukan masalah besar; tidak perlu mengganggu pengguna.
            let _ = std::fs::write(file, text);
        }
    }

    pub fn set_accent(&mut self, name: &str) {
        self.settings.accent = name.to_owned();
        self.save();
    }

    pub fn toggle_collapsed(&mut self) {
        self.settings.collapsed = !self.settings.collapsed;
        self.open = None;
        self.save();
    }

    fn toggle_favorite(&mut self, key: &str) {
        let list = &mut self.settings.favorites;
        match list.iter().position(|k| k == key) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(key.to_owned()),
        }
        self.save();
    }
}

fn tab_name(tab: Tab) -> &'static str {
    TABS.iter().find(|t| t.0 == tab).map_or("", |t| t.1)
}

fn favorite_key(tab: Tab, item: &Item) -> String {
    format!("{}/{}", tab_name(tab), item.label)
}

fn find_favorite(key: &str) -> Option<Item> {
    let (tab, label) = key.split_once('/')?;
    let tab = TABS.iter().find(|t| t.1 == tab)?.0;
    groups(tab)
        .iter()
        .flat_map(Group::items)
        .find(|i| i.label == label)
        .copied()
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), theme::body(size), Color32::BLACK)
        .size()
        .x
}

/// Latar tombol dan warna isinya.
fn surface(ui: &Ui, rect: Rect, response: &Response, active: bool, enabled: bool) -> Color32 {
    let t = palette(ui.ctx());
    if active {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_SM, color(t.accent_soft));
        return color(t.accent);
    }
    if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_SM, color(t.hover));
    }
    if enabled {
        color(t.text)
    } else {
        color(t.text_2).gamma_multiply(0.6)
    }
}

fn icon_at(ui: &Ui, icon: Icon, center: egui::Pos2, size: f32, tint: Color32) {
    icons::paint(
        ui,
        icon,
        Rect::from_center_size(center, Vec2::splat(size)),
        size,
        tint,
    );
}

fn sense(enabled: bool) -> Sense {
    if enabled {
        Sense::click()
    } else {
        Sense::hover()
    }
}

/// Tombol berikon kiri dan tulisan kanan.
fn row_button(
    ui: &mut Ui,
    rect: Rect,
    item: &Item,
    name: &str,
    active: bool,
    enabled: bool,
) -> Response {
    let id = ui
        .scope_id()
        .with((name, rect.min.x as i32, rect.min.y as i32));
    let response = ui.interact(rect, id, sense(enabled));
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name.to_owned()));
    let tint = surface(ui, rect, &response, active, enabled);
    icon_at(
        ui,
        item.icon,
        pos2(rect.min.x + 13.0, rect.center().y),
        16.0,
        tint,
    );
    ui.painter().text(
        pos2(rect.min.x + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        item.label,
        theme::body(11.5),
        tint,
    );
    response
}

fn big_button(ui: &mut Ui, rect: Rect, item: &Item, active: bool, enabled: bool) -> Response {
    let id = ui.scope_id().with(("besar", item.label));
    let response = ui.interact(rect, id, sense(enabled));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, item.label));
    let tint = surface(ui, rect, &response, active, enabled);
    icon_at(
        ui,
        item.icon,
        pos2(rect.center().x, rect.min.y + 18.0),
        24.0,
        tint,
    );
    let mut job = egui::text::LayoutJob::simple(
        item.label.to_owned(),
        theme::body(11.5),
        tint,
        rect.width() - 2.0,
    );
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(rect.center().x, rect.min.y + 35.0), galley, tint);
    response
}

impl Viewer {
    pub(crate) fn ribbon_shown(&self) -> bool {
        self.mode == Mode::Engineering && self.project.is_some() && !self.sizes.is_empty()
    }

    pub(crate) fn ribbon_tab(&self) -> Tab {
        self.ribbon.other.unwrap_or(match self.tab {
            PanelTab::Takeoff => Tab::Takeoff,
            PanelTab::Progress => Tab::Progress,
        })
    }

    pub(crate) fn ribbon_height(&self) -> f32 {
        let body = if self.ribbon.settings.collapsed {
            COMPACT_HEIGHT
        } else {
            BODY_HEIGHT
        };
        let quick = if self.ribbon.settings.quick_below {
            QUICK_HEIGHT
        } else {
            0.0
        };
        TABS_HEIGHT + body + quick
    }

    fn select_ribbon_tab(&mut self, tab: Tab) {
        self.ribbon.open = None;
        match tab {
            Tab::Takeoff => self.show_tab(PanelTab::Takeoff),
            Tab::Progress => self.show_tab(PanelTab::Progress),
            _ => {}
        }
        self.ribbon.other = (!matches!(tab, Tab::Takeoff | Tab::Progress)).then_some(tab);
    }

    fn item_active(&self, item: &Item) -> bool {
        match item.act {
            Act::Do(Action::ActiveStage) => self.marks.active.is_some(),
            Act::Do(action) => self.is_active(Some(action)),
            Act::Until => self.marks.until.is_some(),
            Act::Display | Act::Soon => false,
        }
    }

    /// Jalankan tombol; tombol berdaftar membuka daftarnya di dekat tombol.
    /// `true` bila sebuah perintah dijalankan.
    fn item_response(&mut self, response: &Response, item: &Item) -> bool {
        match item.act {
            Act::Do(action) => {
                if response.clicked() {
                    self.run(&response.ctx, action);
                    return true;
                }
            }
            Act::Until => {
                egui::Popup::menu(response).show(|ui| self.until_menu(ui));
            }
            Act::Display => {
                egui::Popup::menu(response)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| self.view_menu(ui));
            }
            Act::Soon => {
                response
                    .clone()
                    .on_hover_text("Belum tersedia di versi Rust");
            }
        }
        false
    }

    /// Klik kanan: tambah atau buang dari akses cepat.
    fn favorite_menu(&mut self, response: &Response, tab: Tab, item: &Item) {
        if !matches!(item.act, Act::Do(_)) {
            return;
        }
        let key = favorite_key(tab, item);
        let known = self.ribbon.settings.favorites.contains(&key);
        response.context_menu(|ui| {
            let text = if known {
                "Hapus dari akses cepat"
            } else {
                "Tambahkan ke akses cepat"
            };
            if ui.button(text).clicked() {
                self.ribbon.toggle_favorite(&key);
                ui.close();
            }
        });
    }

    pub(crate) fn ribbon_panel(&mut self, ui: &mut Ui) {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F1)) {
            self.ribbon.toggle_collapsed();
        }
        let t = palette(ui.ctx());
        let area = ui.max_rect();
        self.ribbon_tabs(
            ui,
            Rect::from_min_size(area.min, vec2(area.width(), TABS_HEIGHT)),
        );
        let collapsed = self.ribbon.settings.collapsed;
        let height = if collapsed {
            COMPACT_HEIGHT
        } else {
            BODY_HEIGHT
        };
        let body = Rect::from_min_size(
            area.min + vec2(0.0, TABS_HEIGHT),
            vec2(area.width(), height),
        );
        if collapsed {
            self.compact_row(ui, body);
        } else {
            self.full_body(ui, body);
        }
        if self.ribbon.settings.quick_below {
            let row = Rect::from_min_size(
                pos2(area.left(), body.bottom()),
                vec2(area.width(), QUICK_HEIGHT),
            );
            ui.painter()
                .hline(row.x_range(), row.top(), Stroke::new(1.0, color(t.line)));
            ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(tokens::SPACE_3);
                    self.quick_access(ui, true);
                });
            });
        }
        ui.painter().hline(
            area.x_range(),
            area.bottom() - 0.5,
            Stroke::new(1.0, color(t.line)),
        );
    }

    fn ribbon_tabs(&mut self, ui: &mut Ui, area: Rect) {
        let t = palette(ui.ctx());
        let current = self.ribbon_tab();
        let mut x = area.left() + tokens::SPACE_3;
        let (mut chosen, mut toggle) = (None, false);
        for (tab, name) in TABS {
            let width = text_width(ui, name, 12.5) + 18.0;
            let rect = Rect::from_min_size(pos2(x, area.top()), vec2(width, area.height()));
            let response = ui.interact(
                rect,
                ui.scope_id().with(("tab-ribbon", name)),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, tab == current, name)
            });
            let selected = tab == current;
            if response.hovered() && !selected {
                ui.painter()
                    .rect_filled(rect.shrink(3.0), tokens::RADIUS_SM, color(t.hover));
            }
            let font = if selected {
                theme::strong(12.5)
            } else {
                theme::body(12.5)
            };
            let tint = if selected {
                color(t.accent)
            } else {
                color(t.text)
            };
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, name, font, tint);
            if selected {
                let line = Rect::from_min_max(
                    pos2(rect.left() + 4.0, rect.bottom() - 3.0),
                    pos2(rect.right() - 4.0, rect.bottom()),
                );
                ui.painter().rect_filled(line, 1.0, color(t.accent));
            }
            // Klik ganda menciutkan, seperti Office.
            if response.double_clicked() {
                toggle = true;
            } else if response.clicked() {
                chosen = Some(tab);
            }
            x += width + 6.0;
        }
        let side = Rect::from_center_size(
            pos2(area.right() - 24.0, area.center().y),
            Vec2::splat(24.0),
        );
        let hint = if self.ribbon.settings.collapsed {
            "Bentangkan ribbon"
        } else {
            "Ciutkan ribbon"
        };
        let response = ui.interact(side, ui.scope_id().with("ciutkan"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
        let tint = surface(ui, side, &response, false, true);
        // Panah ke atas saat terbentang, ke bawah saat ringkas.
        let angle = if self.ribbon.settings.collapsed {
            0.0
        } else {
            std::f32::consts::PI
        };
        icons::paint_rotated(ui, Icon::Chevron, side, 14.0, tint, angle);
        toggle |= response
            .on_hover_text(format!("{hint} (Ctrl+F1)"))
            .clicked();
        if let Some(tab) = chosen {
            self.select_ribbon_tab(tab);
        }
        if toggle {
            self.ribbon.toggle_collapsed();
        }
    }

    fn full_body(&mut self, ui: &mut Ui, area: Rect) {
        let t = palette(ui.ctx());
        let tab = self.ribbon_tab();
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area));
        // Jendela sempit: ribbon digulir mendatar.
        egui::ScrollArea::horizontal()
            .id_salt("ribbon-penuh")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut inner, |ui| {
                let origin = ui.cursor().min;
                let mut x = origin.x + 4.0;
                for group in groups(tab) {
                    let start = x;
                    x += 6.0;
                    for item in &group.big {
                        let rect = Rect::from_min_size(pos2(x, origin.y + 4.0), vec2(62.0, 68.0));
                        let enabled = item.act != Act::Soon;
                        let active = self.item_active(item);
                        let response = big_button(ui, rect, item, active, enabled);
                        self.favorite_menu(&response, tab, item);
                        self.item_response(&response, item);
                        x += 64.0;
                    }
                    for column in group.small.chunks(3) {
                        let width = column
                            .iter()
                            .map(|i| text_width(ui, i.label, 11.5))
                            .fold(40.0, f32::max)
                            + 36.0;
                        for (row, item) in column.iter().enumerate() {
                            let rect = Rect::from_min_size(
                                pos2(x, origin.y + 4.0 + row as f32 * 23.0),
                                vec2(width, 22.0),
                            );
                            let enabled = item.act != Act::Soon;
                            let active = self.item_active(item);
                            let response = row_button(ui, rect, item, item.label, active, enabled);
                            self.favorite_menu(&response, tab, item);
                            self.item_response(&response, item);
                        }
                        x += width + 4.0;
                    }
                    x += 4.0;
                    ui.painter().text(
                        pos2((start + x) / 2.0, origin.y + 83.0),
                        Align2::CENTER_CENTER,
                        group.title,
                        theme::body(10.5),
                        color(t.text_2),
                    );
                    ui.painter().vline(
                        x,
                        origin.y + 8.0..=origin.y + 86.0,
                        Stroke::new(1.0, color(t.line)),
                    );
                    x += 2.0;
                }
                ui.allocate_space(vec2(x - origin.x, BODY_HEIGHT - 2.0));
            });
    }

    fn compact_row(&mut self, ui: &mut Ui, area: Rect) {
        let t = palette(ui.ctx());
        let tab = self.ribbon_tab();
        ui.painter()
            .hline(area.x_range(), area.top(), Stroke::new(1.0, color(t.line)));
        let list = groups(tab);
        let mut x = area.left() + tokens::SPACE_3;
        let mut anchors = Vec::new();
        for (index, group) in list.iter().enumerate() {
            let width = text_width(ui, group.title, 12.5) + 56.0;
            let rect = Rect::from_min_size(pos2(x, area.top() + 4.0), vec2(width, 28.0));
            let name = format!("Kelompok {}", group.title);
            let response = ui.interact(
                rect,
                ui.scope_id().with(("kelompok", index)),
                Sense::click(),
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
            let opened = self.ribbon.open == Some(index);
            let tint = surface(ui, rect, &response, opened, true);
            icon_at(
                ui,
                group.icon,
                pos2(rect.left() + 15.0, rect.center().y),
                16.0,
                tint,
            );
            ui.painter().text(
                pos2(rect.left() + 28.0, rect.center().y),
                Align2::LEFT_CENTER,
                group.title,
                theme::body(12.5),
                tint,
            );
            icon_at(
                ui,
                Icon::Chevron,
                pos2(rect.right() - 13.0, rect.center().y),
                12.0,
                tint,
            );
            if response.clicked() {
                self.ribbon.open = (!opened).then_some(index);
            }
            anchors.push(rect);
            x += width + 6.0;
        }
        // Alat aktif ditulis agar tidak terlupa.
        let tool = self.drawing.tool;
        let key = list
            .iter()
            .flat_map(Group::items)
            .find(|i| self.item_active(i) && matches!(i.act, Act::Do(a) if a != Action::Deduct))
            .map_or("", |i| match i.act {
                Act::Do(action) => shortcut(action),
                _ => "",
            });
        let active = if key.is_empty() {
            format!("Aktif: {}", tool.label())
        } else {
            format!("Aktif: {} ({key})", tool.label())
        };
        ui.painter().text(
            pos2(area.right() - tokens::SPACE_4, area.center().y),
            Align2::RIGHT_CENTER,
            active,
            theme::body(12.0),
            color(t.text_2),
        );
        if let Some(index) = self.ribbon.open
            && let Some(group) = list.get(index)
            && let Some(anchor) = anchors.get(index)
        {
            self.flyout_list(ui.ctx(), tab, group, *anchor);
        }
    }

    fn flyout_list(&mut self, ctx: &egui::Context, tab: Tab, group: &Group, anchor: Rect) {
        let t = palette(ctx);
        let menu = egui::Area::new(egui::Id::unique("flyout-ribbon"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor.left_bottom() + vec2(0.0, 6.0))
            .constrain(true)
            .show(ctx, |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.set_width(230.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(group.title).font(theme::strong(tokens::FONT_BODY)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let hint = if self.ribbon.pinned {
                                "Lepas sematan"
                            } else {
                                "Sematkan"
                            };
                            let pinned = self.ribbon.pinned;
                            if icons::sized_button(ui, 24.0, Icon::Pin, hint, pinned, true)
                                .clicked()
                            {
                                self.ribbon.pinned = !pinned;
                            }
                        });
                    });
                    let mut ran = false;
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for item in group.items() {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(230.0, 30.0), Sense::hover());
                                let enabled = item.act != Act::Soon;
                                let active = self.item_active(item);
                                let response =
                                    row_button(ui, rect, item, item.label, active, enabled);
                                if let Act::Do(action) = item.act {
                                    ui.painter().text(
                                        pos2(rect.right() - 8.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        shortcut(action),
                                        theme::body(11.0),
                                        color(t.text_2),
                                    );
                                }
                                self.favorite_menu(&response, tab, item);
                                ran |= self.item_response(&response, item);
                            }
                        });
                    if ran && !self.ribbon.pinned {
                        self.ribbon.open = None;
                    }
                });
            })
            .response
            .rect;
        // Klik di luar menutup, kecuali disematkan atau sedang membuka daftar lanjutan.
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !menu.contains(p) && !anchor.contains(p))
        });
        if outside && !self.ribbon.pinned && !egui::Popup::is_any_open(ctx) {
            self.ribbon.open = None;
        }
    }

    /// Simpan, Urungkan, Ulangi, alat pilihan pengguna, dan panah pengaturnya.
    /// `labelled` untuk baris di bawah ribbon.
    pub(crate) fn quick_access(&mut self, ui: &mut Ui, labelled: bool) {
        let project = self.project.as_ref();
        let undo = project.is_some_and(|p| p.can_undo()) || !self.drawing.points.is_empty();
        let redo = project.is_some_and(|p| p.can_redo());
        let can = project.is_some();
        let mut entries = vec![
            (Icon::Save, "Simpan".to_owned(), None, can),
            (Icon::Undo, "Urungkan".to_owned(), None, undo),
            (Icon::Redo, "Ulangi".to_owned(), None, redo),
        ];
        for key in &self.ribbon.settings.favorites {
            if let Some(item) = find_favorite(key) {
                let enabled = item.act != Act::Soon;
                entries.push((item.icon, item.label.to_owned(), Some(item), enabled));
            }
        }
        // Di bar judul susunannya dari kanan ke kiri.
        let order: Vec<usize> = if labelled {
            (0..entries.len()).collect()
        } else {
            self.quick_menu(ui);
            (0..entries.len()).rev().collect()
        };
        for i in order {
            let (icon, label, favorite, enabled) = &entries[i];
            let name = if favorite.is_some() {
                format!("Cepat: {label}")
            } else {
                label.clone()
            };
            let active = favorite.is_some_and(|f| self.item_active(&f));
            let width = if labelled {
                text_width(ui, label, 12.0) + 36.0
            } else {
                28.0
            };
            let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
            let response = ui.interact(rect, ui.scope_id().with(("cepat", i)), sense(*enabled));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, *enabled, name.clone())
            });
            let tint = surface(ui, rect, &response, active, *enabled);
            if labelled {
                icon_at(
                    ui,
                    *icon,
                    pos2(rect.left() + 14.0, rect.center().y),
                    16.0,
                    tint,
                );
                ui.painter().text(
                    pos2(rect.left() + 28.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    theme::body(12.0),
                    tint,
                );
            } else {
                icon_at(ui, *icon, rect.center(), 17.0, tint);
            }
            match favorite {
                Some(item) => {
                    let item = *item;
                    self.item_response(&response, &item);
                }
                None if response.clicked() => match i {
                    0 => {
                        self.save(false);
                    }
                    1 => self.undo(),
                    _ => self.redo(),
                },
                None => {}
            }
            if !labelled {
                response.on_hover_text(label);
            }
        }
        if labelled {
            self.quick_menu(ui);
        }
    }

    fn quick_menu(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Sesuaikan akses cepat")
        });
        let tint = surface(ui, rect, &response, false, true);
        icon_at(ui, Icon::Chevron, rect.center(), 13.0, tint);
        egui::Popup::menu(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(240.0);
                ui.label(
                    egui::RichText::new("Sesuaikan akses cepat")
                        .font(theme::strong(tokens::FONT_BODY)),
                );
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        // Alat tab yang sedang dibuka lebih dulu.
                        let order = if self.ribbon_tab() == Tab::Progress {
                            [Tab::Progress, Tab::Takeoff]
                        } else {
                            [Tab::Takeoff, Tab::Progress]
                        };
                        for tab in order {
                            ui.label(
                                egui::RichText::new(tab_name(tab))
                                    .color(color(palette(ui.ctx()).text_2)),
                            );
                            for group in groups(tab) {
                                // Pilih dan Geser tidak perlu dijadikan favorit.
                                if group.title == "Pilih" {
                                    continue;
                                }
                                for item in group.items() {
                                    if !matches!(item.act, Act::Do(_)) {
                                        continue;
                                    }
                                    let key = favorite_key(tab, item);
                                    let mut on = self.ribbon.settings.favorites.contains(&key);
                                    if ui.checkbox(&mut on, item.label).changed() {
                                        self.ribbon.toggle_favorite(&key);
                                    }
                                }
                            }
                        }
                    });
                ui.separator();
                let mut below = self.ribbon.settings.quick_below;
                if ui
                    .checkbox(&mut below, "Tampilkan di bawah ribbon")
                    .changed()
                {
                    self.ribbon.settings.quick_below = below;
                    self.ribbon.save();
                }
                ui.label(
                    egui::RichText::new("Atau klik kanan alat di ribbon.")
                        .color(color(palette(ui.ctx()).text_2))
                        .size(tokens::FONT_CAPTION),
                );
            });
    }

    /// "Tahap aktif" tampil sebagai pil di bawah ribbon.
    pub(crate) fn active_pill(&mut self, ui: &mut Ui, canvas: Rect) {
        if !self.ribbon_shown() || self.tab != PanelTab::Progress || self.marks.active.is_none() {
            self.marks.strip = Rect::NOTHING;
            return;
        }
        let middle = self.focus_point(canvas).x;
        let pill = egui::Area::new(egui::Id::unique("pil-tahap-aktif"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(middle, canvas.top() + tokens::SPACE_3))
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| self.active_band(ui));
            });
        self.marks.strip = pill.response.rect;
    }

    /// Dipakai tombol ribbon yang bergantung pada pilihan.
    pub(crate) fn ask_date(&mut self) {
        self.show_tab(PanelTab::Progress);
        self.right_panel = true;
        if self.marks.selected.is_empty() {
            self.toast(
                "Pilih elemen dulu, lalu isi tanggal di kaki panel".into(),
                false,
            );
        } else {
            self.marks.focus_date = true;
        }
    }

    pub(crate) fn copy_takeoff_table(&mut self, ctx: &egui::Context) {
        let has_items = self
            .project
            .as_ref()
            .is_some_and(|p| !p.takeoff.data.items.is_empty());
        if has_items {
            ctx.copy_text(self.table());
            self.toast("Tabel disalin".into(), false);
        } else {
            self.toast("Belum ada item takeoff".into(), false);
        }
    }

    pub(crate) fn mark_tool_selected(&self) -> bool {
        matches!(self.drawing.tool, Tool::Mark(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_start_empty_and_keys_resolve() {
        assert!(Settings::default().favorites.is_empty());
        for (tab, _) in TABS {
            for group in groups(tab) {
                for item in group.items() {
                    let found = find_favorite(&favorite_key(tab, item)).expect(item.label);
                    assert_eq!(found.label, item.label);
                }
            }
        }
        assert!(find_favorite("Takeoff/Tidak ada").is_none());
    }

    #[test]
    fn labels_are_unique_inside_a_tab() {
        for (tab, name) in TABS {
            let mut seen = std::collections::BTreeSet::new();
            for group in groups(tab) {
                for item in group.items() {
                    // Dua alat cermin di dock berbeda labelnya; tidak boleh ada yang kembar.
                    assert!(seen.insert(item.label), "{name}: {}", item.label);
                }
            }
        }
    }
}
