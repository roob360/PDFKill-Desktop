//! Pemakaian harian: terakhir dibuka dan posisi per dokumen, Pengaturan, palet perintah,
//! daftar pintasan, cetak, mode fokus, serta alat seret di mode Baca (pilih teks, salin
//! area sebagai gambar, zoom area).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, CursorIcon, Key, Painter, Rect, Stroke, StrokeKind, Ui};

use crate::dialog::{self, Kind as Button, Size};
use crate::dock::{self, Action};
use crate::measure::Projection;
use crate::motion;
use crate::theme::tokens;
use crate::viewer::{Mode, Viewer};
use crate::worker::{Grab, Request};
use crate::{mapping_view, markup_export, markup_view, pdf_export, theme};

/// Alat yang memakai seretan kotak di atas halaman.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DragTool {
    Text,
    Image,
    SaveImage,
    Zoom,
    Highlight,
    Underline,
    Strike,
}

pub enum AppForm {
    Settings,
    Palette {
        query: String,
    },
    Shortcuts,
    /// Panduan singkat per mode.
    Guide,
    /// Riwayat dan pelajari Cari simbol.
    DetectHistory,
    /// Galian dan timbunan; `message` = petunjuk atau galat tempel.
    /// Kemiringan dari dua titik dan elevasinya.
    Slope(Box<crate::slope::SlopeForm>),
    /// Tanda tangan dan pustakanya.
    Sign(Box<crate::signature::SignForm>),
    /// Titik acuan revisi dari dua pasang titik.
    Align(Box<crate::revision::AlignForm>),
    /// Tabel progres elemen × tahap.
    ProgressTable(Box<crate::progress_table::TableForm>),
    Earthwork {
        message: String,
    },
    /// Laporkan masalah: catatan pemilik; laporan hanya berisi data teknis, tanpa isi dokumen.
    Report {
        note: String,
        /// Sertakan data teknis aplikasi.
        log: bool,
        /// Tampilkan data teknis itu.
        show: bool,
    },
    Print(Box<crate::print_dialog::PrintForm>),
}

/// Yang dicetak selain dokumen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PrintWith {
    Plain,
    Takeoff,
    Progress,
}

/// Daftar terbaru di depan, tanpa kembar, paling banyak `limit`.
pub fn remember<T>(list: &mut Vec<T>, entry: T, same: impl Fn(&T) -> bool, limit: usize) {
    list.retain(|e| !same(e));
    list.insert(0, entry);
    list.truncate(limit);
}

/// (nama alat, mode, tindakan) semua alat yang sudah bisa dipakai.
pub fn palette_entries() -> Vec<(&'static str, Mode, Action)> {
    let mut found: Vec<(&str, Mode, Action)> = Vec::new();
    for mode in [Mode::Engineering, Mode::Edit, Mode::Read] {
        for group in dock::groups(mode) {
            for tool in group.tools {
                if let Some(action) = tool.action
                    && !found.iter().any(|(_, _, a)| *a == action)
                {
                    found.push((tool.label, mode, action));
                }
            }
        }
    }
    found
}

pub fn palette_matches(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| label.contains(word))
}

const SHORTCUTS: [(&str, &str); 16] = [
    ("Ctrl O", "Buka berkas"),
    ("Ctrl S", "Simpan proyek"),
    ("Ctrl P", "Cetak"),
    ("Ctrl K", "Palet perintah"),
    ("Ctrl ,", "Pengaturan"),
    ("Ctrl 1 / 2 / 3", "Mode Baca, Edit, Engineering"),
    ("Ctrl F", "Cari teks"),
    ("Ctrl + / - / 0", "Perbesar, perkecil, pas halaman"),
    ("Ctrl Z / Y", "Urungkan, ulangi"),
    ("Ctrl A", "Pilih semua penanda progres"),
    ("F11", "Mode fokus"),
    ("F9 / F8 / F10", "Snap, Ortho, Polar"),
    ("D", "Deduct"),
    ("Enter / Esc", "Selesai menggambar / batal"),
    ("Shift + seret", "Pilih penanda dengan kotak"),
    ("H / Delete", "Sembunyikan / hapus markup terpilih"),
];

