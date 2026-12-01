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

impl Viewer {
    pub(crate) fn title_bar(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            self.logo_menu(ui);
            ui.add_space(tokens::SPACE_2);
            if !self.name.is_empty() {
                let mut close = false;
                Frame::new()
                    .fill(color(t.surface_2))
                    .corner_radius(CornerRadius::same(tokens::RADIUS_CONTROL as u8))
                    .inner_margin(Margin::symmetric(12, 5))
                    .show(ui, |ui| {
                        let dirty = self.project.as_ref().is_some_and(|p| p.dirty());
                        let title = if dirty {
                            format!("{} ●", self.name)
                        } else {
                            self.name.clone()
                        };
                        ui.add(egui::Label::new(title).selectable(false));
                        let x = egui::Button::new("×").frame(false);
                        close = ui.add(x).on_hover_text("Tutup dokumen").clicked();
                    });
                if close {
                    self.request_close();
                }
            }
            if icons::button(ui, Icon::Plus, "Buka berkas (Ctrl+O)", false, true).clicked() {
                self.choose_file();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(tokens::SPACE_4);
                let can = self.mode == Mode::Engineering && self.project.is_some();
                let shown = self.takeoff_shown();
                if icons::button(ui, Icon::PanelRight, "Panel Takeoff", shown, can).clicked() {
                    self.right_panel = !self.right_panel;
                }
                let has_pages = !self.sizes.is_empty();
                let shown = self.sidebar.shown;
                if icons::button(ui, Icon::PanelLeft, "Panel lembar", shown, has_pages).clicked() {
                    self.sidebar.shown = !shown;
                    // Panel yang baru dibuka langsung menuju halaman aktif.
                    self.sidebar.refresh();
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
            // Tab dan flyout ribbon berbeda tiap mode.
            self.ribbon.other = None;
            self.ribbon.open = None;
            // Alat ukur hanya ada di Engineering.
            self.drawing.cancel();
            self.stop_brush();
            if mode != Mode::Engineering && self.drawing.tool.places_points() {
                self.drawing.tool = Tool::Select;
            }
        }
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
        ui.painter()
            .rect_filled(mark, tokens::RADIUS_SM, color(t.accent));
        ui.painter().text(
            mark.center(),
            Align2::CENTER_CENTER,
            "P",
            theme::strong(tokens::FONT_BODY),
            color(t.on_accent),
        );

        egui::Popup::menu(&response).gap(6.0).show(|ui| {
            ui.set_width(MENU_WIDTH);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (mode, icon, label, key) in [
                (Mode::Read, Icon::Look, "Baca", "Ctrl 1"),
                (Mode::Edit, Icon::Pen, "Edit", "Ctrl 2"),
                (Mode::Engineering, Icon::Scale, "Engineering", "Ctrl 3"),
            ] {
                if menu_row(ui, icon, label, key, self.mode == mode, true) {
                    self.set_mode(mode);
                }
            }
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
                self.open_app_form(AppForm::Print);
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
            if menu_row(ui, Icon::Info, "Tentang", "", false, true) {
                self.about = true;
            }
        });
    }

    /// Layar saat belum ada dokumen.
    pub(crate) fn start_screen(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let area = ui.max_rect();
        let width = 640.0_f32.min(area.width() - 48.0);
        let column = Rect::from_min_size(
            pos2(area.center().x - width / 2.0, area.top() + 108.0),
            vec2(width, area.height() - 108.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
            ui.label(egui::RichText::new("Buka dokumen").font(theme::strong(tokens::FONT_DISPLAY)));
            ui.label(
                egui::RichText::new("Seret PDF atau proyek .pkp ke mana saja di jendela ini.")
                    .color(color(t.text_2)),
            );
            ui.add_space(tokens::SPACE_3);
            ui.spacing_mut().button_padding = vec2(14.0, 6.0);
            let button =
                egui::Button::new(egui::RichText::new("Pilih berkas…").color(color(t.on_accent)))
                    .fill(color(t.accent))
                    .min_size(vec2(0.0, tokens::CONTROL_MD));
            if ui.add(button).clicked() {
                self.choose_file();
            }
            if let Some(error) = &self.error {
                ui.add_space(tokens::SPACE_4);
                ui.label(egui::RichText::new(error).color(color(t.accent)));
            }
            self.recent_list(ui);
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
            floating(ui).show(ui, |ui| {
                // tinggi baris = tinggi tombol, agar teks ikut di tengah
                ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
                ui.horizontal(|ui| {
                    ui.add_space(tokens::SPACE_2);
                    ui.label(format!("{page} / {count}"));
                    ui.add_space(tokens::SPACE_2);
                    if icons::button(ui, Icon::Minus, "Perkecil (Ctrl -)", false, true).clicked() {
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
                    if icons::button(ui, Icon::Plus, "Perbesar (Ctrl +)", false, true).clicked() {
                        self.zoom_around(Vec2::ZERO, ZOOM_STEP);
                    }
                });
            });
        });

        if self.mode == Mode::Engineering {
            let at = pos2(canvas.left() + self.left_inset(), bottom);
            area("pil-snap", Align2::LEFT_BOTTOM, at).show(ui.ctx(), |ui| {
                floating(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if icons::button(ui, Icon::Snap, "Snap (F9)", self.snap_on, true).clicked()
                        {
                            self.snap_on = !self.snap_on;
                        }
                        let ortho = ui.selectable_label(self.ortho_on, "Ortho");
                        if ortho
                            .on_hover_text("Garis mendatar atau tegak (Shift)")
                            .clicked()
                        {
                            self.ortho_on = !self.ortho_on;
                        }
                        let polar = ui.selectable_label(self.polar_on, "Polar");
                        if polar.on_hover_text("Bantu sudut kelipatan 45°").clicked() {
                            self.polar_on = !self.polar_on;
                        }
                    });
                });
            });
        }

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
            dialog::caption(ui, "Lisensi pihak ketiga:");
            dialog::caption(ui, app_extra::license_note());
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
        let (escape, snap, diagnostics, dropped) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::F9),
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
        if snap && self.mode == Mode::Engineering {
            self.snap_on = !self.snap_on;
        }
        if diagnostics {
            self.diagnostics = !self.diagnostics;
        }
        if let Some(path) = dropped {
            self.request_open(path);
        }
    }
}
