//! Kerangka jendela sesuai desain: bar judul, menu logo, layar awal, pil bawah, kotak cari.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, Sense, Stroke,
    Ui, Vec2, pos2, vec2,
};

use crate::app_extra::{self, AppForm};
use crate::dialog;
use crate::icons::{self, Icon};
use crate::measure::Tool;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, Viewer};

const MENU_WIDTH: f32 = 240.0;
/// Sama dengan aplikasi lama.
const ZOOM_STEP: f64 = 1.2;

pub(crate) fn floating(ui: &Ui) -> Frame {
    let t = palette(ui.ctx());
    Frame::new()
        .fill(color(t.surface))
        .stroke(Stroke::new(1.0, color(t.line)))
        .corner_radius(CornerRadius::same(tokens::RADIUS_PILL as u8))
        .shadow(theme::shadow())
        .inner_margin(Margin::symmetric(8, 4))
}

/// Baris menu: ikon, nama, pintasan. Mengembalikan `true` bila diklik.
fn menu_row(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    shortcut: &str,
    selected: bool,
    enabled: bool,
) -> bool {
    let t = palette(ui.ctx());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(MENU_WIDTH, 32.0), sense);
    let fill = if selected {
        color(t.accent_soft)
    } else if enabled && response.hovered() {
        color(t.hover)
    } else {
        Color32::TRANSPARENT
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    ui.painter().rect_filled(rect, tokens::RADIUS_CONTROL, fill);
    let fade = if enabled { 1.0 } else { 0.45 };
    let text = color(t.text).gamma_multiply(fade);
    let at = Rect::from_min_size(rect.min + vec2(10.0, 6.0), Vec2::splat(20.0));
    icons::paint(ui, icon, at, 18.0, text);
    ui.painter().text(
        pos2(rect.min.x + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::body(tokens::FONT_BODY),
        text,
    );
    ui.painter().text(
        pos2(rect.max.x - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        shortcut,
        theme::body(tokens::FONT_CAPTION),
        color(t.text_2).gamma_multiply(fade),
    );
    if !enabled {
        response.on_hover_text("Belum tersedia di versi Rust");
        return false;
    }
    response.clicked()
}

/// Garis tipis 20 px di bilah judul yang memisahkan kelompok tombol.
fn title_divider(ui: &mut Ui) {
    let t = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color(t.line));
}

fn toggle_maximize(ctx: &egui::Context) {
    let on = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!on));
}

/// Minimalkan, maksimalkan, tutup: 46 x 44 di pojok kanan; tutup merah saat disorot.
fn window_buttons(ui: &mut Ui) {
    let t = palette(ui.ctx());
    let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    for (i, name) in ["Tutup jendela", "Maksimalkan jendela", "Minimalkan jendela"]
        .into_iter()
        .enumerate()
    {
        let (rect, r) = ui.allocate_exact_size(vec2(46.0, tokens::TITLEBAR), Sense::click());
        let close = i == 0;
        let danger = color(t.danger);
        let (bg, fg) = match (r.hovered(), close) {
            (true, true) => (danger, Color32::WHITE),
            (true, false) => (color(t.hover), color(t.text)),
            _ => (Color32::TRANSPARENT, color(t.text)),
        };
        ui.painter().rect_filled(rect, 0.0, bg);
        let c = rect.center();
        let st = Stroke::new(1.2, fg);
        let p = ui.painter();
        match i {
            0 => {
                p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], st);
                p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], st);
            }
            1 if maximized => {
                p.rect_stroke(
                    Rect::from_center_size(c + vec2(-1.0, 1.0), Vec2::splat(8.0)),
                    0.0,
                    st,
                    egui::StrokeKind::Inside,
                );
                p.line_segment([c + vec2(-2.0, -5.0), c + vec2(5.0, -5.0)], st);
                p.line_segment([c + vec2(5.0, -5.0), c + vec2(5.0, 2.0)], st);
            }
            1 => {
                p.rect_stroke(
                    Rect::from_center_size(c, Vec2::splat(10.0)),
                    0.0,
                    st,
                    egui::StrokeKind::Inside,
                );
            }
            _ => {
                p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], st);
            }
        }
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if r.clicked() {
            let cmd = match i {
                0 => egui::ViewportCommand::Close,
                1 => egui::ViewportCommand::Maximized(!maximized),
                _ => egui::ViewportCommand::Minimized(true),
            };
            ui.ctx().send_viewport_cmd(cmd);
        }
    }
}