/// Ikon tiap baris `SHORTCUTS` (urutan sama).
const SHORTCUT_ICONS: [Option<crate::icons::Icon>; 16] = {
    use crate::icons::Icon::*;
    [
        Some(Open),
        Some(Save),
        Some(Print),
        Some(Search),
        Some(Gear),
        Some(Look),
        Some(Search),
        Some(Plus),
        Some(Undo),
        Some(Select),
        Some(Fullscreen),
        Some(Snap),
        Some(Deduct),
        None,
        Some(Select),
        Some(EyeOff),
    ]
};

const LICENSES: &str = "egui, eframe (MIT/Apache-2.0), hayro (MIT/Apache-2.0), lopdf (MIT), \
                        rfd (MIT), serde (MIT/Apache-2.0), sha2 (MIT/Apache-2.0).";

pub fn license_note() -> &'static str {
    LICENSES
}

impl Viewer {
    /// Catat halaman dan zoom dokumen yang sedang terbuka.
    pub(crate) fn remember_position(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        if self.sizes.is_empty() {
            return;
        }
        let path = project.source_path.clone();
        let (page, zoom) = (self.page_at(self.center.1), self.zoom);
        self.ribbon.remember_position(path, page, zoom);
    }

    /// Dipanggil saat dokumen siap: catat di "terakhir dibuka" dan kembali ke posisi lama.
    pub(crate) fn document_ready(&mut self) {
        let Some(path) = self.project.as_ref().map(|p| p.source_path.clone()) else {
            return;
        };
        let saved = self
            .ribbon
            .settings
            .positions
            .iter()
            .find(|(p, _, _)| *p == path)
            .map(|&(_, page, zoom)| (page, zoom));
        self.ribbon.remember_recent(path);
        if let Some((page, zoom)) = saved
            && page < self.sizes.len()
            && zoom.is_finite()
        {
            self.resume = Some((page, zoom.clamp(0.02, 40.0)));
        }
    }

    pub(crate) fn zoom_to(&mut self, percent: f64) {
        // Sama dengan angka yang ditampilkan di pil bawah.
        let target = percent / 75.0;
        let factor = target / self.zoom;
        self.zoom_around(egui::Vec2::ZERO, factor);
    }

    pub(crate) fn fit_width(&mut self) {
        let page = self.page_at(self.center.1);
        let Some(&(w, _)) = self.sizes.get(page) else {
            return;
        };
        let view = self.canvas_rect.width() - self.left_inset() - self.right_inset();
        let target = f64::from(view.max(100.0)) * 0.96 / f64::from(w);
        let factor = target / self.zoom;
        self.zoom_around(egui::Vec2::ZERO, factor);
    }

    pub(crate) fn set_drag_tool(&mut self, tool: DragTool) {
        self.drag_tool = (self.drag_tool != Some(tool)).then_some(tool);
        self.drag_from = None;
        self.text_pick = None;
    }

