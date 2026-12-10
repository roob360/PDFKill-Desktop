//! Alat markup di kanvas, gambarnya, isian teks, dan bentuknya untuk ekspor PDF.

use eframe::egui::{
    self, Color32, CursorIcon, Key, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, vec2,
};

use crate::dialog::{self, Kind as Button, Size};
use crate::markup::{self, Annot, Fill, STAMP_SIZE, STAMPS, ShapeKind};
use crate::measure::{Projection, swatch};
use crate::pdf_export::{Item, Rgb};
use crate::takeoff::Point;
use crate::theme;
use crate::viewer::{Mode, Viewer};

pub const COLORS: [(&str, &str); 8] = [
    ("Merah", "#ff3b30"),
    ("Oranye", "#ff9500"),
    ("Kuning", "#facc15"),
    ("Hijau", "#2fa84f"),
    ("Biru", "#0a84ff"),
    ("Ungu", "#8b5cf6"),
    ("Hitam", "#111111"),
    ("Putih", "#ffffff"),
];

/// Tebal garis (poin) untuk Tipis, Sedang, Tebal; yang pertama sama dengan bawaan lama.
pub const WIDTHS: [(&str, f64); 3] = [("Tipis", 2.0), ("Sedang", 4.0), ("Tebal", 8.0)];

/// Sisi cap periksa dalam poin; tebal garisnya seperdelapan sisi.
const MARK_SIZES: [(usize, &str); 3] = [(0, "Kecil"), (1, "Sedang"), (2, "Besar")];
const MARK_SIDES: [f64; 3] = [10.0, 16.0, 24.0];
const MARKS: [(ShapeKind, &str); 4] = [
    (ShapeKind::Check, "Centang"),
    (ShapeKind::Cross, "Silang"),
    (ShapeKind::Oval, "Bulat"),
    (ShapeKind::Rect, "Kotak"),
];
const RED: usize = 0;
const GREEN: usize = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MarkupTool {
    Select,
    Pen,
    Cloud,
    Shape(ShapeKind),
    /// Cap periksa: sekali klik satu tanda.
    Check,
    Stamp,
    Note,
    Sign,
}

#[derive(Default)]
pub struct MarkupState {
    pub tool: Option<MarkupTool>,
    pub color: usize,
    /// Warna pilihan bebas (`#rrggbb`); mengalahkan `color` bila ada.
    pub custom: Option<String>,
    /// Indeks di `WIDTHS`.
    pub width: usize,
    /// Isian Kotak dan Oval baru.
    pub fill: Fill,
    /// Tanda cap periksa; warna dan ukurannya terpisah dari markup lain.
    mark: ShapeKind,
    mark_color: Option<usize>,
    mark_size: Option<usize>,
    pub selected: Option<u64>,
    /// Gambar yang sedang dibuat: halaman dan titiknya.
    draft: Option<(usize, Vec<Point>)>,
    /// (id, halaman, titik pegang, titik sekarang)
    drag: Option<(u64, usize, Point, Point)>,
    pub form: Option<TextForm>,
    /// Dialog Warna markup terbuka.
    pub color_open: bool,
    /// Tanda tangan yang siap ditempel (alat Sign).
    pub pending_sign: Option<crate::signature::Sig>,
    /// Ubah ukuran tanda tangan terpilih lewat sudutnya.
    resize: Option<Resize>,
}

/// Cara pegangan mengubah markup.
#[derive(Clone, Copy, PartialEq)]
enum Grip {
    /// Tanda tangan dan stempel: perbandingan tetap.
    Locked,
    /// Pena, bentuk, dan awan: bebas.
    Free,
    /// Garis dan panah: `from` dan `now` berisi kedua ujung.
    Ends,
}

/// Seretan pegangan: sudut 0 kiri atas, 1 kanan atas, 2 kanan bawah, 3 kiri bawah; untuk
/// garis 0 pangkal dan 1 ujung.
#[derive(Clone, Copy)]
struct Resize {
    grip: Grip,
    id: u64,
    page: usize,
    corner: usize,
    from: [f64; 4],
    now: [f64; 4],
}

const HANDLE: f32 = 6.0;

impl Resize {
    /// Kotak (atau pasangan ujung) baru bila pegangan ditarik ke `to`.
    fn drag(&self, to: Point) -> [f64; 4] {
        let from = self.from;
        match self.grip {
            Grip::Locked => resized(from, self.corner, to),
            Grip::Ends if self.corner == 0 => [to[0], to[1], from[2], from[3]],
            Grip::Ends => [from[0], from[1], to[0], to[1]],
            Grip::Free => {
                let anchor = corners(from)[(self.corner + 2) % 4];
                let (x, y) = (anchor[0].min(to[0]), anchor[1].min(to[1]));
                let w = (anchor[0] - to[0]).abs().max(4.0);
                let h = (anchor[1] - to[1]).abs().max(4.0);
                [x, y, x + w, y + h]
            }
        }
    }
}

/// Pegangan markup terpilih; kosong bila tidak bisa diubah ukurannya.
fn grips(a: &Annot) -> Option<(Grip, [f64; 4], Vec<Point>)> {
    if let Some([p, q]) = a.ends() {
        return Some((Grip::Ends, [p[0], p[1], q[0], q[1]], vec![p, q]));
    }
    let grip = match a.kind.as_str() {
        "sign" | "stamp" => Grip::Locked,
        "pen" | "cloud" => Grip::Free,
        _ => return None,
    };
    let from = a.bounds();
    Some((grip, from, corners(from).to_vec()))
}

