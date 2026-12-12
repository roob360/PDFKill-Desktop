//! Penempatan visual teks, gambar, dan tautan di kanvas: kotak yang diseret dan
//! ditarik sudutnya, lalu Tempatkan (Enter) atau Batal (Esc).
//! Rancangan: desain/penempatan/PDFKill-Penempatan.figcraft (Penempatan visual).

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::dialog::{self, Kind};
use crate::doc_tools::Insert;
use crate::measure::Projection;
use crate::theme::{self, color, palette};
use crate::viewer::Viewer;

const MM: f64 = 72.0 / 25.4;
const MIN: f64 = 8.0;
const HANDLE: f32 = 6.0;

/// Kotak yang sedang ditempatkan; koordinat titik halaman, asal kiri atas.
pub struct Placement {
    pub what: Insert,
    pub value: String,
    pub page: usize,
    pub rect: [f64; 4],
    /// Lebar dibagi tinggi bila perbandingan dikunci (teks dan gambar).
    pub ratio: Option<f64>,
    /// Gaya teks baru: tebal, miring, perataan.
    pub style: crate::overlay_text::BoxStyle,
    /// Kotak asal gambar halaman yang sedang dipindah; kosong = sisipan baru.
    moving: Option<[f64; 4]>,
    texture: Option<egui::TextureHandle>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    handle: Option<usize>, // None = pindah; 0..8 = titik pegang
    from: [f64; 4],
    start: [f64; 2],
}

/// Titik pegang: sudut kiri atas, tengah atas, kanan atas, kanan tengah, dst. searah jarum jam.
const HANDLES: [(f64, f64); 8] = [
    (0.0, 0.0),
    (0.5, 0.0),
    (1.0, 0.0),
    (1.0, 0.5),
    (1.0, 1.0),
    (0.5, 1.0),
    (0.0, 1.0),
    (0.0, 0.5),
];

/// Kursor ubah-ukuran sesuai arah titik pegang `i` pada `HANDLES`.
pub(crate) fn resize_cursor(i: usize) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    [
        C::ResizeNwSe,
        C::ResizeVertical,
        C::ResizeNeSw,
        C::ResizeHorizontal,
    ][i % 4]
}

impl Placement {
    pub fn new(what: Insert, value: String, page: usize, center: [f64; 2], page_w: f64) -> Self {
        let (w, h, ratio) = match what {
            Insert::Text => {
                let size = 14.0;
                let w = crate::pdf_export::text_width(value.trim(), size);
                // Kotak bebas ukuran: teks membungkus dan mengecil sampai muat.
                (w.clamp(20.0, (page_w * 0.6).max(20.0)), size / 0.8, None)
            }
            Insert::Image => {
                let (iw, ih) = std::fs::read(value.trim())
                    .ok()
                    .and_then(|d| crate::doc_ops::image_size(&d))
                    .unwrap_or((4, 3));
                let w = (page_w * 0.4).max(40.0);
                (
                    w,
                    w * f64::from(ih) / f64::from(iw.max(1)),
                    Some(f64::from(iw) / f64::from(ih.max(1))),
                )
            }
            Insert::Link => (120.0, 24.0, None),
        };
        let rect = [
            center[0] - w / 2.0,
            center[1] - h / 2.0,
            center[0] + w / 2.0,
            center[1] + h / 2.0,
        ];
        Self {
            what,
            value,
            page,
            rect,
            ratio,
            style: Default::default(),
            moving: None,
            texture: None,
            drag: None,
        }
    }

    /// Penempatan untuk gambar yang sudah ada di halaman.
    pub fn moving(page: usize, rect: [f64; 4]) -> Self {
        Self {
            what: Insert::Image,
            value: String::new(),
            page,
            rect,
            ratio: Some((rect[2] - rect[0]) / (rect[3] - rect[1]).max(0.01)),
            style: Default::default(),
            moving: Some(rect),
            texture: None,
            drag: None,
        }
    }

    pub fn preview(&mut self, ctx: &egui::Context, image: egui::ColorImage) {
        if self.moving.is_some() {
            self.texture = Some(ctx.load_texture("penempatan", image, Default::default()));
        }
    }

    fn corners_only(&self) -> bool {
        self.ratio.is_some()
    }

    fn handle_point(&self, i: usize) -> [f64; 2] {
        let [x0, y0, x1, y1] = self.rect;
        let (fx, fy) = HANDLES[i];
        [x0 + (x1 - x0) * fx, y0 + (y1 - y0) * fy]
    }

