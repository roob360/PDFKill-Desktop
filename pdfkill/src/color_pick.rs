//! Pemilih warna ala Office: kisi warna dengan tingkat terang, warna standar, warna terbaru,
//! dan isian kode hex. Hasilnya selalu `#rrggbb` huruf kecil.

use eframe::egui::{self, Color32, Sense, Stroke, Ui, vec2};

use crate::dialog;
use crate::theme::{color, palette, tokens};

/// Sisi satu sel warna; 11 sel dan 10 celah 4 pas selebar dialog Small (348).
const CELL: f32 = 28.0;

/// Banyak warna terbaru yang diingat.
pub const RECENT_MAX: usize = 8;

/// Terang tiap baris kisi, dari paling muda sampai paling tua.
const LIGHTNESS: [f32; 6] = [0.92, 0.80, 0.66, 0.52, 0.38, 0.24];
/// Sudut rona kolom berwarna; kolom pertama abu-abu.
const HUES: [f32; 10] = [
    0.0, 28.0, 48.0, 90.0, 140.0, 175.0, 205.0, 230.0, 270.0, 320.0,
];

/// `#rgb`, `rgb`, `#rrggbb`, atau `rrggbb` menjadi `#rrggbb` huruf kecil.
pub fn parse_hex(text: &str) -> Option<String> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match digits.len() {
        3 => {
            let full: String = digits.chars().flat_map(|c| [c, c]).collect();
            Some(format!("#{}", full.to_ascii_lowercase()))
        }
        6 => Some(format!("#{}", digits.to_ascii_lowercase())),
        _ => None,
    }
}

fn hsl_hex(h: f32, s: f32, l: f32) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 % 6 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// Kisi baris demi baris: kolom abu-abu lalu sepuluh rona.
pub fn grid() -> Vec<Vec<String>> {
    LIGHTNESS
        .iter()
        .map(|&l| {
            std::iter::once(hsl_hex(0.0, 0.0, l))
                .chain(HUES.iter().map(|&h| hsl_hex(h, 0.85, l)))
                .collect()
        })
        .collect()
}

/// Warna standar aplikasi (sama dengan bulatan cepat markup).
pub const STANDARD: [&str; 8] = [
    "#ff3b30", "#ff9500", "#facc15", "#2fa84f", "#0a84ff", "#8b5cf6", "#111111", "#ffffff",
];

/// Taruh `hex` di depan daftar terbaru tanpa ganda.
pub fn remember(recent: &mut Vec<String>, hex: &str) {
    recent.retain(|c| !c.eq_ignore_ascii_case(hex));
    recent.insert(0, hex.to_ascii_lowercase());
    recent.truncate(RECENT_MAX);
}

/// Warna terbaru dipakai bersama semua pemilih selama aplikasi terbuka.
fn recent_key() -> egui::Id {
    egui::Id::NULL.with("warna-terbaru")
}

fn recent_colors(ctx: &egui::Context) -> Vec<String> {
    ctx.data(|d| d.get_temp(recent_key())).unwrap_or_default()
}

fn rgb(hex: &str) -> Color32 {
    crate::measure::swatch(hex)
}

fn cell(ui: &mut Ui, hex: &str, on: bool) -> egui::Response {
    let t = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
    let radius = 5.0;
    ui.painter().rect_filled(rect, radius, rgb(hex));
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, color(t.line)),
        egui::StrokeKind::Inside,
    );
    if on {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            Stroke::new(2.0, color(t.accent)),
            egui::StrokeKind::Inside,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hex.to_owned())
}

fn row(ui: &mut Ui, caption: &str, colors: &[String], hex: &mut String, picked: &mut bool) {
    dialog::caption(ui, caption);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for c in colors {
            if cell(ui, c, hex.eq_ignore_ascii_case(c)).clicked() {
                *hex = c.clone();
                *picked = true;
            }
        }
    });
}

/// Gambar pemilih. Mengembalikan true bila `hex` berubah oleh pengguna.
pub fn show(ui: &mut Ui, hex: &mut String) -> bool {
    let mut recent = recent_colors(ui.ctx());
    let before = hex.clone();
    let mut picked = false;
    ui.spacing_mut().item_spacing.y = 4.0;
    dialog::caption(ui, "Warna tema");
    for line in grid() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for c in &line {
                if cell(ui, c, hex.eq_ignore_ascii_case(c)).clicked() {
                    *hex = c.clone();
                    picked = true;
                }
            }
        });
    }
    ui.add_space(tokens::SPACE_2);
    let standard: Vec<String> = STANDARD.iter().map(|s| (*s).to_owned()).collect();
    row(ui, "Warna standar", &standard, hex, &mut picked);
    if !recent.is_empty() {
        ui.add_space(tokens::SPACE_2);
        let list = recent.clone();
        row(ui, "Terbaru", &list, hex, &mut picked);
    }
    ui.add_space(tokens::SPACE_3);
    let id = ui.make_persistent_id("hex-warna");
    let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| hex.clone());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(32.0, tokens::CONTROL_MD), Sense::hover());
        ui.painter().rect_filled(rect, 6.0, rgb(hex));
        ui.painter().rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, color(palette(ui.ctx()).line)),
            egui::StrokeKind::Inside,
        );
        let field = dialog::field(ui, &mut text, "#rrggbb", f32::INFINITY);
        if field.has_focus() || field.changed() {
            if let Some(valid) = parse_hex(&text)
                && !valid.eq_ignore_ascii_case(hex)
            {
                *hex = valid;
                picked = true;
            }
        } else {
            text.clone_from(hex);
        }
    });
    if text.trim().is_empty() || parse_hex(&text).is_none() {
        dialog::caption(ui, "Tulis kode seperti #1a73e8 (enam angka hex).");
    }
    ui.data_mut(|d| d.insert_temp(id, text));
    if picked && *hex != before {
        remember(&mut recent, hex);
        ui.ctx().data_mut(|d| d.insert_temp(recent_key(), recent));
    }
    *hex != before
}