fn corners(b: [f64; 4]) -> [Point; 4] {
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

/// Kotak baru bila sudut `corner` ditarik ke `to`; sudut seberangnya tetap, perbandingan tetap.
fn resized(from: [f64; 4], corner: usize, to: Point) -> [f64; 4] {
    let anchor = corners(from)[(corner + 2) % 4];
    let ratio = ((from[2] - from[0]) / (from[3] - from[1])).max(0.01);
    let left = corner == 0 || corner == 3;
    let top = corner == 0 || corner == 1;
    let w = (if left {
        anchor[0] - to[0]
    } else {
        to[0] - anchor[0]
    })
    .max(8.0);
    let h = w / ratio;
    let (x0, x1) = if left {
        (anchor[0] - w, anchor[0])
    } else {
        (anchor[0], anchor[0] + w)
    };
    let (y0, y1) = if top {
        (anchor[1] - h, anchor[1])
    } else {
        (anchor[1], anchor[1] + h)
    };
    [x0, y0, x1, y1]
}

/// Isian teks stempel atau catatan.
pub struct TextForm {
    pub tool: MarkupTool,
    pub page: usize,
    pub at: Point,
    pub text: String,
}

fn rgb(hex: &str) -> Rgb {
    let c = swatch(hex);
    [c.r(), c.g(), c.b()]
}

impl MarkupState {
    /// Seretan sekarang milik markup, jadi kanvas tidak ikut bergeser.
    pub fn holds_drag(&self) -> bool {
        match self.tool {
            Some(MarkupTool::Select) => self.drag.is_some() || self.resize.is_some(),
            tool => tool.is_some(),
        }
    }

    pub fn busy(&self) -> bool {
        self.tool.is_some()
    }

    fn line_width(&self) -> f64 {
        WIDTHS[self.width.min(WIDTHS.len() - 1)].1
    }

    fn color(&self) -> String {
        self.custom
            .clone()
            .unwrap_or_else(|| COLORS[self.color.min(COLORS.len() - 1)].1.to_owned())
    }

    /// Silang pindah ke merah, centang ke hijau; bulat dan kotak memakai warna terakhir.
    fn pick_mark(&mut self, mark: ShapeKind) {
        self.mark = mark;
        match mark {
            ShapeKind::Check => self.mark_color = Some(GREEN),
            ShapeKind::Cross => self.mark_color = Some(RED),
            _ => {}
        }
    }
}

impl Viewer {
    pub(crate) fn set_markup_tool(&mut self, tool: MarkupTool) {
        let state = &mut self.markup_state;
        state.tool = (state.tool != Some(tool)).then_some(tool);
        state.draft = None;
        state.drag = None;
        state.resize = None;
        state.selected = None;
        self.drag_tool = None;
        self.set_tool(crate::measure::Tool::Select);
        if let Some(project) = &mut self.project {
            project.markup.set_show(true);
        }
    }

    pub(crate) fn toggle_markup_shown(&mut self) {
        if let Some(project) = &mut self.project {
            // Yang disembunyikan satu per satu dimunculkan lebih dulu.
            let hidden: Vec<u64> = project
                .markup
                .data
                .items
                .iter()
                .filter(|a| a.hidden)
                .map(|a| a.id)
                .collect();
            if project.markup.data.show && !hidden.is_empty() {
                for id in hidden {
                    project.markup.set_hidden(id, false);
                }
                self.toast("Markup tersembunyi dimunculkan".into(), true);
                return;
            }
            let show = !project.markup.data.show;
            project.markup.set_show(show);
            let text = if show {
                "Markup ditampilkan"
            } else {
                "Markup disembunyikan"
            };
            self.toast(text.into(), false);
        }
    }

    pub(crate) fn open_markup_colors(&mut self) {
        self.markup_state.color_open = true;
    }

    /// Dialog Warna markup: kisi warna, kode hex, dan warna terbaru. Mengubah warna markup
    /// terpilih bila ada, bila tidak warna untuk markup baru.
    pub(crate) fn markup_color_dialog(&mut self, ctx: &egui::Context) {
        if !self.markup_state.color_open {
            return;
        }
        let target = self.styled_target();
        let mut hex = target
            .as_ref()
            .map_or_else(|| self.markup_state.color(), |a| a.color().to_owned());
        let (mut done, mut changed) = (false, false);
        let response = dialog::show(ctx, "warna-markup", Size::Small, "Warna markup", |ui| {
            changed = crate::color_pick::show(ui, &mut hex);
            dialog::text(
                ui,
                if target.is_some() {
                    "Mengubah markup yang terpilih."
                } else {
                    "Dipakai untuk markup baru."
                },
            );
            dialog::footer(
                ui,
                |_| {},
                |ui| done = dialog::button(ui, Button::Primary, "Selesai").clicked(),
            );
        });
        if changed {
            match (&target, &mut self.project) {
                (Some(a), Some(project)) => {
                    project.markup.restyle(a.id, &hex, a.line_width(), a.fill());
                }
                _ => self.markup_state.custom = Some(hex),
            }
        }
        if done || response.should_close() {
            self.markup_state.color_open = false;
        }
    }

    /// Pasang satu cap periksa berpusat di `at`.
    fn place_mark(&mut self, page: usize, [x, y]: Point) {
        let state = &self.markup_state;
        let (mark, color) = (state.mark, COLORS[state.mark_color.unwrap_or(GREEN)].1);
        let side = MARK_SIDES[state.mark_size.unwrap_or(1)];
        let half = side / 2.0;
        let fill = match mark {
            ShapeKind::Oval => Fill::Solid,
            _ => Fill::None,
        };
        if let Some(project) = &mut self.project {
            let ends = [[x - half, y - half], [x + half, y + half]];
            let width = Some(side / 8.0);
            project
                .markup
                .add_shape(mark, page, ends, color, width, fill);
        }
    }

    /// `true` selama alat markup aktif: kanvas tidak digeser dan alat ukur tidak dipakai.
    pub(crate) fn markup_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        let Some(tool) = self.markup_state.tool else {
            return false;
        };
        if self.mode == Mode::Read {
            return false;
        }
        if response.hovered() {
            let icon = match tool {
                MarkupTool::Select => CursorIcon::Default,
                _ => CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(icon);
        }
        if tool == MarkupTool::Select {
            let grab = self.markup_state.resize.or_else(|| {
                response
                    .hover_pos()
                    .and_then(|at| self.markup_handle(view, at))
            });
            if let Some(grab) = grab {
                // Sudut 0..4 sama dengan titik pegang genap pada penempatan.
                ui.ctx().set_cursor_icon(match grab.grip {
                    Grip::Ends => CursorIcon::Crosshair,
                    _ => crate::placement::resize_cursor(grab.corner * 2),
                });
            }
        }
        let origin = ui.input(|i| i.pointer.press_origin());
        let pointer = response.interact_pointer_pos();
        let started = response.drag_started_by(egui::PointerButton::Primary);
        match tool {
            MarkupTool::Pen | MarkupTool::Cloud | MarkupTool::Shape(_) => {
                if started && let Some((page, p)) = origin.and_then(|o| self.locate(view, o)) {
                    self.markup_state.draft = Some((page, vec![p]));
                }
                if let Some(pointer) = pointer
                    && let Some((on, p)) = self.locate(view, pointer)
                    && let Some((page, points)) = &mut self.markup_state.draft
                    && on == *page
                {
                    if tool != MarkupTool::Pen {
                        points.truncate(1);
                    }
                    if points.last() != Some(&p) {
                        points.push(p);
                    }
                }
                if response.drag_stopped()
                    && let Some((page, mut points)) = self.markup_state.draft.take()
                {
                    if tool == MarkupTool::Pen {
                        points = crate::progress::simplify(&points, 1.0 / self.zoom);
                    }
                    let color = self.markup_state.color();
                    let width = Some(self.markup_state.line_width());
                    let fill = self.markup_state.fill;
                    if let Some(project) = &mut self.project {
                        let markup = &mut project.markup;
                        match (tool, points.as_slice()) {
                            (MarkupTool::Shape(shape), &[a, b]) => {
                                markup.add_shape(shape, page, [a, b], &color, width, fill);
                            }
                            // Klik tanpa seretan tidak membuat bentuk.
                            (MarkupTool::Shape(_), _) => {}
                            (MarkupTool::Pen, _) => {
                                markup.add_styled("pen", page, points, &color, None, width);
                            }
                            _ => {
                                markup.add_styled("cloud", page, points, &color, None, width);
                            }
                        }
                    }
                }
            }
            MarkupTool::Stamp | MarkupTool::Note => {
                if response.clicked()
                    && let Some((page, at)) = pointer.and_then(|p| self.locate(view, p))
                {
                    let text = match tool {
                        MarkupTool::Stamp => STAMPS[0].to_owned(),
                        _ => String::new(),
                    };
                    self.markup_state.form = Some(TextForm {
                        tool,
                        page,
                        at,
                        text,
                    });
                }
            }
            MarkupTool::Check => {
                if response.clicked()
                    && let Some((page, at)) = pointer.and_then(|p| self.locate(view, p))
                {
                    self.place_mark(page, at);
                }
            }
            MarkupTool::Sign => {
                if response.clicked()
                    && let Some((page, at)) = pointer.and_then(|p| self.locate(view, p))
                {
                    self.place_sign(page, at);
                }
            }
            MarkupTool::Select => {
                let tolerance = 6.0 / self.zoom;
                let under = |viewer: &Viewer, at: Pos2| {
                    let (page, p) = viewer.locate(view, at)?;
                    let id = viewer.project.as_ref()?.markup.at(page, p, tolerance)?;
                    Some((id, page, p))
                };
                if started && let Some(grab) = origin.and_then(|o| self.markup_handle(view, o)) {
                    self.markup_state.resize = Some(grab);
                } else if started && let Some((id, page, p)) = origin.and_then(|o| under(self, o)) {
                    self.markup_state.selected = Some(id);
                    self.markup_state.drag = Some((id, page, p, p));
                }
                if let Some(pointer) = pointer
                    && let Some((on, p)) = self.locate(view, pointer)
                    && let Some(grab) = &mut self.markup_state.resize
                    && on == grab.page
                {
                    grab.now = grab.drag(p);
                }
                if response.drag_stopped()
                    && let Some(grab) = self.markup_state.resize.take()
                    && let Some(project) = &mut self.project
                {
                    match project
                        .markup
                        .item(grab.id)
                        .map(|a| (a.kind.clone(), a.size))
                    {
                        _ if grab.grip != Grip::Locked => {
                            project.markup.reshape(grab.id, grab.now);
                        }
                        Some((kind, size)) if kind == "stamp" => {
                            let size = size.unwrap_or(STAMP_SIZE);
                            let k = stamp_scale(grab.from, grab.now);
                            project.markup.set_stamp_size(grab.id, size * k);
                        }
                        _ => {
                            project.markup.set_sign_rect(grab.id, grab.now);
                        }
                    }
                }
                if let Some(pointer) = pointer
                    && let Some((on, p)) = self.locate(view, pointer)
                    && let Some(drag) = &mut self.markup_state.drag
                    && on == drag.1
                {
                    drag.3 = p;
                }
                if response.drag_stopped()
                    && let Some((id, _, from, to)) = self.markup_state.drag.take()
                    && let Some(project) = &mut self.project
                {
                    project.markup.shift(id, to[0] - from[0], to[1] - from[1]);
                }
                if response.clicked() {
                    self.markup_state.selected =
                        pointer.and_then(|p| under(self, p)).map(|hit| hit.0);
                }
                // Tanpa markup di bawah kursor, seretan tetap menggeser gambar.
                return self.markup_state.drag.is_some() || self.markup_state.resize.is_some();
            }
        }
        true
    }

    /// Markup terpilih yang gayanya bisa diubah lewat bilah.
    fn styled_target(&self) -> Option<Annot> {
        if self.markup_state.tool != Some(MarkupTool::Select) {
            return None;
        }
        let markup = &self.project.as_ref()?.markup;
        let a = markup.item(self.markup_state.selected?)?;
        let styled = matches!(a.kind.as_str(), "pen" | "cloud" | "note");
        (styled && !a.hidden && markup.data.show).then(|| a.clone())
    }

    /// Bilah warna dan tebal garis: saat menggambar, atau saat satu markup terpilih.
    pub(crate) fn markup_bar(&mut self, ui: &mut Ui, canvas: Rect) {
        let drawing = !matches!(
            self.markup_state.tool,
            None | Some(MarkupTool::Select | MarkupTool::Sign)
        );
        let target = self.styled_target();
        if !(drawing || target.is_some()) || self.mode == Mode::Read || self.dialogs.any_open() {
            return;
        }
        // Dialog di depan (mis. konfirmasi hapus dari panel Komentar) punya tombolnya sendiri.
        if ui.ctx().memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        let t = theme::palette(ui.ctx());
        let cap = self.markup_state.tool == Some(MarkupTool::Check);
        let (mut color_now, mut width_now) = (self.markup_state.color, self.markup_state.width);
        let mut more = false;
        if cap {
            color_now = self.markup_state.mark_color.unwrap_or(GREEN);
        }
        // Bilah markup terpilih menunjukkan gayanya; yang di luar pilihan tidak disorot.
        if let Some(a) = &target {
            color_now = COLORS
                .iter()
                .position(|(_, hex)| hex.eq_ignore_ascii_case(a.color()))
                .unwrap_or(usize::MAX);
            width_now = WIDTHS
                .iter()
                .position(|(_, w)| *w == a.line_width())
                .unwrap_or(usize::MAX);
        }
        // Warna bebas tidak menyorot bulatan bawaan.
        if !cap && target.is_none() && self.markup_state.custom.is_some() {
            color_now = usize::MAX;
        }
        let (mark_now, mut size_now) = (
            self.markup_state.mark,
            self.markup_state.mark_size.unwrap_or(1),
        );
        let mut picked = None;
        let lines = match &target {
            Some(a) => a.kind != "note",
            None => !matches!(
                self.markup_state.tool,
                Some(MarkupTool::Stamp | MarkupTool::Note | MarkupTool::Check)
            ),
        };
        let fills = match &target {
            Some(a) => a.shape().is_some_and(ShapeKind::closed),
            None => matches!(self.markup_state.tool, Some(MarkupTool::Shape(s)) if s.closed()),
        };
        let mut fill_now = target.as_ref().map_or(self.markup_state.fill, Annot::fill);
        let mut remove = false;
        egui::Area::new(egui::Id::unique("bilah-markup"))
            .order(egui::Order::Middle)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(egui::pos2(self.focus_point(canvas).x, canvas.top() + 16.0))
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.allocate_ui_with_layout(
                        vec2(0.0, 32.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            if cap {
                                for (mark, name) in MARKS {
                                    if mark_button(ui, mark, name, mark == mark_now) {
                                        picked = Some(mark);
                                    }
                                }
                                ui.add_space(4.0);
                            }
                            for (i, (name, hex)) in COLORS.iter().enumerate() {
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
                                let on = i == color_now;
                                if on {
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        11.5,
                                        Stroke::new(2.0, theme::color(t.accent)),
                                    );
                                }
                                ui.painter().circle(
                                    rect.center(),
                                    8.5,
                                    swatch(hex),
                                    Stroke::new(1.0, theme::color(t.line)),
                                );
                                if response.on_hover_text(*name).clicked() {
                                    color_now = i;
                                }
                            }
                            if !cap {
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
                                ui.painter().circle_stroke(
                                    rect.center(),
                                    8.5,
                                    Stroke::new(1.0, theme::color(t.text_2)),
                                );
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "+",
                                    egui::FontId::proportional(14.0),
                                    theme::color(t.text_2),
                                );
                                more = response.on_hover_text("Warna lain dan kode hex").clicked();
                            }
                            if lines {
                                ui.add_space(4.0);
                                for (i, (name, w)) in WIDTHS.iter().enumerate() {
                                    let (rect, response) = ui.allocate_exact_size(
                                        vec2(40.0, 28.0),
                                        egui::Sense::click(),
                                    );
                                    let on = i == width_now;
                                    if on {
                                        ui.painter().rect_filled(
                                            rect,
                                            8.0,
                                            theme::color(t.accent_soft),
                                        );
                                    }
                                    let ink = if on { t.accent } else { t.text };
                                    ui.painter().line_segment(
                                        [
                                            rect.center() - vec2(12.0, 0.0),
                                            rect.center() + vec2(12.0, 0.0),
                                        ],
                                        Stroke::new(*w as f32, theme::color(ink)),
                                    );
                                    if response.on_hover_text(*name).clicked() {
                                        width_now = i;
                                    }
                                }
                            }
                            if fills {
                                ui.add_space(4.0);
                                ui.allocate_ui(vec2(156.0, 32.0), |ui| {
                                    let options = [
                                        (Fill::None, "Tanpa"),
                                        (Fill::Soft, "Tipis"),
                                        (Fill::Solid, "Penuh"),
                                    ];
                                    dialog::choices(ui, &mut fill_now, &options);
                                });
                            }
                            if cap {
                                ui.add_space(4.0);
                                ui.allocate_ui(vec2(156.0, 32.0), |ui| {
                                    dialog::choices(ui, &mut size_now, &MARK_SIZES);
                                });
                            }
                            if target.is_some() {
                                ui.add_space(4.0);
                                remove = dialog::button(ui, dialog::Kind::Plain, "Hapus").clicked();
                            }
                        },
                    );
                });
            });
        if more {
            self.markup_state.color_open = true;
        }
        if let Some(a) = target {
            let Some(project) = &mut self.project else {
                return;
            };
            if remove {
                project.markup.remove(a.id);
                self.markup_state.selected = None;
                return;
            }
            let color = COLORS.get(color_now).map_or(a.color(), |c| c.1);
            let width = WIDTHS.get(width_now).map_or(a.line_width(), |w| w.1);
            if !color.eq_ignore_ascii_case(a.color())
                || width != a.line_width()
                || fill_now != a.fill()
            {
                project.markup.restyle(a.id, color, width, fill_now);
            }
            return;
        }
        let state = &mut self.markup_state;
        if cap {
            state.mark_color = Some(color_now);
            state.mark_size = Some(size_now);
            if let Some(mark) = picked {
                state.pick_mark(mark);
            }
        } else if color_now != usize::MAX {
            // Memilih bulatan bawaan melepas warna bebas.
            if color_now != state.color || state.custom.is_some() {
                state.custom = None;
            }
            state.color = color_now;
        }
        state.width = width_now;
        state.fill = fill_now;
    }

    /// Pegangan markup terpilih yang berada di bawah titik layar `at`.
    fn markup_handle(&self, view: &Projection, at: Pos2) -> Option<Resize> {
        let id = self.markup_state.selected?;
        let a = self.project.as_ref()?.markup.item(id)?;
        if a.page >= self.sizes.len() {
            return None;
        }
        let (grip, from, points) = grips(a)?;
        points
            .iter()
            .position(|&c| self.to_screen(view, a.page, c).distance(at) <= HANDLE * 1.8)
            .map(|corner| Resize {
                grip,
                id,
                page: a.page,
                corner,
                from,
                now: from,
            })
    }

    /// `true` bila tombol dipakai markup.
    pub(crate) fn markup_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.markup_state.busy() || ctx.egui_wants_keyboard_input() {
            return false;
        }
        if ctx.input(|i| i.key_pressed(Key::Delete))
            && let Some(id) = self.markup_state.selected.take()
            && let Some(project) = &mut self.project
        {
            project.markup.remove(id);
            self.toast("Markup dihapus".into(), true);
            return true;
        }
        if ctx.input(|i| i.key_pressed(Key::H))
            && let Some(id) = self.markup_state.selected.take()
            && let Some(project) = &mut self.project
            && let Some(label) = project.markup.item(id).map(Annot::label)
        {
            project.markup.set_hidden(id, true);
            self.toast(format!("{label} disembunyikan"), true);
            return true;
        }
        if ctx.input(|i| i.key_pressed(Key::Enter) && self.markup_state.selected.is_some()) {
            self.markup_state.selected = None;
            return true;
        }
        // Panah menggeser tanda tangan terpilih 1 mm (Shift: 10 mm).
        let arrow = ctx.input(|i| {
            let step = if i.modifiers.shift { 10.0 } else { 1.0 } * 72.0 / 25.4;
            let any = |k| i.key_pressed(k);
            let dx = f64::from(any(Key::ArrowRight)) - f64::from(any(Key::ArrowLeft));
            let dy = f64::from(any(Key::ArrowDown)) - f64::from(any(Key::ArrowUp));
            (dx * step, dy * step)
        });
        if arrow != (0.0, 0.0)
            && let Some(id) = self.markup_state.selected
            && let Some(project) = &mut self.project
            && project
                .markup
                .item(id)
                .is_some_and(|a| matches!(a.kind.as_str(), "sign" | "stamp"))
        {
            project.markup.shift(id, arrow.0, arrow.1);
            return true;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            let state = &mut self.markup_state;
            if state.draft.take().is_none() && state.selected.take().is_none() {
                state.tool = None;
            }
            return true;
        }
        false
    }

    pub(crate) fn draw_markup(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let state = &self.markup_state;
        if project.markup.data.show {
            for a in &project.markup.data.items {
                if a.hidden || !pages.contains(&a.page) || a.page >= self.sizes.len() {
                    continue;
                }
                let mut a = a.clone();
                if let Some((id, _, from, to)) = state.drag
                    && id == a.id
                {
                    for p in &mut a.pts {
                        *p = [p[0] + to[0] - from[0], p[1] + to[1] - from[1]];
                    }
                }
                if let Some(grab) = state.resize
                    && grab.id == a.id
                    && grab.grip != Grip::Locked
                {
                    a.reshape(grab.now);
                } else if let Some(grab) = state.resize
                    && grab.id == a.id
                    && a.kind == "stamp"
                {
                    a.pts = vec![[grab.now[0], grab.now[1]]];
                    a.size = Some(a.size.unwrap_or(STAMP_SIZE) * stamp_scale(grab.from, grab.now));
                } else if let Some(grab) = state.resize
                    && grab.id == a.id
                {
                    a.pts = vec![[grab.now[0], grab.now[1]]];
                    a.extra
                        .insert("w".into(), (grab.now[2] - grab.now[0]).into());
                    a.extra
                        .insert("h".into(), (grab.now[3] - grab.now[1]).into());
                }
                self.draw_annot(painter, view, &a, state.selected == Some(a.id));
            }
        }
        if let (Some((page, points)), Some(tool)) = (&state.draft, state.tool) {
            let outline = match (tool, points.as_slice()) {
                (MarkupTool::Cloud, &[a, b]) => markup::cloud(a, b),
                (MarkupTool::Shape(shape), &[a, b]) => shape.trace(a, b),
                _ => points.clone(),
            };
            let line: Vec<Pos2> = outline
                .iter()
                .map(|&p| self.to_screen(view, *page, p))
                .collect();
            if matches!(tool, MarkupTool::Shape(s) if s.closed()) {
                paint_fill(painter, &line, swatch(&state.color()), state.fill);
            }
            let width = (state.line_width() as f32 * self.zoom as f32).clamp(1.0, 40.0);
            let shape = match tool {
                MarkupTool::Shape(shape) => Some(shape),
                _ => None,
            };
            stroke_trace(
                painter,
                line,
                Stroke::new(width, swatch(&state.color())),
                shape,
            );
        }
    }

    fn draw_annot(&self, painter: &Painter, view: &Projection, a: &Annot, selected: bool) {
        let tint = swatch(a.color());
        let to = |p: Point| self.to_screen(view, a.page, p);
        let zoom = self.zoom as f32;
        let width = (a.line_width() as f32 * zoom).clamp(1.0, 40.0);
        let [x0, y0, x1, y1] = a.bounds();
        match (a.kind.as_str(), a.pts.as_slice()) {
            ("pen", points) => {
                let line: Vec<Pos2> = points.iter().map(|&p| to(p)).collect();
                paint_fill(painter, &line, tint, a.fill());
                stroke_trace(painter, line, Stroke::new(width, tint), a.shape());
            }
            ("cloud", &[from, until, ..]) => {
                let line = markup::cloud(from, until).into_iter().map(to).collect();
                painter.add(Shape::line(line, Stroke::new(width, tint)));
            }
            ("stamp", _) => {
                let area = Rect::from_two_pos(to([x0, y0]), to([x1, y1]));
                painter.rect_stroke(area, 4.0, Stroke::new(width, tint), StrokeKind::Inside);
                let size = a.size.unwrap_or(STAMP_SIZE) as f32 * zoom;
                painter.text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    a.text.as_deref().unwrap_or(""),
                    theme::strong(size.clamp(2.0, 200.0)),
                    tint,
                );
            }
            ("note", &[at, ..]) => {
                let center = to(at);
                painter.circle(center, 8.0, tint, Stroke::new(1.5, Color32::WHITE));
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    "!",
                    theme::strong(12.0),
                    Color32::WHITE,
                );
                if selected && let Some(text) = a.text.as_deref().filter(|t| !t.is_empty()) {
                    let galley =
                        painter.layout(text.to_owned(), theme::body(12.0), Color32::BLACK, 260.0);
                    let bubble = Rect::from_min_size(
                        center + vec2(12.0, -10.0),
                        galley.size() + vec2(14.0, 10.0),
                    );
                    painter.rect(
                        bubble,
                        5.0,
                        Color32::from_rgb(0xff, 0xfb, 0xe6),
                        Stroke::new(1.0, tint),
                        StrokeKind::Inside,
                    );
                    painter.galley(bubble.min + vec2(7.0, 5.0), galley, Color32::BLACK);
                }
            }
            ("sign", _) => {
                let area = Rect::from_two_pos(to([x0, y0]), to([x1, y1]));
                let key = a.id;
                let mut cache = self.sign_textures.borrow_mut();
                if !cache.contains_key(&key)
                    && let Some(img) = a
                        .extra
                        .get("img")
                        .and_then(|v| v.as_str())
                        .and_then(crate::signature::decode_url)
                {
                    cache.insert(
                        key,
                        painter.ctx().load_texture(
                            format!("sign-{key}"),
                            img,
                            egui::TextureOptions::LINEAR,
                        ),
                    );
                }
                if let Some(tex) = cache.get(&key) {
                    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(tex.id(), area, uv, Color32::WHITE);
                }
            }
            // Jenis yang belum bisa digambar tetap kelihatan tempatnya.
            _ => {
                let area = Rect::from_two_pos(to([x0, y0]), to([x1, y1]));
                painter.rect_stroke(area, 0.0, Stroke::new(1.0, tint), StrokeKind::Inside);
                painter.text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    a.label(),
                    theme::body(11.0),
                    tint,
                );
            }
        }
        if selected {
            let accent = theme::selection(painter.ctx());
            let grips = grips(a);
            let ends = matches!(grips, Some((Grip::Ends, ..)));
            if !ends {
                let area = Rect::from_two_pos(to([x0, y0]), to([x1, y1])).expand(5.0);
                painter.rect_stroke(area, 2.0, Stroke::new(1.0, accent), StrokeKind::Outside);
            }
            let Some((_, _, points)) = grips else {
                return;
            };
            for c in points {
                painter.rect(
                    Rect::from_center_size(to(c), vec2(HANDLE * 2.0, HANDLE * 2.0)),
                    2.0,
                    Color32::WHITE,
                    Stroke::new(1.5, accent),
                    StrokeKind::Middle,
                );
            }
            if !ends {
                let mm = 25.4 / 72.0;
                let tag = format!("{:.0} × {:.0} mm", (x1 - x0) * mm, (y1 - y0) * mm);
                let top = to([(x0 + x1) / 2.0, y0]) - vec2(0.0, 22.0);
                let galley = painter.layout_no_wrap(tag, theme::body(12.0), Color32::WHITE);
                let pill = Rect::from_center_size(top, galley.size() + vec2(16.0, 8.0));
                painter.rect_filled(pill, 12.0, Color32::from_rgb(0x26, 0x24, 0x1f));
                painter.galley(pill.min + vec2(8.0, 4.0), galley, Color32::WHITE);
            }
        }
    }

    pub(crate) fn markup_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.markup_state.form.take() else {
            return;
        };
        let stamp = form.tool == MarkupTool::Stamp;
        let title = if stamp { "Stempel" } else { "Catatan" };
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "teks-markup", Size::Medium, title, |ui| {
            if stamp {
                let mut picked = STAMPS
                    .iter()
                    .position(|c| *c == form.text)
                    .unwrap_or(usize::MAX);
                let before = picked;
                let options: Vec<(usize, &str)> = STAMPS.iter().copied().enumerate().collect();
                for row in options.chunks(3) {
                    dialog::choices(ui, &mut picked, row);
                }
                if picked != before {
                    STAMPS[picked].clone_into(&mut form.text);
                }
                dialog::wide_field(ui, &mut form.text, "Tulisan stempel");
                apply |= dialog::enter(ui);
            } else {
                let field = ui.add(
                    egui::TextEdit::multiline(&mut form.text)
                        .hint_text("Isi catatan")
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                dialog::autofocus(ui, &field);
            }
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Pasang").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            return;
        }
        if apply && !form.text.trim().is_empty() {
            let kind = if stamp { "stamp" } else { "note" };
            let color = self.markup_state.color();
            if let Some(project) = &mut self.project {
                let text = Some(form.text.trim().to_owned());
                let id = project
                    .markup
                    .add(kind, form.page, vec![form.at], &color, text);
                // Stempel langsung terpilih: seret untuk memindah, tarik sudut untuk ukuran.
                if stamp && id.is_some() {
                    self.markup_state.tool = Some(MarkupTool::Select);
                    self.markup_state.selected = id;
                }
            }
            return;
        }
        self.markup_state.form = Some(form);
    }
}