    /// Kotak baru bila titik pegang `i` ditarik ke `to`; dengan perbandingan terkunci,
    /// sudut seberang tetap dan tinggi mengikuti lebar.
    fn resized(&self, from: [f64; 4], i: usize, to: [f64; 2]) -> [f64; 4] {
        let (fx, fy) = HANDLES[i];
        let mut r = from;
        if let Some(ratio) = self.ratio {
            let anchor = [
                if fx == 0.0 { from[2] } else { from[0] },
                if fy == 0.0 { from[3] } else { from[1] },
            ];
            let w = (if fx == 0.0 {
                anchor[0] - to[0]
            } else {
                to[0] - anchor[0]
            })
            .max(MIN);
            let h = w / ratio;
            r[0] = if fx == 0.0 { anchor[0] - w } else { anchor[0] };
            r[2] = r[0] + w;
            r[1] = if fy == 0.0 { anchor[1] - h } else { anchor[1] };
            r[3] = r[1] + h;
            return r;
        }
        if fx == 0.0 {
            r[0] = to[0].min(from[2] - MIN);
        } else if fx == 1.0 {
            r[2] = to[0].max(from[0] + MIN);
        }
        if fy == 0.0 {
            r[1] = to[1].min(from[3] - MIN);
        } else if fy == 1.0 {
            r[3] = to[1].max(from[1] + MIN);
        }
        r
    }
}

impl Viewer {
    /// Mulai menempatkan `what` dengan isi `value` di tengah halaman yang tampil.
    pub(crate) fn start_placement(&mut self, what: Insert, value: String) {
        let page = self.page_at(self.center.1);
        let Some(&(w, h)) = self.sizes.get(page) else {
            return;
        };
        let mid = [f64::from(w) / 2.0, f64::from(h) / 2.0];
        self.placement = Some(Placement::new(what, value, page, mid, f64::from(w)));
    }

    fn page_point(&self, view: &Projection, page: usize, at: Pos2) -> [f64; 2] {
        let (x, y) = view.document(at);
        let w = f64::from(self.sizes[page].0);
        [x + w / 2.0, y - self.tops[page]]
    }

