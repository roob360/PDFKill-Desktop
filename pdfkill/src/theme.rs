//! Tema terang dan gelap dari `desain/tokens.rs`, mengikuti tema sistem.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Shadow, Stroke};

#[allow(dead_code)]
#[path = "../../desain/tokens.rs"]
pub mod tokens;

pub fn color([r, g, b, a]: tokens::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Warna elemen terpilih di gambar: magenta, agar beda dari aksen biru.
pub fn selection(_: &egui::Context) -> Color32 {
    Color32::from_rgb(0xd1, 0x1d, 0x9b)
}

pub fn palette(ctx: &egui::Context) -> &'static tokens::Theme {
    match ctx.theme() {
        egui::Theme::Light => &tokens::LIGHT,
        egui::Theme::Dark => &tokens::DARK,
    }
}

/// Huruf setengah tebal untuk judul.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("tebal".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Potong `text` dari belakang dan beri "…" sampai muat dalam `max` titik.
pub fn ellipsize(ctx: &egui::Context, text: &str, font: FontId, max: f32) -> String {
    let width = |s: &str| {
        ctx.fonts_mut(|f| {
            f.layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
    };
    if width(text) <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cut: String = chars[..mid].iter().collect::<String>() + "…";
        if width(&cut) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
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
    // Cincin fokus papan ketik 2 px (egui memakai garis seleksi untuk fokus).
    v.selection.stroke = Stroke::new(2.0, color(t.accent));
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
    v.widgets.active.weak_bg_fill = color(t.pressed);
    v.widgets.active.bg_fill = color(t.pressed);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, color(t.line));
    v
}

fn apply_visuals(ctx: &egui::Context) {
    ctx.set_visuals_of(
        egui::Theme::Light,
        visuals(egui::Visuals::light(), &tokens::LIGHT),
    );
    ctx.set_visuals_of(
        egui::Theme::Dark,
        visuals(egui::Visuals::dark(), &tokens::DARK),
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
    // Tooltip muncul sesudah 500 ms (PANDUAN-DESAIN).
    ctx.all_styles_mut(|st| st.interaction.tooltip_delay = 0.5);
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

/// Logo Tebas (256 px) sebagai tekstur, dibuat sekali per jendela.
pub fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::NULL.with("logo-tebas");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let png = include_bytes!("../../desain/app-icon/256.png");
    let img = image::load_from_memory(png).expect("logo").to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let tex = ctx.load_texture("logo-tebas", color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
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
    fn accent_is_readable() {
        for theme in [&tokens::LIGHT, &tokens::DARK] {
            assert!(contrast(theme.accent, theme.on_accent) >= 3.5);
            assert!(contrast(theme.accent, theme.surface) >= 3.5);
        }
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
