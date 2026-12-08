//! Komponen bersama semua dialog: bingkai, judul, tombol, isian, dan baris tombol bawah.
//! Mengikuti halaman desain "8 Dialog".

use eframe::egui::{
    self, Align, CornerRadius, FontId, Frame, Layout, Margin, RichText, Stroke, TextEdit, Ui,
    Widget, vec2,
};

use crate::theme::{self, color, palette, tokens};

const BUTTON_MIN: f32 = 88.0;
/// Cukup untuk "Buang"; semua tombol baris jadi selebar ini.
pub const ROW_BUTTON_MIN: f32 = 64.0;
const BUTTON_PAD: f32 = 14.0;
/// Lebar kolom label pada dialog formulir.
pub const LABEL_WIDTH: f32 = 160.0;

/// Lebar dialog yang dipakai.
#[derive(Clone, Copy)]
pub enum Size {
    Small,
    Medium,
    /// Dialog berisi tabel.
    Table,
    /// Pratinjau besar di kiri dan opsi di kanan (Cetak).
    Wide,
}

impl Size {
    pub fn width(self) -> f32 {
        match self {
            Size::Small => 380.0,
            Size::Medium => 440.0,
            Size::Table => 624.0,
            Size::Wide => 960.0,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Kind {
    /// Tindakan utama.
    Primary,
    /// Tombol biasa di dalam isi dialog.
    Plain,
    /// Tanpa latar, mis. "Batal".
    Text,
    /// Membuang data.
    Danger,
}

pub fn show<T>(
    ctx: &egui::Context,
    id: &'static str,
    size: Size,
    title: &str,
    content: impl FnOnce(&mut Ui) -> T,
) -> egui::ModalResponse<T> {
    let t = palette(ctx);
    let pad = tokens::SPACE_4;
    let frame = Frame::new()
        .fill(color(t.surface))
        .stroke(Stroke::new(1.0, color(t.line)))
        .corner_radius(CornerRadius::same(tokens::RADIUS_LG as u8))
        .shadow(theme::shadow())
        .inner_margin(Margin::same(pad as i8));
    egui::Modal::new(egui::Id::unique(id))
        .frame(frame)
        .backdrop_color(color(t.scrim))
        .show(ctx, |ui| {
            // Lebar desain sudah termasuk jarak dalam dan garis tepi.
            // Jendela sempit (minimum 900): dialog lebar menyesuaikan.
            let width = size
                .width()
                .min(ctx.content_rect().width() - 2.0 * tokens::SPACE_4);
            ui.set_width(width - 2.0 * (pad + 1.0));
            ui.spacing_mut().item_spacing = vec2(tokens::SPACE_2, tokens::SPACE_2);
            ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
            ui.label(RichText::new(title).font(theme::strong(tokens::FONT_HEADING)));
            ui.add_space(tokens::SPACE_2);
            content(ui)
        })
}

/// Kalimat penjelas berwarna redup.
pub fn text(ui: &mut Ui, text: &str) {
    let tint = color(palette(ui.ctx()).text_2);
    ui.label(RichText::new(text).color(tint));
}

pub fn caption(ui: &mut Ui, text: &str) {
    let tint = color(palette(ui.ctx()).text_2);
    ui.label(RichText::new(text).color(tint).size(tokens::FONT_CAPTION));
}

/// Baris navigasi samping (tinggi 32, sudut 8); yang terpilih berlatar aksen lembut.
pub fn nav_item(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let t = palette(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, tokens::CONTROL_MD), egui::Sense::click());
    let radius = CornerRadius::same(tokens::RADIUS_CONTROL as u8);
    if selected {
        ui.painter().rect_filled(rect, radius, color(t.accent_soft));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, color(t.hover));
    }
    let font = FontId::proportional(tokens::FONT_BODY);
    ui.painter().text(
        rect.left_center() + vec2(tokens::SPACE_3, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        color(if selected { t.accent } else { t.text }),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Kotak `surface_2` berisi keterangan panjang (mis. daftar lisensi), sudut 8.
pub fn note_box(ui: &mut Ui, text: &str) {
    let t = palette(ui.ctx());
    egui::Frame::new()
        .fill(color(t.surface_2))
        .corner_radius(CornerRadius::same(tokens::RADIUS_CONTROL as u8))
        .inner_margin(tokens::SPACE_3)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(color(t.text_2)));
        });
}

/// Banner peringatan desain: latar `warning_soft`, titik `warning`, tulisan `warning_text`.
pub fn warning(ui: &mut Ui, text: &str) {
    let t = palette(ui.ctx());
    egui::Frame::new()
        .fill(color(t.warning_soft))
        .corner_radius(CornerRadius::same(tokens::RADIUS_CONTROL as u8))
        .inner_margin(tokens::SPACE_3)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 4.0, color(t.warning));
                ui.add(egui::Label::new(RichText::new(text).color(color(t.warning_text))).wrap());
            });
        });
}