/// Tombol tanda di bilah cap periksa, digambar dari jiplakan yang sama dengan hasilnya.
fn mark_button(ui: &mut Ui, mark: ShapeKind, name: &str, on: bool) -> bool {
    let t = theme::palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 28.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.to_owned()));
    if on {
        ui.painter()
            .rect_filled(rect, 8.0, theme::color(t.accent_soft));
    }
    let ink = theme::color(if on { t.accent } else { t.text });
    let c = rect.center();
    if mark == ShapeKind::Oval {
        ui.painter().circle_filled(c, 6.0, ink);
    } else {
        let ends = mark.trace(
            [f64::from(c.x) - 7.0, f64::from(c.y) - 7.0],
            [f64::from(c.x) + 7.0, f64::from(c.y) + 7.0],
        );
        let line = ends
            .iter()
            .map(|p| egui::pos2(p[0] as f32, p[1] as f32))
            .collect();
        stroke_trace(ui.painter(), line, Stroke::new(1.6, ink), Some(mark));
    }
    response.on_hover_text(name).clicked()
}

/// Panah dan Silang berbalik arah di jiplakannya; sambungan egui di titik balik meruncing,
/// jadi keduanya digambar per ruas.
fn stroke_trace(painter: &Painter, line: Vec<Pos2>, stroke: Stroke, shape: Option<ShapeKind>) {
    if matches!(shape, Some(ShapeKind::Arrow | ShapeKind::Cross)) {
        for ends in line.windows(2) {
            painter.line_segment([ends[0], ends[1]], stroke);
        }
    } else {
        painter.add(Shape::line(line, stroke));
    }
}