/// Tanpa bingkai Windows, tepi jendela harus bisa ditarik sendiri (lebar 5 px).
pub(crate) fn resize_edges(ctx: &egui::Context) {
    use egui::{ResizeDirection as D, ViewportCommand::BeginResize};
    let (maximized, full) =
        ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport_rect()));
    let Some(m) = ctx.pointer_latest_pos() else {
        return;
    };
    if maximized || !full.contains(m) {
        return;
    }
    const E: f32 = 5.0;
    let (l, r, t, b) = (
        m.x - full.left() < E,
        full.right() - m.x < E,
        m.y - full.top() < E,
        full.bottom() - m.y < E,
    );
    let (dir, cursor) = match (l, r, t, b) {
        (true, _, true, _) => (D::NorthWest, egui::CursorIcon::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, egui::CursorIcon::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, egui::CursorIcon::ResizeNeSw),
        (_, true, _, true) => (D::SouthEast, egui::CursorIcon::ResizeNwSe),
        (true, ..) => (D::West, egui::CursorIcon::ResizeHorizontal),
        (_, true, ..) => (D::East, egui::CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (D::North, egui::CursorIcon::ResizeVertical),
        (_, _, _, true) => (D::South, egui::CursorIcon::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(BeginResize(dir));
    }
}

impl Viewer {
    /// Lebar >= 1366: dua panel; 1100-1365: panel kiri menutup; < 1100: kedua panel menutup
    /// dan ribbon diciutkan. Hanya bertindak saat golongan berganti, agar pilihan pengguna
    /// sesudahnya tidak ditimpa.
    pub(crate) fn fit_to_width(&mut self, ctx: &egui::Context) {
        let width = ctx.input(|i| i.viewport_rect().width());
        let band = if width >= 1366.0 {
            2
        } else if width >= 1100.0 {
            1
        } else {
            0
        };
        if band == self.band {
            return;
        }
        if band < self.band || self.band == 255 {
            if band < 2 {
                self.sidebar.shown = false;
            }
            if band == 0 {
                self.right_panel = false;
            }
        }
        self.ribbon.narrow = band == 0;
        self.band = band;
    }

    pub(crate) fn title_bar(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        // Dibuat lebih dulu agar widget di atasnya menang; sisanya menyeret jendela.
        let drag = ui.interact(
            ui.max_rect(),
            ui.scope_id().with("seret"),
            Sense::click_and_drag(),
        );
        if drag.double_clicked() {
            toggle_maximize(ui.ctx());
        } else if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            self.logo_menu(ui);
            self.mode_pill(ui);
            ui.add_space(tokens::SPACE_2);
            self.tab_strip_ui(ui);
            if icons::button(ui, Icon::Plus, "Berkas baru di tab baru", false, true).clicked() {
                self.tab_action = Some(crate::workspace::TabAction::New);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                window_buttons(ui);
                ui.add_space(tokens::SPACE_4);
                let can = self.mode == Mode::Engineering && self.project.is_some();
                let shown = self.takeoff_shown() || self.comments_shown();
                if icons::button(
                    ui,
                    Icon::PanelRight,
                    "Panel kanan: tampilkan atau sembunyikan",
                    shown,
                    can,
                )
                .clicked()
                {
                    self.right_panel = !self.right_panel;
                    let left = !self.ribbon.settings.sidebar_closed;
                    self.ribbon.set_panels(left, self.right_panel);
                }
                let has_pages = !self.sizes.is_empty();
                let shown = self.sidebar.shown;
                if icons::button(
                    ui,
                    Icon::PanelLeft,
                    "Panel lembar: tampilkan atau sembunyikan",
                    shown,
                    has_pages,
                )
                .clicked()
                {
                    self.sidebar.shown = !shown;
                    let right = !self.ribbon.settings.panel_closed;
                    self.ribbon.set_panels(!shown, right);
                    // Panel yang baru dibuka langsung menuju halaman aktif.
                    self.sidebar.refresh();
                }
                title_divider(ui);
                if icons::button(ui, Icon::Gear, "Pengaturan (Ctrl+,)", false, true).clicked() {
                    self.open_app_form(AppForm::Settings);
                }
                let has_document = !self.sizes.is_empty();
                let open = self.find.open;
                if icons::button(ui, Icon::Search, "Cari (Ctrl+F)", open, has_document).clicked() {
                    self.open_find();
                }
                if self.ribbon_shown() && !self.ribbon.settings.quick_below {
                    ui.add_space(tokens::SPACE_4);
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        self.quick_access(ui, false);
                    });
                }
                // Selalu tampak selama aplikasi bisa disuruh dari luar.
                if let Some(server) = &self.control {
                    ui.label(
                        egui::RichText::new(format!("Kendali luar :{}", server.port))
                            .color(color(t.warning)),
                    );
                }
            });
        });
    }

    pub(crate) fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            // Tab dan flyout ribbon berbeda tiap mode; tiap mode dibuka di Beranda.
            self.ribbon.other = Some(crate::ribbon::Tab::Home);
            self.ribbon.open = None;
            // Alat ukur hanya ada di Engineering.
            self.drawing.cancel();
            self.stop_brush();
            if mode != Mode::Engineering && self.drawing.tool.places_points() {
                self.drawing.tool = Tool::Select;
            }
            // Titik ukur terikat halaman tak berputar: Engineering selalu tampil tegak.
            if mode == Mode::Engineering && self.view_turn != 0 {
                self.view_turn = 0;
                self.refresh_display();
            }
        }
    }

    /// Tiga baris ganti mode; dipakai menu logo dan pil mode.
    fn mode_rows(&mut self, ui: &mut Ui) {
        for (mode, icon, label, key) in [
            (Mode::Read, Icon::Look, "Baca", "Ctrl 1"),
            (Mode::Edit, Icon::Pen, "Edit", "Ctrl 2"),
            (Mode::Engineering, Icon::Scale, "Engineering", "Ctrl 3"),
        ] {
            if menu_row(ui, icon, label, key, self.mode == mode, true) {
                self.set_mode(mode);
            }
        }
    }

    /// Pil di samping logo: menunjukkan mode yang sedang dipakai dan membuka pilihan mode.
    fn mode_pill(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let name = match self.mode {
            Mode::Read => "Baca",
            Mode::Edit => "Edit",
            Mode::Engineering => "Engineering",
        };
        let font = theme::body(tokens::FONT_BODY);
        let galley = ui
            .painter()
            .layout_no_wrap(name.to_owned(), font.clone(), color(t.accent));
        let size = vec2(galley.size().x + 44.0, 30.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Mode {name}"))
        });
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Mode: {name}. Klik untuk ganti ke mode lain."));
        let fill = if response.hovered() {
            color(t.accent_soft).gamma_multiply(1.3)
        } else {
            color(t.accent_soft)
        };
        ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
        ui.painter().galley(
            pos2(rect.min.x + 12.0, rect.center().y - galley.size().y / 2.0),
            galley,
            color(t.accent),
        );
        let arrow =
            Rect::from_center_size(pos2(rect.max.x - 16.0, rect.center().y), Vec2::splat(14.0));
        icons::paint(ui, Icon::Chevron, arrow, 12.0, color(t.accent));
        egui::Popup::menu(&response).gap(6.0).show(|ui| {
            ui.set_width(MENU_WIDTH);
            ui.spacing_mut().item_spacing.y = 2.0;
            self.mode_rows(ui);
        });
    }

    fn logo_menu(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        ui.add_space(tokens::SPACE_2);
        let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Menu aplikasi"));
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.accent_soft));
        }
        let mark = Rect::from_center_size(rect.center(), Vec2::splat(24.0));
        ui.painter().image(
            theme::logo(ui.ctx()).id(),
            mark,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );

        egui::Popup::menu(&response).gap(6.0).show(|ui| {
            ui.set_width(MENU_WIDTH);
            ui.spacing_mut().item_spacing.y = 2.0;
            self.mode_rows(ui);
            ui.separator();
            if menu_row(ui, Icon::Open, "Buka…", "Ctrl O", false, true) {
                self.choose_file();
            }
            let can = self.project.is_some();
            if menu_row(ui, Icon::Save, "Simpan", "Ctrl S", false, can) {
                self.save(false);
            }
            if menu_row(ui, Icon::SaveAs, "Simpan sebagai…", "", false, can) {
                self.save(true);
            }
            let ready = !self.sizes.is_empty();
            if menu_row(ui, Icon::Print, "Cetak…", "Ctrl P", false, ready) {
                self.open_print();
            }
            ui.separator();
            if menu_row(ui, Icon::Search, "Palet perintah", "Ctrl K", false, true) {
                self.open_app_form(AppForm::Palette {
                    query: String::new(),
                });
            }
            if menu_row(ui, Icon::Gear, "Pengaturan", "Ctrl ,", false, true) {
                self.open_app_form(AppForm::Settings);
            }
            if menu_row(ui, Icon::Search, "Riwayat Cari simbol", "", false, ready) {
                self.open_app_form(AppForm::DetectHistory);
            }
            if menu_row(ui, Icon::Info, "Panduan singkat", "", false, true) {
                self.open_app_form(AppForm::Guide);
            }
            if menu_row(ui, Icon::Info, "Laporkan masalah", "", false, true) {
                self.open_app_form(AppForm::Report {
                    note: String::new(),
                    log: true,
                    show: false,
                });
            }
            if !crate::pdfkill_updater::managed_by_store()
                && menu_row(ui, Icon::Info, "Periksa pembaruan…", "", false, true)
            {
                crate::pdfkill_updater::start_check(ui.ctx(), true);
            }
            if menu_row(ui, Icon::Info, "Tentang", "", false, true) {
                self.about = true;
            }
        });
    }

    /// Layar saat belum ada dokumen.
    /// Layar awal menurut desain C "Mulai dari tugas": pertanyaan, empat ubin mode, panel kanan
    /// berisi berkas terakhir dan area seret PDF (menyala saat berkas diseret ke jendela).
    pub(crate) fn start_screen(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let area = ui.max_rect();
        let dragging = ui.input(|i| !i.raw.hovered_files.is_empty());
        let wide = area.width() >= 1000.0;
        let margin = 64.0_f32.min(area.width() * 0.05);
        let left = Rect::from_min_max(
            area.min + vec2(margin, margin),
            pos2(
                if wide {
                    area.center().x + 40.0
                } else {
                    area.max.x - margin
                },
                area.max.y - margin,
            ),
        );
        let logo = Rect::from_min_size(left.min, Vec2::splat(44.0));
        ui.painter().image(
            theme::logo(ui.ctx()).id(),
            logo,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        ui.painter().text(
            left.min + vec2(0.0, 84.0),
            Align2::LEFT_TOP,
            "Mau mengerjakan\napa hari ini?",
            theme::strong(48.0),
            color(t.text),
        );
        // Empat ubin 2 x 2 di bagian bawah kolom kiri.
        let tile_w = ((left.width() - 16.0) / 2.0).min(316.0);
        let tile_h = 160.0_f32
            .min((left.height() - 300.0) / 2.0 - 8.0)
            .max(110.0);
        // Judul, satu kalimat, contoh pekerjaan, dan tindakan (desain halaman 37, usulan 1).
        let tiles = [
            (
                "Baca",
                "Membaca dan mencari isi PDF.",
                "Contoh: baca RKS, cari kata \"beton\".",
                "Mulai membaca →",
                Mode::Read,
            ),
            (
                "Edit",
                "Mengubah teks, menambah catatan.",
                "Contoh: ganti teks, tanda tangan.",
                "Mulai mengubah →",
                Mode::Edit,
            ),
            (
                "Takeoff",
                "Mengukur gambar jadi volume.",
                "Contoh: panjang dinding, luas lantai.",
                "Mulai mengukur →",
                Mode::Engineering,
            ),
            (
                "Progres",
                "Menandai pekerjaan yang selesai.",
                "Contoh: dinding lantai 2 selesai 75%.",
                "Mulai menandai →",
                Mode::Engineering,
            ),
        ];
        let top = left.max.y - 2.0 * tile_h - 16.0;
        let mut open_with = None;
        for (n, (title, text, example, action, mode)) in tiles.into_iter().enumerate() {
            let rect = Rect::from_min_size(
                pos2(
                    left.min.x + (n % 2) as f32 * (tile_w + 16.0),
                    top + (n / 2) as f32 * (tile_h + 16.0),
                ),
                vec2(tile_w, tile_h),
            );
            let response = ui.interact(rect, egui::Id::unique(("ubin-awal", n)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
            let (fill, ink, soft) = match n {
                2 => (t.accent, t.on_accent, t.on_accent),
                3 => (t.inverse, t.on_accent, t.on_accent),
                _ => (t.surface, t.text, t.text_2),
            };
            let fill = if response.hovered() && n < 2 {
                t.hover
            } else {
                fill
            };
            ui.painter().rect(
                rect,
                16.0,
                color(fill),
                Stroke::new(if n < 2 { 1.0 } else { 0.0 }, color(t.line)),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                rect.min + vec2(20.0, 18.0),
                Align2::LEFT_TOP,
                title,
                theme::strong(24.0),
                color(ink),
            );
            let galley = ui.painter().layout(
                text.to_owned(),
                theme::body(tokens::FONT_BODY),
                color(soft),
                rect.width() - 40.0,
            );
            let below = 56.0 + galley.size().y + 6.0;
            ui.painter()
                .galley(rect.min + vec2(20.0, 56.0), galley, color(soft));
            ui.painter().text(
                rect.min + vec2(20.0, below),
                Align2::LEFT_TOP,
                example,
                theme::body(tokens::FONT_CAPTION),
                color(soft),
            );
            ui.painter().text(
                rect.left_bottom() + vec2(20.0, -18.0),
                Align2::LEFT_BOTTOM,
                action,
                theme::strong(tokens::FONT_BODY),
                color(if n < 2 { t.accent } else { ink }),
            );
            if response.clicked() {
                open_with = Some((n, mode));
            }
        }
        if let Some((n, mode)) = open_with {
            self.set_mode(mode);
            self.tab = if n == 3 {
                crate::viewer::PanelTab::Progress
            } else {
                crate::viewer::PanelTab::Takeoff
            };
            self.choose_file();
        }

        // Panel kanan.
        if !wide {
            return;
        }
        let panel = Rect::from_min_max(
            pos2(left.max.x + 64.0, area.min.y + margin),
            pos2(area.max.x - margin, area.max.y - margin),
        );
        ui.painter().rect(
            panel,
            tokens::RADIUS_PILL * 1.4,
            color(t.surface),
            Stroke::new(1.0, color(t.line)),
            egui::StrokeKind::Inside,
        );
        let inner = panel.shrink(32.0);
        ui.painter().text(
            inner.min,
            Align2::LEFT_TOP,
            "Terakhir dibuka",
            theme::strong(22.0),
            color(t.text),
        );
        let recent: Vec<std::path::PathBuf> = self
            .ribbon
            .settings
            .recent
            .iter()
            .filter(|p| p.exists())
            .take(3)
            .cloned()
            .collect();
        let mut chosen = None;
        for (n, path) in recent.iter().enumerate() {
            let rect = Rect::from_min_size(
                inner.min + vec2(0.0, 48.0 + n as f32 * 80.0),
                vec2(inner.width(), 68.0),
            );
            let response = ui.interact(rect, egui::Id::unique(("terakhir", n)), Sense::click());
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, tokens::RADIUS_MD, color(t.hover));
            }
            let page = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(48.0, 64.0));
            ui.painter().rect(
                page,
                4.0,
                color(t.surface),
                Stroke::new(1.0, color(t.line)),
                egui::StrokeKind::Inside,
            );
            for k in 0..5 {
                let y = page.top() + 12.0 + k as f32 * 9.0;
                let w = if k % 2 == 0 { 30.0 } else { 20.0 };
                ui.painter().line_segment(
                    [pos2(page.left() + 9.0, y), pos2(page.left() + 9.0 + w, y)],
                    Stroke::new(2.0, color(t.line)),
                );
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let folder = path
                .parent()
                .and_then(|p| p.file_name())
                .unwrap_or_default()
                .to_string_lossy();
            let room = rect.width() - 64.0 - 8.0;
            let font = theme::strong(tokens::FONT_BODY + 1.0);
            let shown_name = theme::ellipsize(ui.ctx(), name.as_ref(), font.clone(), room);
            let shown_folder = theme::ellipsize(
                ui.ctx(),
                folder.as_ref(),
                theme::body(tokens::FONT_CAPTION),
                room,
            );
            ui.painter().text(
                rect.min + vec2(64.0, 10.0),
                Align2::LEFT_TOP,
                shown_name,
                font,
                color(t.text),
            );
            ui.painter().text(
                rect.min + vec2(64.0, 36.0),
                Align2::LEFT_TOP,
                shown_folder,
                theme::body(tokens::FONT_CAPTION),
                color(t.text_2),
            );
            if response.on_hover_text(path.display().to_string()).clicked() {
                chosen = Some(path.clone());
            }
        }
        if let Some(path) = chosen {
            self.request_open(path);
        }
        // Area seret di bawah daftar.
        let zone = Rect::from_min_max(
            pos2(
                inner.min.x,
                inner.min.y + 48.0 + recent.len().max(1) as f32 * 80.0 + 24.0,
            ),
            pos2(
                inner.max.x,
                inner.min.y + 48.0 + recent.len().max(1) as f32 * 80.0 + 24.0 + 224.0,
            ),
        );
        let fill = if dragging { t.accent_soft } else { t.surface_2 };
        ui.painter()
            .rect_filled(zone, tokens::RADIUS_LG * 1.5, color(fill));
        let edge = if dragging {
            Stroke::new(3.0, color(t.accent))
        } else {
            Stroke::new(2.0, color(t.accent))
        };
        ui.painter().add(egui::Shape::dashed_line(
            &[
                zone.left_top(),
                zone.right_top(),
                zone.right_bottom(),
                zone.left_bottom(),
                zone.left_top(),
            ],
            edge,
            10.0,
            8.0,
        ));
        let mid = zone.center();
        ui.painter().text(
            mid + vec2(0.0, -36.0),
            Align2::CENTER_CENTER,
            "↓",
            theme::strong(36.0),
            color(t.accent),
        );
        ui.painter().text(
            mid + vec2(0.0, 6.0),
            Align2::CENTER_CENTER,
            if dragging {
                "Lepaskan untuk membuka"
            } else {
                "Seret PDF ke sini"
            },
            theme::strong(26.0),
            color(t.text),
        );
        ui.painter().text(
            mid + vec2(0.0, 36.0),
            Align2::CENTER_CENTER,
            "atau proyek .pkp, boleh banyak berkas sekaligus",
            theme::body(tokens::FONT_CAPTION),
            color(t.text_2),
        );
        let button = Rect::from_center_size(mid + vec2(0.0, 82.0), vec2(200.0, tokens::CONTROL_MD));
        let response = ui.interact(button, egui::Id::unique("buka-awal"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Buka berkas"));
        let fill = if response.hovered() {
            t.pressed
        } else {
            t.accent
        };
        ui.painter()
            .rect_filled(button, tokens::RADIUS_CONTROL, color(fill));
        ui.painter().text(
            button.center(),
            Align2::CENTER_CENTER,
            "Buka berkas",
            theme::body(tokens::FONT_BODY),
            color(t.on_accent),
        );
        if response.clicked() {
            self.choose_file();
        }
        if let Some(error) = &self.error {
            ui.painter().text(
                zone.center_bottom() + vec2(0.0, -8.0),
                Align2::CENTER_BOTTOM,
                error,
                theme::body(tokens::FONT_CAPTION),
                color(t.danger),
            );
        }
    }

    /// Pil kiri mode Engineering menurut desain: skala, snap, ortho, polar, tampilan gambar.
    fn tools_pill(&mut self, ui: &mut Ui) {
        floating(ui).show(ui, |ui| {
            ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
            ui.horizontal(|ui| {
                let page = self.page_at(self.center.1);
                let scale = self.project.as_ref().and_then(|p| p.takeoff.scale_of(page));
                let text = match scale {
                    Some(s) => crate::takeoff::ratio_of(s)
                        .map_or("Khusus".to_owned(), |n| format!("1:{n}")),
                    None => "Skala ?".to_owned(),
                };
                let button = ui
                    .add(
                        egui::Button::new(text)
                            .frame(false)
                            .min_size(vec2(56.0, 0.0)),
                    )
                    .on_hover_text(match scale.and_then(crate::takeoff::ratio_of) {
                        Some(n) => format!("Skala gambar: 1 cm di kertas = {n} cm asli"),
                        None => "Skala halaman ini belum diatur. Klik untuk mengatur.".to_owned(),
                    });
                let ctx = ui.ctx().clone();
                egui::Popup::menu(&button).show(|ui| {
                    if ui.button("Skala 1:n…").clicked() {
                        self.run(&ctx, crate::dock::Action::Ratio);
                    }
                    if ui.button("Kalibrasi").clicked() {
                        self.run(&ctx, crate::dock::Action::Calibrate);
                    }
                });
                ui.separator();
                if icons::button(ui, Icon::Snap, "Snap (F9)", self.snap_on, true).clicked() {
                    self.snap_on = !self.snap_on;
                }
                if icons::button(
                    ui,
                    Icon::Ortho,
                    "Ortho: garis mendatar atau tegak (F8)",
                    self.ortho_on,
                    true,
                )
                .clicked()
                {
                    self.ortho_on = !self.ortho_on;
                }
                if icons::button(
                    ui,
                    Icon::Polar,
                    "Polar: sudut kelipatan 45° (F10)",
                    self.polar_on,
                    true,
                )
                .clicked()
                {
                    self.polar_on = !self.polar_on;
                }
                ui.separator();
                let eye = icons::button(ui, Icon::Eye, "Tampilan gambar", false, true);
                egui::Popup::menu(&eye)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        if self.tab == crate::viewer::PanelTab::Takeoff
                            && ui.button("Tampilan dan satuan…").clicked()
                        {
                            self.open_takeoff_options();
                            ui.close();
                        }
                        self.view_menu(ui);
                    });
            });
        });
    }

    /// Pil halaman dan zoom di bawah, plus pil snap di kiri bawah pada mode Engineering.
    pub(crate) fn bottom_pills(&mut self, ui: &mut Ui, canvas: Rect) {
        let t = palette(ui.ctx());
        let page = self.page_at(self.center.1) + 1;
        let count = self.sizes.len();
        let bottom = canvas.bottom() - tokens::SPACE_4;
        let area = |id: &str, pivot: Align2, at: Pos2| {
            egui::Area::new(egui::Id::unique(id))
                .order(egui::Order::Middle)
                .pivot(pivot)
                .fixed_pos(at)
        };

        let middle = self.focus_point(canvas).x;
        area("pil-halaman", Align2::CENTER_BOTTOM, pos2(middle, bottom)).show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                if self.mode == Mode::Engineering {
                    self.tools_pill(ui);
                }
                floating(ui).show(ui, |ui| {
                    // tinggi baris = tinggi tombol, agar teks ikut di tengah
                    ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
                    ui.horizontal(|ui| {
                        ui.add_space(tokens::SPACE_1);
                        if self.mode != Mode::Engineering {
                            let modes = [
                                (Icon::ViewScroll, "Gulir terus", true, !self.paged),
                                (
                                    Icon::ViewPage,
                                    "Satu halaman sekali tampil",
                                    true,
                                    self.paged,
                                ),
                                (Icon::ViewTwo, "Dua halaman", false, false),
                            ];
                            for (icon, hint, enabled, on) in modes {
                                let shown = if enabled {
                                    hint
                                } else {
                                    "Dua halaman (belum tersedia)"
                                };
                                if icons::button(ui, icon, shown, on, enabled).clicked() {
                                    self.paged = icon as usize == Icon::ViewPage as usize;
                                }
                            }
                            ui.separator();
                        }
                        let arrows = self.mode != Mode::Engineering;
                        let back = arrows
                            && icons::button(
                                ui,
                                Icon::TabPrev,
                                "Halaman sebelumnya (PageUp)",
                                false,
                                page > 1,
                            )
                            .clicked();
                        // Sama seperti persen zoom: tombol tanpa bingkai yang membuka menu kecil.
                        let label = egui::Button::new(format!("{page} / {count}"))
                            .frame(false)
                            .min_size(vec2(56.0, 0.0));
                        let label = ui
                            .add(label)
                            .on_hover_text("Ke halaman (ketik nomor, Enter)");
                        let mut jump = None;
                        egui::Popup::menu(&label).show(|ui| {
                            let id = egui::Id::unique("ke-halaman");
                            let mut text = ui
                                .data_mut(|d| d.get_temp::<String>(id))
                                .unwrap_or_default();
                            text.retain(|c| c.is_ascii_digit());
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut text)
                                    .desired_width(64.0)
                                    .hint_text(format!("1-{count}")),
                            );
                            edit.request_focus();
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if let (true, Ok(n)) = (enter, text.parse::<usize>()) {
                                jump = Some(n.clamp(1, count) - 1);
                                text.clear();
                                ui.close();
                            }
                            ui.data_mut(|d| d.insert_temp(id, text));
                        });
                        if let Some(target) = jump {
                            self.go_to(target);
                        }
                        let forward = arrows
                            && icons::button(
                                ui,
                                Icon::TabNext,
                                "Halaman berikutnya (PageDown)",
                                false,
                                page < count,
                            )
                            .clicked();
                        let go = if back {
                            Some(page - 2)
                        } else if forward {
                            Some(page)
                        } else {
                            None
                        };
                        if let Some(target) = go {
                            self.go_to(target);
                        }
                        ui.separator();
                        if icons::button(ui, Icon::Minus, "Perkecil (Ctrl -)", false, true)
                            .clicked()
                        {
                            self.zoom_around(Vec2::ZERO, 1.0 / ZOOM_STEP);
                        }
                        let percent = format!("{:.0}%", self.zoom * 75.0);
                        let button = egui::Button::new(percent)
                            .frame(false)
                            .min_size(vec2(48.0, 0.0));
                        let button = ui
                            .add(button)
                            .on_hover_text("Menu zoom (Ctrl+0 pas halaman)");
                        egui::Popup::menu(&button).show(|ui| {
                            if ui.button("Pas halaman").clicked() {
                                self.fit_pending = true;
                            }
                            if ui.button("Pas lebar").clicked() {
                                self.fit_width();
                            }
                            ui.separator();
                            for percent in [50.0, 75.0, 100.0, 150.0, 200.0, 400.0] {
                                if ui.button(format!("{percent:.0}%")).clicked() {
                                    self.zoom_to(percent);
                                }
                            }
                        });
                        if icons::button(ui, Icon::Plus, "Perbesar (Ctrl +)", false, true).clicked()
                        {
                            self.zoom_around(Vec2::ZERO, ZOOM_STEP);
                        }
                        if self.mode == Mode::Engineering {
                            // desain "Pil zoom": hanya satu pemisah, sesudah nomor halaman
                            if icons::button(ui, Icon::Extents, "Pas lembar (Ctrl+0)", false, true)
                                .clicked()
                            {
                                self.fit_pending = true;
                            }
                            if icons::button(ui, Icon::ZoomArea, "Zoom area", false, true).clicked()
                            {
                                let ctx = ui.ctx().clone();
                                self.run(&ctx, crate::dock::Action::ZoomArea);
                            }
                        }
                    });
                });
                // Sebaris dengan pil lain agar tidak pernah saling menimpa.
                self.until_pill(ui);
            });
        });

        if self.diagnostics {
            let text = format!(
                "dibaca {} ms | halaman pertama {} ms | render terakhir {} ms | warna {:?}",
                self.read_ms
                    .map_or("-".into(), |d| d.as_millis().to_string()),
                self.first_page
                    .map_or("-".into(), |d| d.as_millis().to_string()),
                self.last_render
                    .map_or("-".into(), |d| d.as_millis().to_string()),
                ui.ctx().theme(),
            );
            ui.painter().text(
                canvas.left_top() + vec2(self.left_inset(), 8.0),
                Align2::LEFT_TOP,
                text,
                theme::body(tokens::FONT_CAPTION),
                color(t.text_2),
            );
        }
    }

    /// Pita langkah di atas kanvas Takeoff (desain halaman 37, usulan 3): hanya bagi yang belum
    /// terbiasa, jadi ikut mati bersama pengingat skala.
    fn steps_visible(&self) -> bool {
        self.mode == Mode::Engineering
            && self.ribbon_tab() == crate::ribbon::Tab::Takeoff
            && self.project.is_some()
            && !(self.marks.strip.is_positive() || self.measuring())
            && !self.dialogs.any_open()
            && !self.ribbon.settings.scale_hint_off
    }

    fn step_strip(&mut self, ui: &mut Ui, canvas: Rect) {
        if !self.steps_visible() {
            return;
        }
        let page = self.page_at(self.center.1);
        let Some(project) = &self.project else {
            return;
        };
        let scaled = project.takeoff.scale_of(page).is_some();
        let has_items = !project.takeoff.data.items.is_empty();
        // Langkah yang sedang dikerjakan: skala dulu, lalu ukur, lalu laporan.
        let current = if !scaled {
            0
        } else if !has_items {
            1
        } else {
            2
        };
        let t = palette(ui.ctx());
        let at = pos2(self.focus_point(canvas).x, canvas.top() + tokens::SPACE_4);
        egui::Area::new(egui::Id::unique("pita-langkah"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                floating(ui).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
                    ui.horizontal(|ui| {
                        for (n, name) in ["Atur skala", "Ukur", "Laporan"].into_iter().enumerate() {
                            if n > 0 {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                icons::paint_rotated(
                                    ui,
                                    Icon::Chevron,
                                    rect,
                                    12.0,
                                    color(t.text_2),
                                    -std::f32::consts::FRAC_PI_2,
                                );
                            }
                            let active = n == current;
                            let ink = color(if active { t.accent } else { t.text_2 });
                            if n < current {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                icons::paint(ui, Icon::Check, rect, 14.0, ink);
                            } else {
                                ui.label(egui::RichText::new((n + 1).to_string()).color(ink));
                            }
                            let text = egui::RichText::new(name).color(ink);
                            let text = if active { text.strong() } else { text };
                            ui.label(text);
                        }
                    });
                });
            });
    }

    /// Spanduk atas kanvas Engineering: halaman belum berskala, tawarkan Deteksi dan Kalibrasi.
    pub(crate) fn scale_banner(&mut self, ui: &mut Ui, canvas: Rect) {
        self.step_strip(ui, canvas);
        let page = self.page_at(self.center.1);
        let missing = self.mode == Mode::Engineering
            && self
                .project
                .as_ref()
                .is_some_and(|p| p.takeoff.scale_of(page).is_none());
        // Bilah Kuas dan pil alat menempati tepi atas yang sama.
        let busy = self.marks.strip.is_positive() || self.measuring();
        if !missing || busy || self.dialogs.any_open() || self.ribbon.settings.scale_hint_off {
            return;
        }
        let t = palette(ui.ctx());
        let below = if self.steps_visible() { 48.0 } else { 0.0 };
        let at = pos2(
            self.focus_point(canvas).x,
            canvas.top() + tokens::SPACE_4 + below,
        );
        let (mut act, mut hide) = (None, false);
        egui::Area::new(egui::Id::unique("spanduk-skala"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                floating(ui).show(ui, |ui| {
                    // Satu baris setinggi tombol; teks dan tombol sama-sama di tengah.
                    ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
                    ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
                    ui.allocate_ui_with_layout(
                        vec2(0.0, tokens::CONTROL_MD),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add_space(tokens::SPACE_2);
                            ui.label(
                                egui::RichText::new(
                                    "Mulai di sini: beri tahu skala gambar agar ukuran jadi meter.",
                                )
                                .color(color(t.warning_text)),
                            );
                            ui.add_space(tokens::SPACE_2);
                            if dialog::button(ui, dialog::Kind::Plain, "Deteksi skala").clicked() {
                                act = Some(crate::dock::Action::DetectScale);
                            }
                            if dialog::button(ui, dialog::Kind::Primary, "Atur skala").clicked() {
                                act = Some(crate::dock::Action::Calibrate);
                            }
                            hide = icons::button(
                                ui,
                                Icon::Close,
                                "Jangan ingatkan lagi (bisa dihidupkan di Pengaturan)",
                                false,
                                true,
                            )
                            .clicked();
                        },
                    );
                });
            });
        if hide {
            self.ribbon.set_scale_hint(false);
            self.toast(
                "Pengingat skala dimatikan. Hidupkan lagi di Pengaturan.".into(),
                false,
            );
        }
        if let Some(action) = act {
            self.run(ui.ctx(), action);
        }
    }

    /// Kotak cari mengambang di kanan atas.
    pub(crate) fn find_box(&mut self, ui: &mut Ui, canvas: Rect) {
        if !self.find.open {
            return;
        }
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        egui::Area::new(egui::Id::unique("kotak-cari"))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                floating(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut self.find.query)
                                .desired_width(200.0)
                                .hint_text("Cari, lalu Enter"),
                        );
                        if std::mem::take(&mut self.find.focus) {
                            field.request_focus();
                        }
                        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            self.search_next();
                            self.find.focus = true;
                        }
                        ui.label(&self.find.message);
                        // Cari tanpa hasil: halaman pindaian tak punya teks, tawarkan OCR.
                        if self.find.message == "tidak ditemukan"
                            && dialog::button(ui, dialog::Kind::Plain, "Jalankan OCR").clicked()
                        {
                            self.open_ocr();
                        }
                        if icons::button(ui, Icon::Close, "Tutup (Esc)", false, true).clicked() {
                            self.close_find();
                        }
                    });
                });
            });
    }

    pub(crate) fn about_dialog(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let mut close = false;
        let size = dialog::Size::Small;
        let response = dialog::show(ctx, "tentang", size, "Tentang PDFKill", |ui| {
            let version = env!("CARGO_PKG_VERSION");
            dialog::text(ui, &format!("Versi Rust {version} (prototipe)"));
            dialog::text(ui, "Dibuat oleh Robi");
            dialog::text(ui, "Lisensi pihak ketiga:");
            dialog::note_box(ui, app_extra::license_note());
            dialog::footer(
                ui,
                |_| {},
                |ui| close = dialog::button(ui, dialog::Kind::Primary, "Tutup").clicked(),
            );
            close |= dialog::enter(ui);
        });
        if close || response.should_close() {
            self.about = false;
        }
    }

    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if self.app_form.is_some() {
            return;
        }
        if self.markup_state.form.is_some()
            || self.doc_form.is_some()
            || self.mapping_state.settings.is_some()
        {
            return;
        }
        let escape_used = self.markup_keys(ctx) || self.mapping_keys(ctx) || self.measure_keys(ctx);
        if self.dialogs.any_open() || self.recoverable.is_some() {
            return;
        }
        self.app_shortcuts(ctx);
        let pressed = |key| ctx.input(|i| i.modifiers.command && i.key_pressed(key));
        if pressed(Key::S) && self.project.is_some() {
            let ask = ctx.input(|i| i.modifiers.shift);
            self.save(ask);
        }
        for (key, mode) in [
            (Key::Num1, Mode::Read),
            (Key::Num2, Mode::Edit),
            (Key::Num3, Mode::Engineering),
        ] {
            if pressed(key) {
                self.set_mode(mode);
            }
        }
        if pressed(Key::O) {
            self.choose_file();
        }
        let has_document = !self.sizes.is_empty();
        if has_document && pressed(Key::F) {
            self.open_find();
        }
        if has_document && (pressed(Key::Plus) || pressed(Key::Equals)) {
            self.zoom_around(Vec2::ZERO, ZOOM_STEP);
        }
        if has_document && pressed(Key::Minus) {
            self.zoom_around(Vec2::ZERO, 1.0 / ZOOM_STEP);
        }
        let (escape, snap, ortho, polar, diagnostics, dropped) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::F9),
                i.key_pressed(Key::F8),
                i.key_pressed(Key::F10),
                i.key_pressed(Key::F12),
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .find(|p| {
                        p.extension().is_some_and(|e| {
                            e.eq_ignore_ascii_case("pdf") || e.eq_ignore_ascii_case("pkp")
                        })
                    }),
            )
        });
        // Esc bertahap: tutup flyout ribbon dulu, baru kotak cari.
        if escape && !escape_used && self.ribbon.open.is_some() && !self.ribbon.pinned {
            self.ribbon.open = None;
        } else if escape && !escape_used && self.find.open {
            self.close_find();
        }
        if self.mode == Mode::Engineering {
            self.snap_on ^= snap;
            self.ortho_on ^= ortho;
            self.polar_on ^= polar;
        }
        if diagnostics {
            self.diagnostics = !self.diagnostics;
        }
        if let Some(path) = dropped {
            self.request_open(path);
        }
    }
}