    /// `true` selama alat seret aktif: kanvas tidak digeser dan alat ukur tidak dipakai.
    pub(crate) fn drag_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        let Some(tool) = self.drag_tool else {
            return false;
        };
        if response.hovered() {
            let cursor = if tool == DragTool::Text {
                CursorIcon::Text
            } else {
                CursorIcon::Crosshair
            };
            ui.ctx().set_cursor_icon(cursor);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.drag_from = ui.input(|i| i.pointer.press_origin());
            self.text_pick = None;
        }
        if tool == DragTool::Text
            && response.dragged()
            && let (Some(from), Some(now)) = (self.drag_from, response.interact_pointer_pos())
            && self.flow_asked.is_none_or(|p| p.distance(now) >= 4.0)
        {
            self.flow_asked = Some(now);
            if let Some((page, a, b)) = self.flow_ends(view, from, now) {
                self.send(Request::Grab(
                    page,
                    [a[0], a[1], b[0], b[1]],
                    Grab::FlowLive,
                ));
            }
        }
        if !response.drag_stopped() {
            return true;
        }
        self.flow_asked = None;
        let (Some(from), Some(to)) = (self.drag_from.take(), response.interact_pointer_pos())
        else {
            return true;
        };
        let Some((page, a)) = self.locate(view, from) else {
            return true;
        };
        // Kotak dibatasi pada halaman tempat seretan dimulai.
        let (x, y) = view.document(to);
        let (w, h) = self.sizes[page];
        let b = [
            (x + f64::from(w) / 2.0).clamp(0.0, f64::from(w)),
            (y - self.tops[page]).clamp(0.0, f64::from(h)),
        ];
        if tool == DragTool::Text {
            // Mengikuti aliran teks dari titik awal ke titik akhir, bukan kotak.
            self.send(Request::Grab(page, [a[0], a[1], b[0], b[1]], Grab::Flow));
            return true;
        }
        let rect = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ];
        if rect[2] - rect[0] < 2.0 || rect[3] - rect[1] < 2.0 {
            return true;
        }
        match tool {
            DragTool::Zoom => {
                let area = self.canvas_rect;
                let target = f64::from(area.width() - self.left_inset() - self.right_inset())
                    / (rect[2] - rect[0]);
                let target = target.min(f64::from(area.height()) / (rect[3] - rect[1]));
                self.center = (
                    (rect[0] + rect[2]) / 2.0 - f64::from(w) / 2.0,
                    self.tops[page] + (rect[1] + rect[3]) / 2.0,
                );
                let factor = target * 0.96 / self.zoom;
                self.zoom_around(egui::Vec2::ZERO, factor);
                self.drag_tool = None;
            }
            DragTool::Text => {}
            DragTool::Highlight | DragTool::Underline | DragTool::Strike => {
                self.send(Request::Grab(page, rect, Grab::Lines));
            }
            DragTool::Image => self.send(Request::Grab(page, rect, Grab::Image)),
            DragTool::SaveImage => self.send(Request::Grab(page, rect, Grab::Png)),
        }
        true
    }

    /// Sorotan pilihan teks: satu kotak per baris, mengikuti aliran.
    pub(crate) fn draw_text_pick(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some((page, boxes)) = &self.text_pick else {
            return;
        };
        let (Some(&(w, _)), true) = (self.sizes.get(*page), pages.contains(page)) else {
            return;
        };
        let tint = theme::selection(painter.ctx()).gamma_multiply(0.35);
        for [x0, y0, x1, y1] in boxes {
            let at = |x: f64, y: f64| view.screen(x - f64::from(w) / 2.0, y + self.tops[*page]);
            painter.rect_filled(
                Rect::from_two_pos(at(*x0, *y0), at(*x1, *y1)),
                egui::CornerRadius::ZERO,
                tint,
            );
        }
    }

    /// Titik awal dan akhir seretan di halaman tempat seretan dimulai (akhir dibatasi ke halaman).
    fn flow_ends(
        &self,
        view: &Projection,
        from: egui::Pos2,
        to: egui::Pos2,
    ) -> Option<(usize, [f64; 2], [f64; 2])> {
        let (page, a) = self.locate(view, from)?;
        let (x, y) = view.document(to);
        let &(w, h) = self.sizes.get(page)?;
        let b = [
            (x + f64::from(w) / 2.0).clamp(0.0, f64::from(w)),
            (y - self.tops[page]).clamp(0.0, f64::from(h)),
        ];
        Some((page, a, b))
    }

    pub(crate) fn draw_drag_box(&self, ui: &Ui, painter: &Painter) {
        if self.drag_tool == Some(DragTool::Text) {
            return;
        }
        if let Some(from) = self.drag_from
            && let Some(to) = ui.input(|i| i.pointer.latest_pos())
        {
            let tint = theme::selection(painter.ctx());
            painter.rect(
                Rect::from_two_pos(from, to),
                0.0,
                tint.gamma_multiply(0.12),
                Stroke::new(1.0, tint),
                StrokeKind::Inside,
            );
        }
    }

    pub(crate) fn toggle_focus_mode(&mut self) {
        self.focus_mode = !self.focus_mode;
        if self.focus_mode {
            self.toast("Mode fokus; F11 atau Esc untuk kembali".into(), false);
        }
    }

    pub(crate) fn open_app_form(&mut self, form: AppForm) {
        self.app_form = Some(form);
    }

    /// Salinan sementara dibuka di penampil PDF bawaan untuk dicetak dari sana.
    pub(crate) fn print_copy(&mut self, with: PrintWith) -> Result<PathBuf, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let folder = std::env::temp_dir().join("PDFKill-Rust");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        // Salinan cetak memuat takeoff dan markup pengguna: buang yang lebih tua dari sehari.
        let day = std::time::Duration::from_secs(86_400);
        for old in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let stale = old
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > day));
            if stale && old.file_name().to_string_lossy().contains("-cetak-") {
                let _ = std::fs::remove_file(old.path());
            }
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let stem = Path::new(&self.name).file_stem().unwrap_or_default();
        let path = folder.join(format!("{}-cetak-{stamp}.pdf", stem.to_string_lossy()));
        match with {
            PrintWith::Plain => {
                std::fs::write(&path, project.pdf.as_slice()).map_err(|e| e.to_string())?;
            }
            PrintWith::Takeoff => {
                let mut pages = markup_export::drawings(&project.takeoff);
                pages.extend(markup_view::drawings(&project.markup.data));
                pages.extend(mapping_view::drawings(&project.mapping));
                let bytes = pdf_export::burn(&project.pdf, &markup_export::merged(pages))?;
                let bytes = crate::doc_tools::burn_signatures(bytes, &project.markup.data)?;
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            }
            PrintWith::Progress => {
                self.export_progress_pdf(&path)?;
            }
        }
        Ok(path)
    }

    pub(crate) fn print(&mut self, with: PrintWith) {
        let opened = self.print_copy(with).and_then(|path| {
            // Tanpa shell, jadi nama berkas tidak pernah ditafsirkan sebagai perintah.
            std::process::Command::new("explorer.exe")
                .arg(&path)
                .spawn()
                .map_err(|e| e.to_string())
        });
        match opened {
            Ok(_) => self.toast("Dibuka di penampil PDF; cetak dari sana".into(), false),
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn app_shortcuts(&mut self, ctx: &egui::Context) {
        let command = |key| ctx.input(|i| i.modifiers.command && i.key_pressed(key));
        if command(Key::K) {
            self.open_app_form(AppForm::Palette {
                query: String::new(),
            });
        }
        if command(Key::Comma) {
            self.open_app_form(AppForm::Settings);
        }
        if command(Key::P) && !self.sizes.is_empty() {
            self.open_print();
        }
        if ctx.input(|i| !i.modifiers.command && i.key_pressed(Key::F1)) {
            self.open_app_form(AppForm::Shortcuts);
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            self.toggle_focus_mode();
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.drag_tool.take().is_some() {
                self.drag_from = None;
            } else if self.focus_mode {
                self.focus_mode = false;
            }
        }
    }

    pub(crate) fn app_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.app_form.take() else {
            return;
        };
        let open = match &mut form {
            AppForm::Settings => self.settings_form(ctx),
            AppForm::Palette { query } => self.palette_form(ctx, query),
            AppForm::Shortcuts => self.shortcuts_form(ctx),
            AppForm::Guide => guide_form(ctx),
            AppForm::DetectHistory => self.history_form(ctx),
            AppForm::Earthwork { message } => self.earthwork_form(ctx, message),
            AppForm::Slope(form) => self.slope_form(ctx, form),
            AppForm::Sign(form) => self.sign_form(ctx, form),
            AppForm::Align(form) => self.align_form(ctx, form),
            AppForm::ProgressTable(form) => self.progress_table_form(ctx, form),
            AppForm::Report { note, log, show } => self.report_form(ctx, note, log, show),
            AppForm::Print(print) => self.print_form(ctx, print),
        };
        // Dialog lain bisa dibuka dari dalam dialog ini.
        if open && self.app_form.is_none() {
            self.app_form = Some(form);
        }
    }

    fn settings_form(&mut self, ctx: &egui::Context) -> bool {
        let mut look = self.ribbon.settings.theme;
        let mut start = self.ribbon.settings.start_mode;
        let before = (look, start);
        let motion_before = self.ribbon.settings.reduce_motion;
        let loupe_before = !self.ribbon.settings.loupe_off;
        let mut loupe = loupe_before;
        let hint_before = !self.ribbon.settings.scale_hint_off;
        let mut hint = hint_before;
        let mut reduce = match motion_before {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        };
        let (mut done, mut naming, mut help) = (false, false, false);
        let mut files: Option<bool> = None;
        let mut check_now = false;
        let update_before = !self.ribbon.settings.no_update_check;
        let mut update_on = update_before;
        let has_document = self.project.is_some();
        let tab_key = egui::Id::NULL.with("pengaturan-tab");
        let mut tab: usize = ctx.data(|d| d.get_temp(tab_key)).unwrap_or(0);
        let response = dialog::show(ctx, "pengaturan", Size::Table, "Pengaturan", |ui| {
            // Garis di bawah judul, dari tepi ke tepi dialog.
            let rule = ui.max_rect();
            let y = ui.cursor().top() + crate::theme::tokens::SPACE_1;
            ui.painter().hline(
                rule.left() - crate::theme::tokens::SPACE_4
                    ..=rule.right() + crate::theme::tokens::SPACE_4,
                y,
                Stroke::new(1.0, crate::theme::color(crate::theme::palette(ctx).line)),
            );
            ui.add_space(crate::theme::tokens::SPACE_3);
            let nav_width = 148.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::SPACE_4;
                ui.allocate_ui_with_layout(
                    egui::vec2(nav_width, 384.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = tokens::SPACE_1;
                        for (i, name) in ["Umum", "Tampilan", "Takeoff", "Pintasan"]
                            .into_iter()
                            .enumerate()
                        {
                            if dialog::nav_item(ui, name, tab == i, nav_width).clicked() {
                                tab = i;
                            }
                        }
                    },
                );
                let (line, _) =
                    ui.allocate_exact_size(egui::vec2(1.0, 384.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    line,
                    0.0,
                    crate::theme::color(crate::theme::palette(ctx).line),
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 384.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| match tab {
                        0 => {
                            dialog::text(ui, "Mode saat PDF dibuka");
                            let modes =
                                [(0, "Tetap"), (1, "Baca"), (2, "Edit"), (3, "Engineering")];
                            dialog::choices(ui, &mut start, &modes);
                            ui.add_enabled_ui(has_document, |ui| {
                                naming = dialog::wide_button(
                                    ui,
                                    Button::Plain,
                                    "Nama ekspor…",
                                    ui.available_width(),
                                )
                                .clicked();
                            });
                            if !has_document {
                                dialog::caption(ui, "Nama ekspor aktif setelah dokumen dibuka.");
                            }
                            ui.add_space(tokens::SPACE_2);
                            dialog::text(ui, "Tipe berkas");
                            let width = ui.available_width();
                            if dialog::wide_button(
                                ui,
                                Button::Plain,
                                "Daftarkan ikon dan Buka dengan",
                                width,
                            )
                            .clicked()
                            {
                                files = Some(true);
                            }
                            if dialog::wide_button(
                                ui,
                                Button::Plain,
                                "Pilih aplikasi bawaan PDF…",
                                width,
                            )
                            .clicked()
                            {
                                files = Some(false);
                            }
                            dialog::caption(
                                ui,
                                "Windows menyerahkan pilihan aplikasi bawaan PDF kepada Anda.",
                            );
                            ui.add_space(tokens::SPACE_2);
                            dialog::text(ui, "Pembaruan");
                            dialog::check(ui, &mut update_on, "Periksa pembaruan saat PDFKill dibuka");
                            check_now = dialog::wide_button(
                                ui,
                                Button::Plain,
                                "Periksa pembaruan sekarang",
                                ui.available_width(),
                            )
                            .clicked();
                            dialog::caption(
                                ui,
                                &format!(
                                    "Versi sekarang {}. Hanya nomor versi yang dikirim saat memeriksa.",
                                    crate::pdfkill_updater::current()
                                ),
                            );
                        }
                        1 => {
                            dialog::text(ui, "Tema");
                            let themes = [(0, "Ikuti Windows"), (1, "Terang"), (2, "Gelap")];
                            dialog::choices(ui, &mut look, &themes);
                            dialog::text(ui, "Gerak");
                            let motions = [(0, "Ikuti Windows"), (1, "Kurangi"), (2, "Biasa")];
                            dialog::choices(ui, &mut reduce, &motions);
                        }
                        2 => {
                            dialog::check(ui, &mut loupe, "Kaca pembesar saat menaruh titik");
                            dialog::check(
                                ui,
                                &mut hint,
                                "Ingatkan bila skala halaman belum diatur",
                            );
                        }
                        _ => {
                            dialog::text(ui, "Ubah huruf pintasan alat Engineering.");
                            help = dialog::wide_button(
                                ui,
                                Button::Plain,
                                "Atur pintasan…",
                                ui.available_width(),
                            )
                            .clicked();
                        }
                    },
                );
            });
            dialog::footer(
                ui,
                |_| {},
                |ui| done = dialog::button(ui, Button::Primary, "Selesai").clicked(),
            );
        });
        ctx.data_mut(|d| d.insert_temp(tab_key, tab));
        match files {
            Some(true) => {
                let result = std::env::current_exe()
                    .map_err(|e| e.to_string())
                    .and_then(|exe| crate::file_types::register(&exe));
                self.toast(
                    match result {
                        Ok(()) => "Ikon dan Buka dengan PDFKill terdaftar".into(),
                        Err(error) => error,
                    },
                    false,
                );
            }
            Some(false) => crate::file_types::open_default_apps(),
            None => {}
        }
        let chosen = match reduce {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        };
        if update_on != update_before {
            self.ribbon.set_update_check(update_on);
        }
        if check_now {
            crate::pdfkill_updater::start_check(ctx, true);
        }
        if hint != hint_before {
            self.ribbon.set_scale_hint(hint);
        }
        if loupe != loupe_before {
            self.ribbon.set_loupe(loupe);
        }
        if chosen != motion_before {
            self.ribbon.set_reduce_motion(chosen);
            motion::apply(ctx, chosen);
        }
        if (look, start) != before {
            self.ribbon.set_preferences(look, start);
            theme::set_preference(ctx, look);
        }
        if naming {
            self.open_naming();
            return false;
        }
        if help {
            self.open_app_form(AppForm::Shortcuts);
            return false;
        }
        !(done || response.should_close())
    }

    fn palette_form(&mut self, ctx: &egui::Context, query: &mut String) -> bool {
        let has_document = !self.sizes.is_empty();
        let found: Vec<(&str, Mode, Action)> = palette_entries()
            .into_iter()
            .filter(|(label, _, _)| palette_matches(label, query))
            .collect();
        let mut chosen = None;
        let response = dialog::show(ctx, "palet", Size::Medium, "Palet perintah", |ui| {
            let field = dialog::wide_field(ui, query, "Ketik nama alat, lalu Enter");
            dialog::autofocus(ui, &field);
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            if !has_document {
                dialog::caption(ui, "Buka dokumen dulu.");
            }
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for (i, &(label, mode, action)) in found.iter().enumerate() {
                        let text = format!("{label}  ·  {mode:?}");
                        let row =
                            ui.add_enabled(has_document, egui::Button::new(text).frame(false));
                        if row.clicked() || (i == 0 && enter && has_document) {
                            chosen = Some((mode, action));
                        }
                    }
                });
        });
        if let Some((mode, action)) = chosen {
            self.set_mode(mode);
            self.run(ctx, action);
            return false;
        }
        !response.should_close()
    }
}