/// Pesan galat isian; tidak memakan tempat bila kosong.
pub fn error(ui: &mut Ui, text: &str) {
    if !text.is_empty() {
        let tint = color(palette(ui.ctx()).danger);
        ui.label(RichText::new(text).color(tint));
    }
}

/// Tombol beserta ukurannya; dipasang dengan `add_sized` agar tulisannya di tengah.
fn sized_button(
    ui: &Ui,
    kind: Kind,
    label: &str,
    min_width: f32,
) -> (egui::Vec2, egui::Button<'static>) {
    let t = palette(ui.ctx());
    let font = FontId::proportional(tokens::FONT_LABEL);
    let ink = color(match kind {
        Kind::Primary | Kind::Danger => t.on_accent,
        Kind::Plain | Kind::Text => t.text,
    });
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), ink)
        .size()
        .x;
    let size = vec2(
        (text_width + 2.0 * BUTTON_PAD).ceil().max(min_width),
        tokens::CONTROL_MD,
    );
    let button = egui::Button::new(RichText::new(label.to_owned()).font(font).color(ink))
        .min_size(size)
        .corner_radius(CornerRadius::same(tokens::RADIUS_CONTROL as u8));
    let button = match kind {
        Kind::Primary => button.fill(color(t.accent)),
        Kind::Danger => button.fill(color(t.danger)),
        Kind::Plain => button,
        Kind::Text => button.frame_when_inactive(false),
    };
    (size, button)
}

fn footer_key(name: &str) -> egui::Id {
    egui::Id::NULL.with(("kaki-dialog", name))
}

/// Tombol dialog: tinggi 32, lebar minimum 88. Di dalam `footer` semua tombol dibagi rata.
pub fn button(ui: &mut Ui, kind: Kind, label: &str) -> egui::Response {
    if let Some(width) = ui.data(|d| d.get_temp::<f32>(footer_key("lebar"))) {
        ui.data_mut(|d| *d.get_temp_mut_or_default::<usize>(footer_key("hitung")) += 1);
        let kind = if matches!(kind, Kind::Text) {
            Kind::Plain
        } else {
            kind
        };
        return wide_button(ui, kind, label, width);
    }
    let (size, button) = sized_button(ui, kind, label, BUTTON_MIN);
    ui.add_sized(size, button)
}

/// Satu tombol dengan lebar tetap, untuk deretan yang dibagi rata.
pub fn wide_button(ui: &mut Ui, kind: Kind, label: &str, width: f32) -> egui::Response {
    let size = vec2(width, tokens::CONTROL_MD);
    let (_, button) = sized_button(ui, kind, label, width);
    // Lebar tetap menang atas lebar teks, supaya deretan tidak melebar keluar panel.
    ui.add_sized(size, button.min_size(size))
}

/// Dua tombol sebaris dibagi rata selebar ruang yang ada; kiri tindakan utama.
/// Mengembalikan (kiri diklik, kanan diklik).
pub fn pair(ui: &mut Ui, left: (&str, bool), right: (&str, bool)) -> (bool, bool) {
    pair_of(ui, [Kind::Primary, Kind::Plain], left, right)
}