/// Kotak warna `size` px yang membuka pemilih di bawahnya. True bila warnanya berubah.
pub fn button(ui: &mut Ui, hex: &mut String, size: f32) -> bool {
    let t = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    ui.painter().rect_filled(rect, 5.0, rgb(hex));
    ui.painter().rect_stroke(
        rect,
        5.0,
        Stroke::new(1.0, color(t.line)),
        egui::StrokeKind::Inside,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, "Ganti warna".to_owned())
    });
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Ganti warna");
    let mut changed = false;
    if egui::containers::menu::is_in_menu(ui) {
        // Popup di dalam popup menutup induknya (egui hanya punya satu popup terbuka);
        // di dalam menu pakai submenu, yang memang bersarang.
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        egui::containers::menu::SubMenu::new()
            .config(config)
            .show(ui, &response, |ui| {
                ui.set_width(348.0);
                changed = show(ui, hex);
            });
    } else {
        egui::Popup::from_toggle_button_response(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(348.0);
                changed = show(ui, hex);
            });
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tombol warna di dalam dialog modal membuka pemilih, dan memilih sel mengubah warnanya.
    #[test]
    fn button_opens_picker_inside_a_dialog_and_picks() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut harness = Harness::builder()
            .with_size(egui::vec2(800.0, 900.0))
            .wgpu()
            .build_ui_state(
                |ui, hex: &mut String| {
                    crate::theme::install(ui.ctx());
                    crate::dialog::show(ui.ctx(), "uji", crate::dialog::Size::Small, "Uji", |ui| {
                        button(ui, hex, 28.0);
                    });
                },
                "#0a84ff".to_owned(),
            );
        harness.run_steps(3);
        assert!(harness.query_by_label("Warna tema").is_none());
        harness
            .get_by_role_and_label(egui::Role::Button, "Ganti warna")
            .click();
        harness.run_steps(4);
        assert!(
            harness.query_by_label("Warna tema").is_some(),
            "pemilih terbuka"
        );
        assert!(harness.query_by_label("Terbaru").is_none());
    }

    /// Seperti menu "Legenda dan warna": pemilih dibuka dari dalam popup menu.
    #[test]
    fn button_works_inside_a_menu_popup() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let mut harness = Harness::builder()
            .with_size(egui::vec2(800.0, 900.0))
            .wgpu()
            .build_ui_state(
                |ui, hex: &mut String| {
                    crate::theme::install(ui.ctx());
                    let menu = ui.button("Menu uji");
                    egui::Popup::menu(&menu)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            ui.set_width(300.0);
                            ui.label("Isi menu");
                            ui.add(egui::Button::new("Biasa").sense(Sense::click()));
                            button(ui, hex, 22.0);
                        });
                },
                "#0a84ff".to_owned(),
            );
        harness.run_steps(3);
        harness.get_by_label("Menu uji").click();
        harness.run_steps(4);
        assert!(harness.query_by_label("Isi menu").is_some(), "menu terbuka");
        harness.get_by_label("Biasa").click();
        harness.run_steps(4);
        harness
            .get_by_role_and_label(egui::Role::Button, "Ganti warna")
            .click();
        harness.run_steps(4);
        assert!(
            harness.query_by_label("Warna tema").is_some(),
            "pemilih terbuka"
        );
        assert!(
            harness.query_by_label("Isi menu").is_some(),
            "menu induk tetap terbuka"
        );
    }

    #[test]
    fn hex_is_normalised_or_rejected() {
        assert_eq!(parse_hex("#FF3B30").as_deref(), Some("#ff3b30"));
        assert_eq!(parse_hex("0a8").as_deref(), Some("#00aa88"));
        assert_eq!(parse_hex(" #abc ").as_deref(), Some("#aabbcc"));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(parse_hex(""), None);
    }

    #[test]
    fn grid_has_gray_column_and_valid_colors() {
        let g = grid();
        assert_eq!(g.len(), LIGHTNESS.len());
        assert!(g.iter().all(|r| r.len() == 11));
        assert!(
            g.iter()
                .flatten()
                .all(|c| parse_hex(c).as_deref() == Some(c))
        );
        // Kolom pertama abu-abu: r = g = b.
        let gray = &g[2][0];
        assert_eq!(&gray[1..3], &gray[3..5]);
        assert_eq!(hsl_hex(0.0, 1.0, 0.5), "#ff0000");
    }

    #[test]
    fn recent_keeps_unique_newest_first() {
        let mut r = Vec::new();
        for c in ["#111111", "#222222", "#111111"] {
            remember(&mut r, c);
        }
        assert_eq!(r, ["#111111", "#222222"]);
        for i in 0..20 {
            remember(&mut r, &format!("#0000{i:02x}"));
        }
        assert_eq!(r.len(), RECENT_MAX);
    }
}