impl Viewer {
    /// Data teknis untuk laporan masalah. Sengaja tanpa nama berkas, jalur, dan isi dokumen.
    fn report_text(&self, note: &str) -> String {
        let pages = self.sizes.len();
        let work = self.project.as_ref().map_or_else(
            || "tidak ada dokumen".to_owned(),
            |p| {
                format!(
                    "{} item takeoff, {} ukuran, {} penanda progres, {} lembar bernama",
                    p.takeoff.data.items.len(),
                    p.takeoff.data.measures.len(),
                    p.progress.data.items.len(),
                    p.sheets.sheets.len()
                )
            },
        );
        format!(
            "PDFKill Rust {}
Sistem: {} {}
Mode: {:?}
Halaman: {pages}
Zoom: {:.0}%
Isi proyek: {work}

Catatan:
{}
",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.mode,
            self.zoom * 100.0,
            note.trim()
        )
    }

    fn report_form(
        &mut self,
        ctx: &egui::Context,
        note: &mut String,
        log: &mut bool,
        show: &mut bool,
    ) -> bool {
        let (mut copy, mut close) = (false, false);
        let technical = self.report_text("");
        let response = dialog::show(
            ctx,
            "laporkan-masalah",
            Size::Medium,
            "Laporkan masalah",
            |ui| {
                dialog::text(
                    ui,
                    "Ceritakan yang terjadi. Isi dokumen tidak pernah ikut dikirim.",
                );
                ui.add(
                    egui::TextEdit::multiline(note)
                        .hint_text("Apa yang sedang Anda lakukan saat masalah muncul?")
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                dialog::check(ui, log, "Sertakan log aplikasi (tanpa isi dokumen)");
                if dialog::wide_button(
                    ui,
                    Button::Plain,
                    if *show {
                        "Sembunyikan log"
                    } else {
                        "Lihat log"
                    },
                    ui.available_width(),
                )
                .clicked()
                {
                    *show = !*show;
                }
                if *show {
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| dialog::caption(ui, &technical));
                }
                let (no, yes) = dialog::actions(ui, "Batal", ("Salin laporan", true));
                close = no;
                copy = yes;
            },
        );
        if copy {
            let text = if *log {
                self.report_text(note)
            } else {
                note.trim().to_owned()
            };
            ctx.copy_text(text);
            self.toast("Laporan disalin; tempel ke pesan Anda".into(), false);
            return false;
        }
        !(close || response.should_close())
    }
}