/// Isian Kotak atau Oval; `line` jiplakan tertutup (titik terakhir = titik pertama).
fn paint_fill(painter: &Painter, line: &[Pos2], tint: Color32, fill: Fill) {
    if let Some(alpha) = fill.alpha()
        && let Some((_, ring)) = line.split_last()
    {
        let color = tint.gamma_multiply(alpha as f32);
        painter.add(Shape::convex_polygon(ring.to_vec(), color, Stroke::NONE));
    }
}

/// Perbesaran huruf stempel bila kotaknya ditarik dari `from` ke `now` (tanpa bantalan 16 pt).
fn stamp_scale(from: [f64; 4], now: [f64; 4]) -> f64 {
    let pad = 16.0;
    ((now[2] - now[0] - pad) / (from[2] - from[0] - pad).max(1.0)).max(0.05)
}

/// Bentuk markup yang tampil, untuk digambar ke salinan PDF.
pub fn drawings(data: &markup::Data) -> Vec<(usize, Vec<Item>)> {
    let mut pages = std::collections::BTreeMap::<usize, Vec<Item>>::new();
    if !data.show {
        return Vec::new();
    }
    for a in data.items.iter().filter(|a| !a.hidden) {
        let color = rgb(a.color());
        let line = |points: Vec<Point>| Item::Path {
            points,
            closed: false,
            color,
            width: a.line_width(),
            fill: false,
        };
        let [x0, y0, x1, y1] = a.bounds();
        let list = pages.entry(a.page).or_default();
        match (a.kind.as_str(), a.pts.as_slice()) {
            ("pen", points) => {
                if let Some(alpha) = a.fill().alpha() {
                    list.push(Item::Fill {
                        points: points.to_vec(),
                        color,
                        solid: alpha >= 1.0,
                    });
                }
                list.push(line(points.to_vec()));
            }
            ("cloud", &[from, until, ..]) => list.push(line(markup::cloud(from, until))),
            ("stamp", _) => {
                list.push(line(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]));
                let size = a.size.unwrap_or(STAMP_SIZE);
                list.push(Item::Text {
                    at: [x0 + 8.0, y0 + 5.0 + size],
                    text: a.text.clone().unwrap_or_default(),
                    size,
                    color,
                    halo: false,
                });
            }
            ("note", &[at, ..]) => {
                list.push(Item::Point {
                    at,
                    radius: 7.0,
                    square: false,
                    color,
                });
                // Isi catatan ditulis di sampingnya agar ikut tercetak.
                for (i, text) in a.text.iter().flat_map(|t| t.lines()).enumerate() {
                    list.push(Item::Text {
                        at: [at[0] + 12.0, at[1] + 4.0 + i as f64 * 12.0],
                        text: text.to_owned(),
                        size: 10.0,
                        color: [20, 20, 20],
                        halo: true,
                    });
                }
            }
            _ => {}
        }
    }
    pages.into_iter().filter(|(_, l)| !l.is_empty()).collect()
}

