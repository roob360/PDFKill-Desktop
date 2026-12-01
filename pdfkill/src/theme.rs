//! Tema terang dan gelap dari `desain/tokens.rs`, mengikuti tema sistem.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Shadow, Stroke};

#[allow(dead_code)]
#[path = "../../desain/tokens.rs"]
pub mod tokens;

pub fn color([r, g, b, a]: tokens::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Pilihan warna aksen: (nama, tema terang, tema gelap). Yang pertama bawaan desain.
/// Dibuat siap pakai agar tulisan di atasnya tetap terbaca.
const ACCENTS: [(&str, [u8; 3], [u8; 3]); 7] = [
    ("Merah", [229, 72, 77], [255, 99, 105]),
    ("Jingga", [183, 82, 8], [255, 146, 72]),
    ("Hijau", [28, 125, 69], [74, 201, 126]),
    ("Toska", [12, 118, 128], [56, 196, 204]),
    ("Ungu", [124, 77, 199], [170, 133, 240]),
    ("Grafit", [75, 80, 88], [176, 182, 190]),
    ("Biru", [24, 103, 192], [96, 165, 250]),
];

const fn tinted(base: tokens::Theme, [r, g, b]: [u8; 3]) -> tokens::Theme {
    tokens::Theme {
        accent: [r, g, b, 255],
        accent_soft: [r, g, b, base.accent_soft[3]],
        ..base
    }
}

const fn themed(base: tokens::Theme, dark: bool) -> [tokens::Theme; ACCENTS.len()] {
    let mut out = [base; ACCENTS.len()];
    let mut i = 0;
    while i < ACCENTS.len() {
        let tint = if dark { ACCENTS[i].2 } else { ACCENTS[i].1 };
        out[i] = tinted(base, tint);
        i += 1;
    }
    out
}

static LIGHTS: [tokens::Theme; ACCENTS.len()] = themed(tokens::LIGHT, false);
static DARKS: [tokens::Theme; ACCENTS.len()] = themed(tokens::DARK, true);

pub fn accent_names() -> impl Iterator<Item = &'static str> {
    ACCENTS.iter().map(|a| a.0)
}

fn accent_key() -> egui::Id {
    egui::Id::unique("warna-aksen")
}

fn accent_index(ctx: &egui::Context) -> usize {
    ctx.data(|d| d.get_temp::<usize>(accent_key())).unwrap_or(0)
}

pub fn accent_name(ctx: &egui::Context) -> &'static str {
    ACCENTS[accent_index(ctx)].0
}

/// Contoh warna sebuah pilihan menurut tema yang sedang aktif.
pub fn accent_swatch(ctx: &egui::Context, name: &str) -> Color32 {
    let found = ACCENTS.iter().find(|a| a.0 == name).unwrap_or(&ACCENTS[0]);
    let [r, g, b] = match ctx.theme() {
        egui::Theme::Light => found.1,
        egui::Theme::Dark => found.2,
    };
    Color32::from_rgb(r, g, b)
}

/// Pasang warna aksen; nama yang tidak dikenal kembali ke bawaan.
pub fn set_accent(ctx: &egui::Context, name: &str) {
    let index = ACCENTS.iter().position(|a| a.0 == name).unwrap_or(0);
    ctx.data_mut(|d| d.insert_temp(accent_key(), index));
    apply_visuals(ctx);
}

/// Warna elemen terpilih di gambar: biru, kecuali aksennya sendiri biru.
pub fn selection(ctx: &egui::Context) -> Color32 {
    if accent_name(ctx) == "Biru" {
        Color32::from_rgb(0xd1, 0x1d, 0x9b)
    } else {
        Color32::from_rgb(0x0a, 0x84, 0xff)
    }
}

pub fn palette(ctx: &egui::Context) -> &'static tokens::Theme {
    let index = accent_index(ctx);
    match ctx.theme() {
        egui::Theme::Light => &LIGHTS[index],
        egui::Theme::Dark => &DARKS[index],
    }
}

/// Huruf setengah tebal untuk judul.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("tebal".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Bayangan panel mengambang (tanpa blur latar).
pub fn shadow() -> Shadow {
    Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(32),
    }
}

/// Segoe UI dari sistem bila ada; kalau tidak, huruf bawaan egui.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let mut load = |name: &str, file: &str| {
        let data = std::fs::read(format!("C:/Windows/Fonts/{file}")).ok()?;
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_owned(data)));
        Some(name.to_owned())
    };
    let regular = load("segoe", "segoeui.ttf");
    let semibold = load("segoe-tebal", "seguisb.ttf");
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    if let Some(name) = regular {
        proportional.insert(0, name);
    }
    let mut bold = proportional.clone();
    if let Some(name) = semibold {
        bold.insert(0, name);
    }
    fonts
        .families
        .insert(FontFamily::Name("tebal".into()), bold);
    fonts
}