const GUIDE: [(&str, &[&str]); 4] = [
    (
        "Baca",
        &[
            "Buka PDF dengan Ctrl O atau seret berkasnya ke jendela.",
            "Roda tetikus menggulir, Ctrl + roda memperbesar, klik ganda roda pas lebar.",
            "Ctrl F mencari teks; pilih teks lalu Ctrl C menyalin.",
        ],
    ),
    (
        "Engineering: Takeoff",
        &[
            "Atur skala dulu: Siapkan > Kalibrasi, atau Deteksi skala di tab Otomatis.",
            "Pilih alat Ukur (Hitung, Garis, Luas), klik titik, Enter menutup gambar.",
            "Item dan totalnya ada di panel kanan; Laporan mengekspor ke Excel dan PDF.",
        ],
    ),
    (
        "Engineering: Progres",
        &[
            "Atur lembar dan tahap di tab Progres, lalu tandai elemen di gambar.",
            "Pilih elemen, beri tanggal per tahap; peta warna menunjukkan kemajuan.",
        ],
    ),
    (
        "Edit",
        &[
            "Susun halaman lewat panel kiri atau tab Halaman; hasilnya berkas baru.",
            "Operasi halaman di panel Halaman langsung berlaku dan bisa diurungkan (Ctrl Z); saat Simpan Anda memilih menimpa berkas asli atau simpan sebagai.",
        ],
    ),
];

