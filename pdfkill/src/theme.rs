//! Tema terang dan gelap dari `desain/tokens.rs`, mengikuti tema sistem.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontFamily, FontId, Shadow, Stroke};

#[allow(dead_code)]
#[path = "../../desain/tokens.rs"]
pub mod tokens;

pub fn color([r, g, b, a]: tokens::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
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

pub fn install(ctx: &egui::Context) {
    // Untuk memeriksa tampilan: PDFKILL_TEMA=terang atau gelap mengalahkan tema sistem.
    match std::env::var("PDFKILL_TEMA").as_deref() {
        Ok("terang") => ctx.set_theme(egui::Theme::Light),
        Ok("gelap") => ctx.set_theme(egui::Theme::Dark),
        _ => {}
    }
    ctx.set_fonts(fonts());
    ctx.set_visuals_of(
        egui::Theme::Light,
        visuals(egui::Visuals::light(), &tokens::LIGHT),
    );
    ctx.set_visuals_of(
        egui::Theme::Dark,
        visuals(egui::Visuals::dark(), &tokens::DARK),
    );
    // Ctrl +/- dipakai untuk zoom halaman, bukan memperbesar seluruh UI.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}