fn visuals(base: egui::Visuals, t: &tokens::Theme) -> egui::Visuals {
    let mut v = base;
    let radius = CornerRadius::same(tokens::RADIUS_CONTROL as u8);
    v.override_text_color = Some(color(t.text));
    v.panel_fill = color(t.surface);
    v.window_fill = color(t.surface);
    v.window_stroke = Stroke::new(1.0, color(t.line));
    v.window_corner_radius = CornerRadius::same(tokens::RADIUS_LG as u8);
    v.menu_corner_radius = CornerRadius::same(tokens::RADIUS_MENU as u8);
    v.window_shadow = shadow();
    v.popup_shadow = shadow();
    v.extreme_bg_color = color(t.surface_2);
    v.selection.bg_fill = color(t.accent_soft);
    v.selection.stroke = Stroke::new(1.0, color(t.accent));
    v.hyperlink_color = color(t.accent);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
        w.bg_stroke = Stroke::NONE;
    }
    v.widgets.inactive.weak_bg_fill = color(t.surface_2);
    v.widgets.hovered.weak_bg_fill = color(t.hover);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, color(t.line));
    v
}

fn apply_visuals(ctx: &egui::Context) {
    let index = accent_index(ctx);
    ctx.set_visuals_of(
        egui::Theme::Light,
        visuals(egui::Visuals::light(), &LIGHTS[index]),
    );
    ctx.set_visuals_of(
        egui::Theme::Dark,
        visuals(egui::Visuals::dark(), &DARKS[index]),
    );
}

pub fn install(ctx: &egui::Context) {
    // Untuk memeriksa tampilan: PDFKILL_TEMA=terang atau gelap mengalahkan tema sistem.
    match std::env::var("PDFKILL_TEMA").as_deref() {
        Ok("terang") => ctx.set_theme(egui::Theme::Light),
        Ok("gelap") => ctx.set_theme(egui::Theme::Dark),
        _ => {}
    }
    ctx.set_fonts(fonts());
    apply_visuals(ctx);
    // Ctrl +/- dipakai untuk zoom halaman, bukan memperbesar seluruh UI.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

/// 0 = ikuti Windows, 1 = terang, 2 = gelap. `PDFKILL_TEMA` tetap mengalahkan.
pub fn set_preference(ctx: &egui::Context, choice: u8) {
    if std::env::var_os("PDFKILL_TEMA").is_some() {
        return;
    }
    // Tes memakai tema bawaan alat uji.
    match choice {
        1 => ctx.set_theme(egui::Theme::Light),
        2 => ctx.set_theme(egui::Theme::Dark),
        _ if cfg!(test) => {}
        _ => ctx.set_theme(egui::ThemePreference::System),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kontras menurut WCAG.
    fn contrast(a: [u8; 4], b: [u8; 4]) -> f64 {
        let light = |c: [u8; 4]| {
            let part = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2])
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_accent_is_readable() {
        assert_eq!(
            LIGHTS[0].accent,
            tokens::LIGHT.accent,
            "bawaan sesuai desain"
        );
        assert_eq!(DARKS[0].accent, tokens::DARK.accent);
        for (i, (name, ..)) in ACCENTS.iter().enumerate() {
            for theme in [&LIGHTS[i], &DARKS[i]] {
                let ratio = contrast(theme.accent, theme.on_accent);
                assert!(ratio >= 3.5, "{name}: {ratio:.2}");
                let on_surface = contrast(theme.accent, theme.surface);
                assert!(on_surface >= 3.5, "{name} di panel: {on_surface:.2}");
            }
        }
    }

    #[test]
    fn accent_follows_choice() {
        let ctx = egui::Context::default();
        assert_eq!(accent_name(&ctx), "Merah");
        let blue = selection(&ctx);
        set_accent(&ctx, "Biru");
        assert_eq!(accent_name(&ctx), "Biru");
        assert_ne!(selection(&ctx), blue);
        assert_ne!(palette(&ctx).accent, tokens::LIGHT.accent);
        set_accent(&ctx, "tidak ada");
        assert_eq!(accent_name(&ctx), "Merah");
    }

    #[test]
    fn body_text_is_readable() {
        for theme in [&tokens::LIGHT, &tokens::DARK] {
            for background in [theme.surface, theme.surface_2, theme.canvas] {
                let main = contrast(theme.text, background);
                assert!(main >= 7.0, "teks utama {main:.2}");
                let second = contrast(theme.text_2, background);
                assert!(second >= 4.5, "teks redup {second:.2}");
            }
        }
    }
}
