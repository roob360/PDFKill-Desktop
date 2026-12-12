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
    Angle = "angle",
    Arc = "arc",
    Arrow = "arrow",
    Area = "area",
    Assembly = "assembly",
    Blank = "blank",
    Bookmark = "bookmark",
    Calendar = "calendar",
    CalendarEdit = "calendaredit",
    CalendarFilter = "calfilter",
    Check = "check",
    Chevron = "chevron",
    Circle = "circle",
    Cloud = "cloud",
    Compare = "compare",
    Compress = "compress",
    CopyTable = "copytable",
    Count = "count",
    Crop = "crop",
    CropPage = "croppage",
    Crosshair = "crosshair",
    Csv = "csv",
    CutFill = "cutfill",
    Deduct = "deduct",
    Delete = "delete",
    Deskew = "deskew",
    Diameter = "diameter",
    Dimension = "dimension",
    Duplicate = "duplicate",
    Estimate = "estimate",
    Excel = "excel",
    Extents = "extents",
    Extract = "extract",
    Eye = "eye",
    EyeOff = "eyeoff",
    Form = "form",
    Fullscreen = "fullscreen",
    Gear = "gear",
    Grid = "grid",
    Hand = "hand",
    Header = "header",
    Highlight = "highlight",
    Image = "image",
    ImageCopy = "imagecopy",
    ImageSave = "imagesave",
    Info = "info",
    InsertImage = "insertimage",
    InsertPdf = "insertpdf",
    Comments = "komentar",
    Layers = "layers",
    Library = "library",
    Line = "line",
    Linear = "linear",
    Lock = "lock",
    Look = "look",
    Merge = "merge",
    Minus = "minus",
    MoveIn = "movein",
    Note = "note",
    Ocr = "ocr",
    OcrAll = "ocrall",
    Open = "open",
    Oval = "oval",
    Overlay = "overlaydisc",
    PageNumber = "pagenum",
    PanelLeft = "panelleft",
    PanelRight = "panelright",
    Pattern = "pattern",
    PdfMarkup = "pdfmarkup",
    Pen = "pen",
    Perspective = "perspective",
    Pin = "pin",
    Plus = "plus",
    Print = "print",
    RasterLayer = "rasterlayer",
    Ratio = "ratio",
    Radius = "radius",
    Rectangle = "rect",
    Redo = "redo",
    Report = "report",
    RotateRight = "rotr",
    RotateLeft = "rotl",
    Ruler = "ruler",
    Save = "save",
    SaveAs = "saveas",
    SaveBox = "savebox",
    Scale = "scale",
    Search = "search",
    Segment = "segment",
    Select = "select",
    Sign = "sign",
    Slope = "slope",
    Snap = "snap",
    SplitTag = "splittag",
    StageTable = "stagetable",
    Stamp = "stamp",
    Swatch = "swatch",
    Ortho = "ortho",
    Polar = "polar",
    TabNext = "tabnext",
    TabPrev = "tabprev",
    ViewPage = "viewpage",
    ViewScroll = "viewscroll",
    ViewTwo = "viewtwo",
    Tag = "tag",
    TagDistance = "tagdist",
    Text = "text",
    Close = "tabclose",
    Cross = "close",
    Strike = "strike",
    Underline = "underline",
    Undo = "undo",
    Vectorize = "vectorize",
    Verify = "verify",
    Watermark = "watermark",
    ZoomArea = "zoomarea",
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

/// Sama seperti `paint`, diputar searah jarum jam sebesar `angle` radian.
pub fn paint_rotated(ui: &Ui, icon: Icon, rect: Rect, size: f32, tint: Color32, angle: f32) {
    let (uri, svg) = icon.source();
    egui::Image::from_bytes(uri, white(svg))
        .tint(tint)
        .rotate(angle, Vec2::splat(0.5))
        .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(size)));
}

/// Tombol ikon 32x32. `enabled = false` untuk fitur yang belum ada.
pub fn button(ui: &mut Ui, icon: Icon, hint: &str, active: bool, enabled: bool) -> egui::Response {
    sized_button(ui, tokens::CONTROL_MD, icon, hint, active, enabled)
}

pub fn sized_button(
    ui: &mut Ui,
    side: f32,
    icon: Icon,
    hint: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let t = palette(ui.ctx());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, hint));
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
