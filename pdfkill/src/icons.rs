//! Ikon SVG dari `desain/icons/`, digambar putih lalu diwarnai sesuai tema.

use eframe::egui::{self, Color32, Rect, Sense, Ui, Vec2, vec2};

use crate::theme::{color, palette, tokens};

macro_rules! icons {
    ($($variant:ident = $file:literal,)*) => {
        #[derive(Clone, Copy, Debug)]
        pub enum Icon { $($variant,)* }

        impl Icon {
            fn source(self) -> (&'static str, &'static str) {
                match self {
                    $(Icon::$variant => (
                        concat!("bytes://", $file, ".svg"),
                        include_str!(concat!("../../desain/icons/", $file, ".svg")),
                    ),)*
                }
            }

            #[cfg(test)]
            const ALL: &[Icon] = &[$(Icon::$variant,)*];
        }
    };
}

icons! {
    Gear = "gear",
    Info = "info",
    Look = "look",
    Minus = "minus",
    Open = "open",
    PanelLeft = "panelleft",
    PanelRight = "panelright",
    Pen = "pen",
    Plus = "plus",
    Print = "print",
    Save = "save",
    SaveAs = "saveas",
    Scale = "scale",
    Search = "search",
    Snap = "snap",
    Close = "tabclose",
}

fn white(svg: &str) -> Vec<u8> {
    svg.replace("currentColor", "#ffffff").into_bytes()
}

/// Gambar ikon di tengah `rect`.
pub fn paint(ui: &Ui, icon: Icon, rect: Rect, size: f32, tint: Color32) {
    let (uri, svg) = icon.source();
    egui::Image::from_bytes(uri, white(svg))
        .tint(tint)
        .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(size)));
}

/// Tombol ikon 32x32. `enabled = false` untuk fitur yang belum ada.
pub fn button(ui: &mut Ui, icon: Icon, hint: &str, active: bool, enabled: bool) -> egui::Response {
    let t = palette(ui.ctx());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let side = tokens::CONTROL_MD;
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), sense);
    let (fill, tint) = if !enabled {
        (Color32::TRANSPARENT, color(t.text_2).gamma_multiply(0.45))
    } else if active {
        (color(t.accent_soft), color(t.accent))
    } else if response.hovered() {
        (color(t.hover), color(t.text))
    } else {
        (Color32::TRANSPARENT, color(t.text))
    };
    ui.painter().rect_filled(rect, tokens::RADIUS_CONTROL, fill);
    paint(ui, icon, rect, 18.0, tint);
    response.on_hover_text(hint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_uses_current_color() {
        for &icon in Icon::ALL {
            let (_, svg) = icon.source();
            assert!(svg.contains("currentColor"), "{icon:?}");
        }
    }
}