fn guide_form(ctx: &egui::Context) -> bool {
    let mut close = false;
    let response = dialog::show(ctx, "panduan", Size::Medium, "Panduan singkat", |ui| {
        egui::ScrollArea::vertical()
            .max_height(380.0)
            .show(ui, |ui| {
                for (title, steps) in GUIDE {
                    ui.strong(title);
                    for step in steps {
                        dialog::text(ui, &format!("• {step}"));
                    }
                    ui.add_space(crate::theme::tokens::SPACE_2);
                }
            });
        dialog::footer(
            ui,
            |_| {},
            |ui| close = dialog::button(ui, Button::Primary, "Tutup").clicked(),
        );
    });
    !(close || response.should_close())
}

impl Viewer {
    /// Daftar pintasan; huruf alat Engineering bisa diubah (klik hurufnya, tekan huruf baru).
    fn shortcuts_form(&mut self, ctx: &egui::Context) -> bool {
        let (mut close, mut reset) = (false, false);
        let mut start = None;
        if let Some(index) = self.key_capture {
            // Esc membatalkan pengubahan, bukan menutup dialog.
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.key_capture = None;
            } else if let Some(key) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if !modifiers.any() => Some(*key),
                    _ => None,
                })
            }) {
                self.key_capture = None;
                if let Err(message) = self
                    .ribbon
                    .edit_tool_keys(|s| crate::keymap::assign(s, index, key))
                {
                    self.toast(message, false);
                }
            }
        }
        let capture = self.key_capture;
        let response = dialog::show(ctx, "pintasan", Size::Medium, "Pintasan", |ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for (row, (keys, what)) in SHORTCUTS.into_iter().enumerate() {
                        ui.horizontal(|ui| {
                            let (slot, _) = ui
                                .allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                            if let Some(icon) = SHORTCUT_ICONS[row] {
                                let ink = crate::theme::color(crate::theme::palette(ctx).text);
                                crate::icons::paint(ui, icon, slot, 20.0, ink);
                            }
                            ui.label(what);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    dialog::text(ui, keys);
                                },
                            );
                        });
                    }
                    ui.add_space(crate::theme::tokens::SPACE_2);
                    ui.strong("Huruf alat Engineering (klik untuk mengubah)");
                    for (index, (_, label, _, _)) in crate::keymap::TOOLS.iter().enumerate() {
                        ui.horizontal(|ui| {
                            dialog::text(ui, label);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let name = if capture == Some(index) {
                                        "tekan huruf…".to_owned()
                                    } else {
                                        crate::keymap::key_of(&self.ribbon.settings, index)
                                            .name()
                                            .to_owned()
                                    };
                                    if ui
                                        .add_sized([130.0, 22.0], egui::Button::new(name))
                                        .clicked()
                                    {
                                        start = Some(index);
                                    }
                                },
                            );
                        });
                    }
                });
            dialog::footer(
                ui,
                |ui| reset = dialog::button(ui, Button::Plain, "Kembalikan bawaan").clicked(),
                |ui| close = dialog::button(ui, Button::Primary, "Tutup").clicked(),
            );
        });
        if start.is_some() {
            self.key_capture = start;
        }
        if reset {
            self.ribbon.reset_tool_keys();
        }
        let done = close || (response.should_close() && self.key_capture.is_none());
        if done {
            self.key_capture = None;
        }
        !done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_and_palette() {
        let mut list = vec!["a", "b", "c"];
        remember(&mut list, "b", |e| *e == "b", 3);
        assert_eq!(list, ["b", "a", "c"]);
        remember(&mut list, "d", |e| *e == "d", 3);
        assert_eq!(list, ["d", "b", "a"]);

        let entries = palette_entries();
        assert!(entries.iter().any(|(l, _, _)| *l == "Kalibrasi skala"));
        assert!(entries.iter().any(|(l, _, _)| *l == "Watermark"));
        assert!(palette_matches("Kalibrasi skala", "skala kal"));
        assert!(!palette_matches("Kalibrasi skala", "watermark"));
    }
}