/// Tombol dialog dibagi rata: batal di kiri, tindakan utama di kanan.
/// Mengembalikan (batal diklik, utama diklik).
pub fn actions(ui: &mut Ui, cancel: &str, ok: (&str, bool)) -> (bool, bool) {
    pair_of(ui, [Kind::Plain, Kind::Primary], (cancel, true), ok)
}

/// Seperti `pair`, tetapi keduanya tombol biasa (mis. "Beri nama" | "Hapus penanda").
pub fn pair_plain(ui: &mut Ui, left: (&str, bool), right: (&str, bool)) -> (bool, bool) {
    pair_of(ui, [Kind::Plain, Kind::Plain], left, right)
}

/// Pasangan dengan tindakan membuang di kiri.
pub fn pair_danger(ui: &mut Ui, left: (&str, bool), right: (&str, bool)) -> (bool, bool) {
    pair_of(ui, [Kind::Danger, Kind::Plain], left, right)
}

fn pair_of(ui: &mut Ui, kinds: [Kind; 2], left: (&str, bool), right: (&str, bool)) -> (bool, bool) {
    let width = (ui.available_width() - tokens::SPACE_2) / 2.0;
    let mut clicked = (false, false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
        for (i, (label, enabled)) in [left, right].into_iter().enumerate() {
            let (_, button) = sized_button(ui, kinds[i], label, width);
            let size = vec2(width, tokens::CONTROL_MD);
            let hit = ui
                .add_enabled_ui(enabled, |ui| ui.add_sized(size, button))
                .inner;
            if i == 0 {
                clicked.0 = hit.clicked();
            } else {
                clicked.1 = hit.clicked();
            }
        }
    });
    clicked
}

/// Tombol di baris daftar: tinggi sama, lebar minimum lebih kecil.
pub fn row_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let (size, button) = sized_button(ui, Kind::Plain, label, ROW_BUTTON_MIN);
    ui.add_enabled_ui(enabled, |ui| ui.add_sized(size, button))
        .inner
}

/// Kotak centang 16 px berlatar aksen saat dicentang.
pub fn check(ui: &mut Ui, value: &mut bool, label: &str) -> egui::Response {
    let t = palette(ui.ctx());
    let on = *value;
    ui.scope(|ui| {
        ui.spacing_mut().icon_width = 16.0;
        ui.spacing_mut().icon_width_inner = 10.0;
        let widgets = &mut ui.visuals_mut().widgets;
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            widget.bg_fill = color(if on { t.accent } else { t.surface });
            widget.bg_stroke = Stroke::new(1.0, color(if on { t.accent } else { t.line }));
            widget.fg_stroke = Stroke::new(1.5, color(t.on_accent));
            widget.corner_radius = CornerRadius::same(4);
        }
        ui.checkbox(value, label)
    })
    .inner
}

/// Segmen desain: jalur `surface_2` setinggi 32, sudut 8; segmen 28 sama lebar, sudut 6,
/// yang terpilih putih (`surface`) bertulisan tebal, sisanya redup.
pub fn choices<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    let t = palette(ui.ctx());
    let (track, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), tokens::CONTROL_MD),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(
        track,
        CornerRadius::same(tokens::RADIUS_CONTROL as u8),
        color(t.surface_2),
    );
    let width = track.width() / options.len() as f32;
    for (i, &(option, label)) in options.iter().enumerate() {
        let rect = egui::Rect::from_min_size(
            track.min + vec2(width * i as f32, 2.0),
            vec2(width, tokens::CONTROL_MD - 4.0),
        );
        let response = ui
            .interact(
                rect,
                ui.make_persistent_id(("segmen", track.min.y as i32, i)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *value == option;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, selected, label.to_owned())
        });
        let radius = CornerRadius::same(6);
        if selected {
            ui.painter().rect_filled(rect, radius, color(t.surface));
        } else if response.hovered() {
            ui.painter().rect_filled(rect, radius, color(t.hover));
        }
        let font = if selected {
            crate::theme::strong(tokens::FONT_LABEL)
        } else {
            FontId::proportional(tokens::FONT_LABEL)
        };
        let ink = color(if selected { t.text } else { t.text_2 });
        ui.painter()
            .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, ink);
        if response.clicked() {
            *value = option;
        }
    }
}