    /// `true` selama penempatan berlangsung: kanvas tidak digeser dan alat lain diam.
    pub(crate) fn placement_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        let Some(mut p) = self.placement.take() else {
            return false;
        };
        let page = p.page;
        if page >= self.sizes.len() {
            return false;
        }
        let ctx = ui.ctx();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return true; // dibatalkan: `p` dibuang
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !ctx.egui_wants_keyboard_input() {
            self.finish_placement(p);
            return true;
        }
        // Titik pegang di bawah `at`.
        let handle_at = |p: &Placement, at: Pos2| {
            (0..8)
                .filter(|&i| !p.corners_only() || i % 2 == 0)
                .find(|&i| {
                    self.to_screen(view, page, p.handle_point(i)).distance(at) <= HANDLE * 1.8
                })
        };
        let held = p.drag.and_then(|d| d.handle);
        if let Some(i) = held.or_else(|| response.hover_pos().and_then(|at| handle_at(&p, at))) {
            ctx.set_cursor_icon(resize_cursor(i));
        } else if response.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Move);
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            let screen = |pt: [f64; 2]| self.to_screen(view, page, pt);
            let handle = handle_at(&p, at);
            let inside = Rect::from_two_pos(
                screen([p.rect[0], p.rect[1]]),
                screen([p.rect[2], p.rect[3]]),
            )
            .contains(at);
            if handle.is_some() || inside {
                p.drag = Some(Drag {
                    handle,
                    from: p.rect,
                    start: self.page_point(view, page, at),
                });
            }
        }
        if let Some(d) = p.drag
            && let Some(now) = response.interact_pointer_pos()
        {
            let to = self.page_point(view, page, now);
            p.rect = match d.handle {
                Some(i) => p.resized(d.from, i, to),
                None => {
                    let (dx, dy) = (to[0] - d.start[0], to[1] - d.start[1]);
                    [
                        d.from[0] + dx,
                        d.from[1] + dy,
                        d.from[2] + dx,
                        d.from[3] + dy,
                    ]
                }
            };
        }
        if response.drag_stopped() {
            p.drag = None;
        }
        // Panah menggeser 1 mm (Shift: 10 mm).
        let (dx, dy) = ctx.input(|i| {
            let step = if i.modifiers.shift { 10.0 } else { 1.0 } * MM;
            let k = |key| f64::from(i.key_pressed(key));
            (
                (k(egui::Key::ArrowRight) - k(egui::Key::ArrowLeft)) * step,
                (k(egui::Key::ArrowDown) - k(egui::Key::ArrowUp)) * step,
            )
        });
        if (dx, dy) != (0.0, 0.0) {
            p.rect = [
                p.rect[0] + dx,
                p.rect[1] + dy,
                p.rect[2] + dx,
                p.rect[3] + dy,
            ];
        }
        self.placement = Some(p);
        true
    }

    fn finish_placement(&mut self, p: Placement) {
        let (bytes, done) = match p.moving {
            Some(from) => (
                self.edited_image(p.page, from, Some(p.rect)),
                "Gambar dipindah",
            ),
            None => (
                self.inserted(p.what, p.page, p.rect, &p.value, p.style),
                "Disisipkan",
            ),
        };
        match bytes.and_then(|bytes| self.apply_bytes(bytes)) {
            Ok(()) => self.toast(done.into(), true),
            Err(e) => {
                self.toast(e, false);
                self.placement = Some(p);
            }
        }
    }

    /// Pratinjau kotak di halaman, titik pegang, dan label ukuran.
    pub(crate) fn draw_placement(
        &mut self,
        ui: &Ui,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some(mut p) = self.placement.take() else {
            return;
        };
        if p.page >= self.sizes.len() || !pages.contains(&p.page) {
            self.placement = Some(p);
            return;
        }
        let painter = ui.painter();
        let t = palette(ui.ctx());
        let accent = theme::selection(ui.ctx());
        let to = |pt: [f64; 2]| self.to_screen(view, p.page, pt);
        let area = Rect::from_two_pos(to([p.rect[0], p.rect[1]]), to([p.rect[2], p.rect[3]]));
        match p.what {
            Insert::Text => {
                let (size, lines) = crate::overlay_text::fit_box(
                    p.value.trim(),
                    p.rect[2] - p.rect[0],
                    p.rect[3] - p.rect[1],
                    (p.rect[3] - p.rect[1]) * 0.8,
                );
                let z = self.zoom as f32;
                for (n, line) in lines.iter().enumerate() {
                    let font = theme::body((size as f32 * z).clamp(2.0, 400.0));
                    let line_w = painter
                        .layout_no_wrap(line.clone(), font.clone(), Color32::BLACK)
                        .size()
                        .x;
                    let shift = p
                        .style
                        .align
                        .offset(f64::from(area.width()), f64::from(line_w))
                        as f32;
                    let at = area.left_top() + vec2(shift, n as f32 * size as f32 * 1.2 * z);
                    // Tebal digambar dua kali bergeser; miring hanya tampak pada hasil akhir.
                    for dx in if p.style.bold {
                        vec![0.0, 0.6]
                    } else {
                        vec![0.0]
                    } {
                        painter.text(
                            at + vec2(dx, 0.0),
                            egui::Align2::LEFT_TOP,
                            line,
                            font.clone(),
                            Color32::BLACK,
                        );
                    }
                }
            }
            Insert::Image => {
                if p.texture.is_none()
                    && p.moving.is_none()
                    && let Ok(data) = std::fs::read(p.value.trim())
                    && let Ok(img) = image::load_from_memory(&data)
                {
                    let rgba = img.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    p.texture = Some(ui.ctx().load_texture(
                        "penempatan",
                        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                        egui::TextureOptions::LINEAR,
                    ));
                }
                if let Some(tex) = &p.texture {
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    painter.image(tex.id(), area, uv, Color32::WHITE);
                } else {
                    painter.rect_filled(area, 0.0, color(t.accent_soft));
                }
            }
            Insert::Link => {
                painter.rect_filled(area, 0.0, accent.gamma_multiply(0.15));
            }
        }
        painter.rect_stroke(area, 0.0, Stroke::new(1.5, accent), StrokeKind::Outside);
        for i in 0..8 {
            if p.corners_only() && i % 2 == 1 {
                continue;
            }
            let at = to(p.handle_point(i));
            painter.rect(
                Rect::from_center_size(at, vec2(HANDLE * 2.0, HANDLE * 2.0)),
                2.0,
                Color32::WHITE,
                Stroke::new(1.5, accent),
                StrokeKind::Middle,
            );
        }
        let tag = format!(
            "{:.0} × {:.0} mm",
            (p.rect[2] - p.rect[0]) / MM,
            (p.rect[3] - p.rect[1]) / MM
        );
        let galley = painter.layout_no_wrap(tag, theme::body(12.0), Color32::WHITE);
        let pill = Rect::from_center_size(
            area.center_top() - vec2(0.0, 24.0),
            galley.size() + vec2(16.0, 8.0),
        );
        painter.rect_filled(pill, 12.0, color(t.inverse));
        painter.galley(pill.min + vec2(8.0, 4.0), galley, Color32::WHITE);
        self.placement = Some(p);
    }

    /// Pil bawah: nama isi, petunjuk, Batal dan Tempatkan.
    pub(crate) fn placement_pill(&mut self, ui: &mut Ui, canvas: Rect) {
        let Some(p) = &self.placement else {
            return;
        };
        let name = match p.what {
            Insert::Text => "Teks",
            Insert::Image => "Gambar",
            Insert::Link => "Tautan",
        };
        let (mut place, mut cancel) = (false, false);
        let mut style = p.style;
        egui::Area::new(egui::Id::unique("pil-penempatan"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(self.focus_point(canvas).x, canvas.bottom() - 68.0))
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.allocate_ui_with_layout(
                        vec2(0.0, 32.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(egui::RichText::new(name).strong());
                            ui.label("Seret memindah, tarik titik untuk ukuran");
                            if p.what == Insert::Text {
                                use crate::overlay_text::Align;
                                ui.toggle_value(&mut style.bold, egui::RichText::new("B").strong())
                                    .on_hover_text("Tebal");
                                ui.toggle_value(
                                    &mut style.italic,
                                    egui::RichText::new("I").italics(),
                                )
                                .on_hover_text("Miring");
                                for (a, name) in [
                                    (Align::Left, "Kiri"),
                                    (Align::Center, "Tengah"),
                                    (Align::Right, "Kanan"),
                                ] {
                                    ui.selectable_value(&mut style.align, a, name);
                                }
                            }
                            cancel = dialog::button(ui, Kind::Plain, "Batal").clicked();
                            place = dialog::button(ui, Kind::Primary, "Tempatkan").clicked();
                        },
                    );
                });
            });
        if let Some(p) = &mut self.placement {
            p.style = style;
        }
        if cancel {
            self.placement = None;
        } else if place && let Some(p) = self.placement.take() {
            self.finish_placement(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> Placement {
        Placement::new(Insert::Link, String::new(), 0, [100.0, 100.0], 200.0)
    }

    #[test]
    fn free_resize_moves_only_the_dragged_edges_and_keeps_a_minimum() {
        let p = text();
        let from = [40.0, 88.0, 160.0, 112.0];
        // Kanan bawah ditarik: kiri atas tetap.
        assert_eq!(
            p.resized(from, 4, [200.0, 150.0]),
            [40.0, 88.0, 200.0, 150.0]
        );
        // Tengah atas hanya mengubah tepi atas.
        assert_eq!(
            p.resized(from, 1, [999.0, 60.0]),
            [40.0, 60.0, 160.0, 112.0]
        );
        // Tidak bisa dibalik atau lebih kecil dari batas.
        assert_eq!(p.resized(from, 4, [0.0, 0.0]), [40.0, 88.0, 48.0, 96.0]);
    }

    #[test]
    fn resize_cursor_follows_the_handle_direction() {
        use egui::CursorIcon as C;
        assert_eq!(resize_cursor(0), resize_cursor(4));
        assert_eq!(resize_cursor(2), C::ResizeNeSw);
        assert_eq!(resize_cursor(6), C::ResizeNeSw);
        assert_eq!(resize_cursor(5), C::ResizeVertical);
        assert_eq!(resize_cursor(7), C::ResizeHorizontal);
    }

    #[test]
    fn locked_ratio_resize_keeps_the_opposite_corner() {
        let mut p = text();
        p.ratio = Some(2.0);
        let from = [100.0, 100.0, 200.0, 150.0];
        assert_eq!(
            p.resized(from, 4, [300.0, 0.0]),
            [100.0, 100.0, 300.0, 200.0]
        );
        assert_eq!(
            p.resized(from, 0, [150.0, 0.0]),
            [150.0, 125.0, 200.0, 150.0]
        );
    }
}