#[cfg(test)]
mod resize_tests {
    use super::*;

    #[test]
    fn corner_drag_keeps_opposite_corner_and_ratio() {
        let from = [100.0, 100.0, 200.0, 150.0]; // 100 x 50
        // Kanan bawah ditarik ke lebar 200: kiri atas tetap, tinggi 100.
        assert_eq!(
            resized(from, 2, [300.0, 999.0]),
            [100.0, 100.0, 300.0, 200.0]
        );
        // Kiri atas ditarik: kanan bawah tetap.
        assert_eq!(resized(from, 0, [150.0, 0.0]), [150.0, 125.0, 200.0, 150.0]);
        // Tidak bisa lebih kecil dari 8.
        assert_eq!(resized(from, 2, [90.0, 0.0])[2] - 100.0, 8.0);
    }

    #[test]
    fn sign_rect_changes_size_as_one_undo_step() {
        let mut markup = crate::markup::Markup::default();
        let id = markup
            .add_sign(0, [10.0, 10.0], "data:", 100.0, 50.0)
            .unwrap();
        assert!(markup.set_sign_rect(id, [20.0, 20.0, 80.0, 50.0]));
        assert_eq!(markup.item(id).unwrap().bounds(), [20.0, 20.0, 80.0, 50.0]);
        assert!(!markup.set_sign_rect(id, [20.0, 20.0, 20.0, 50.0]));
        markup.undo();
        assert_eq!(markup.item(id).unwrap().bounds(), [10.0, 10.0, 110.0, 60.0]);
    }

    #[test]
    fn line_width_survives_save_and_old_items_keep_default() {
        let mut markup = crate::markup::Markup::default();
        let thick = markup
            .add_styled(
                "pen",
                0,
                vec![[0.0, 0.0], [5.0, 5.0]],
                "#0a84ff",
                None,
                Some(8.0),
            )
            .unwrap();
        let plain = markup
            .add("pen", 0, vec![[0.0, 0.0], [5.0, 5.0]], "#ff3b30", None)
            .unwrap();
        let back = crate::markup::Data::from_project(&markup.data.to_project());
        let width = |id| back.items.iter().find(|a| a.id == id).unwrap().line_width();
        assert_eq!(width(thick), 8.0);
        assert_eq!(width(plain), 2.0);
        assert_eq!(COLORS.len(), 8);
    }
}