/// `Enter` menjalankan tindakan utama, kecuali fokus ada di tombol atau kontrol lain.
/// Panggil sesudah isian digambar (isian melepas fokus saat `Enter`).
pub fn enter(ui: &Ui) -> bool {
    ui.input(|i| i.key_pressed(egui::Key::Enter)) && ui.memory(|m| m.focused().is_none())
}

/// Fokuskan isian bila belum ada yang berfokus.
pub fn autofocus(ui: &Ui, field: &egui::Response) {
    if ui.memory(|m| m.focused().is_none()) {
        field.request_focus();
    }
}

/// Baris tombol bawah. `left` untuk tindakan tambahan; `right` diisi dari kanan,
/// jadi tindakan utama ditaruh lebih dulu.
pub fn footer(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.add_space(tokens::SPACE_3);
    let size = vec2(ui.available_width(), tokens::CONTROL_MD);
    // Jumlah tombol diketahui dari bingkai sebelumnya; tombol dibagi rata selebar dialog.
    let memory = ui.make_persistent_id("kaki-jumlah");
    let count = ui.data(|d| d.get_temp::<usize>(memory)).unwrap_or(1).max(1);
    let gap = tokens::SPACE_2;
    let width = ((ui.available_width() - gap * (count as f32 - 1.0)) / count as f32).floor();
    ui.data_mut(|d| {
        d.insert_temp(footer_key("lebar"), width);
        d.insert_temp(footer_key("hitung"), 0usize);
    });
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        left(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    let seen = ui
        .data(|d| d.get_temp::<usize>(footer_key("hitung")))
        .unwrap_or(0);
    ui.data_mut(|d| {
        d.remove::<f32>(footer_key("lebar"));
        d.insert_temp(memory, seen);
    });
    if seen != count && seen > 0 {
        ui.ctx().request_repaint();
    }
}

/// Isian satu baris setinggi 32. `width` boleh `f32::INFINITY`.
pub fn field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    input(ui, value, hint, width, false, None)
}

/// Isian sandi selebar dialog.
pub fn password_field(ui: &mut Ui, value: &mut String, hint: &str) -> egui::Response {
    input(ui, value, hint, f32::INFINITY, true, None)
}

/// Isian selebar panel yang id-nya tetap, agar pemanggil tahu apakah sedang diketik.
pub fn field_with_id(ui: &mut Ui, id: egui::Id, value: &mut String, hint: &str) -> egui::Response {
    input(ui, value, hint, f32::INFINITY, false, Some(id))
}

fn input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    secret: bool,
    id: Option<egui::Id>,
) -> egui::Response {
    let t = palette(ui.ctx());
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.extreme_bg_color = color(t.surface);
        for widget in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered] {
            widget.bg_stroke = Stroke::new(1.0, color(t.line));
        }
        let edit = TextEdit::singleline(value);
        let edit = match id {
            Some(id) => edit.id(id),
            None => edit,
        };
        edit.hint_text(hint)
            .password(secret)
            .desired_width(width)
            .min_size(vec2(0.0, tokens::CONTROL_MD))
            .align(egui::Align2::LEFT_CENTER)
            .margin(Margin::symmetric(tokens::SPACE_3 as i8, 0))
            .ui(ui)
    })
    .inner
}

/// Isian selebar dialog.
pub fn wide_field(ui: &mut Ui, value: &mut String, hint: &str) -> egui::Response {
    field(ui, value, hint, f32::INFINITY)
}

/// Satu baris formulir: label di kiri, isian di kanan. Label juga nama aksesnya.
pub fn form_row(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        let size = vec2(LABEL_WIDTH, tokens::CONTROL_MD);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(LABEL_WIDTH);
            text(ui, label);
        });
        wide_field(ui, value, "")
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
    });
}
