//! Alat ukur di kanvas: menaruh titik, menggambar hasil, memilih dan menggeser titik.

use eframe::egui::{
    self, Color32, CursorIcon, Key, Mesh, Painter, Pos2, Rect, Shape, Stroke, Ui, vec2,
};
use hayro::kurbo;

use crate::takeoff::{self, Kind, Point, Unit, distance, format_quantity, polyline_length};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, Viewer};
use crate::worker::Request;

/// Jarak tangkap titik dan garis dalam titik layar.
const GRAB: f32 = 8.0;
const SNAP_RADIUS: f64 = 10.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tool {
    #[default]
    Select,
    Hand,
    Count,
    Linear,
    Area,
    Calibrate,
}

impl Tool {
    pub fn places_points(self) -> bool {
        matches!(
            self,
            Tool::Count | Tool::Linear | Tool::Area | Tool::Calibrate
        )
    }

    pub fn kind(self) -> Option<Kind> {
        match self {
            Tool::Count => Some(Kind::Count),
            Tool::Linear => Some(Kind::Linear),
            Tool::Area => Some(Kind::Area),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Pilih",
            Tool::Hand => "Geser",
            Tool::Count => "Hitung",
            Tool::Linear => "Garis",
            Tool::Area => "Luas",
            Tool::Calibrate => "Kalibrasi",
        }
    }
}

/// Keadaan menggambar; tidak ikut disimpan.
#[derive(Default)]
pub struct Drawing {
    pub tool: Tool,
    pub points: Vec<Point>,
    pub page: usize,
    pub deduct: bool,
    pub selected: Option<u64>,
    /// Titik yang sedang diseret: (ukuran, indeks, halaman, posisi sekarang).
    pub drag: Option<(u64, usize, usize, Point)>,
    /// Panjang garis kalibrasi dalam satuan PDF, menunggu isian jarak nyata.
    pub calibration: Option<(usize, f64)>,
}

impl Drawing {
    /// Buang gambar yang belum selesai; alat tetap.
    pub fn cancel(&mut self) {
        self.points.clear();
        self.drag = None;
    }
}

/// Posisi halaman di layar pada bingkai ini.
#[derive(Clone, Copy)]
pub struct Projection {
    pub focus: Pos2,
    pub center: (f64, f64),
    pub zoom: f64,
}

impl Projection {
    /// Titik layar dari titik dokumen.
    pub fn screen(&self, x: f64, y: f64) -> Pos2 {
        self.focus
            + vec2(
                ((x - self.center.0) * self.zoom) as f32,
                ((y - self.center.1) * self.zoom) as f32,
            )
    }

    pub fn document(&self, p: Pos2) -> (f64, f64) {
        let d = p - self.focus;
        (
            self.center.0 + d.x as f64 / self.zoom,
            self.center.1 + d.y as f64 / self.zoom,
        )
    }
}

fn item_color(hex: &str) -> Color32 {
    let value = hex
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .unwrap_or(0x0a84ff);
    let [_, r, g, b] = value.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

pub fn swatch(hex: &str) -> Color32 {
    item_color(hex)
}

/// Segitigakan poligon sederhana (boleh cekung) dengan memotong telinga.
fn triangulate(p: &[Pos2]) -> Vec<[usize; 3]> {
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    let mut index: Vec<usize> = (0..p.len()).collect();
    let turn: f32 = (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f32>()
        .signum();
    let mut triangles = Vec::new();
    while index.len() > 3 {
        let n = index.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [index[(i + n - 1) % n], index[i], index[(i + 1) % n]];
            cross(p[a], p[b], p[c]) * turn > 0.0
                && index.iter().all(|&q| {
                    q == a
                        || q == b
                        || q == c
                        || [(a, b), (b, c), (c, a)]
                            .iter()
                            .any(|&(u, v)| cross(p[u], p[v], p[q]) * turn < 0.0)
                })
        });
        // Poligon yang memotong dirinya: berhenti, sisanya tidak diisi.
        let Some(i) = ear else { return triangles };
        triangles.push([index[(i + n - 1) % n], index[i], index[(i + 1) % n]]);
        index.remove(i);
    }
    if let [a, b, c] = index[..] {
        triangles.push([a, b, c]);
    }
    triangles
}

fn fill_polygon(painter: &Painter, points: &[Pos2], tint: Color32) {
    let mut mesh = Mesh::default();
    for &p in points {
        mesh.colored_vertex(p, tint);
    }
    for [a, b, c] in triangulate(points) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    painter.add(Shape::mesh(mesh));
}

fn chip(painter: &Painter, at: Pos2, text: &str) {
    let font = theme::body(tokens::FONT_LABEL);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let area = Rect::from_center_size(at, galley.size() + vec2(12.0, 6.0));
    painter.rect_filled(area, tokens::RADIUS_SM, Color32::from_black_alpha(215));
    painter.galley(area.min + vec2(6.0, 3.0), galley, Color32::WHITE);
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let t = if d.length_sq() == 0.0 {
        0.0
    } else {
        ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0)
    };
    p.distance(a + d * t)
}

fn contains(polygon: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    for i in 0..polygon.len() {
        let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

/// Pusat untuk menaruh label.
fn label_point(kind: Kind, pts: &[Pos2]) -> Pos2 {
    if matches!(kind, Kind::Linear | Kind::Segment | Kind::Arc) && pts.len() >= 2 {
        let total: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
        let mut walked = 0.0;
        for w in pts.windows(2) {
            let length = w[0].distance(w[1]);
            if walked + length >= total / 2.0 && length > 0.0 {
                return w[0] + (w[1] - w[0]) * ((total / 2.0 - walked) / length);
            }
            walked += length;
        }
    }
    let sum = pts.iter().fold(vec2(0.0, 0.0), |s, p| s + p.to_vec2());
    (sum / pts.len().max(1) as f32).to_pos2()
}

impl Viewer {
    /// Halaman dan titik halaman di bawah `pointer`.
    pub(crate) fn locate(&self, view: &Projection, pointer: Pos2) -> Option<(usize, Point)> {
        let (x, y) = view.document(pointer);
        let page = self.page_at(y);
        let &(w, h) = self.sizes.get(page)?;
        let p = [x + w as f64 / 2.0, y - self.tops[page]];
        let inside = (0.0..=w as f64).contains(&p[0]) && (0.0..=h as f64).contains(&p[1]);
        inside.then_some((page, p))
    }

    pub(crate) fn to_screen(&self, view: &Projection, page: usize, p: Point) -> Pos2 {
        let w = self.sizes[page].0 as f64;
        view.screen(p[0] - w / 2.0, p[1] + self.tops[page])
    }

    pub(crate) fn measuring(&self) -> bool {
        self.mode == Mode::Engineering && self.drawing.tool.places_points()
    }

    /// Titik di bawah kursor setelah snap dan ortho. Menyiapkan indeks snap bila belum ada.
    fn aim(
        &mut self,
        ui: &Ui,
        view: &Projection,
        pointer: Pos2,
    ) -> Option<(usize, Point, Option<crate::snap::Kind>)> {
        let (page, raw) = self.locate(view, pointer)?;
        let (alt, shift) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
        if shift
            && let Some(&previous) = self.drawing.points.last()
            && page == self.drawing.page
        {
            return Some((page, takeoff::ortho(previous, raw), None));
        }
        if self.mode != Mode::Engineering || !self.snap_on || alt {
            return Some((page, raw, None));
        }
        match self.snaps.get(&page) {
            Some(index) => {
                let radius = SNAP_RADIUS / self.zoom;
                match index.nearest(kurbo::Point::new(raw[0], raw[1]), radius) {
                    Some((q, kind)) => Some((page, [q.x, q.y], Some(kind))),
                    None => Some((page, raw, None)),
                }
            }
            None => {
                if self.analyzing != Some(page) {
                    self.analyzing = Some(page);
                    self.send(Request::Analyze(page));
                }
                Some((page, raw, None))
            }
        }
    }

    /// Selesaikan gambar garis atau luas bila titiknya cukup.
    pub(crate) fn finish_drawing(&mut self) {
        let Some(kind) = self.drawing.tool.kind() else {
            return;
        };
        if kind == Kind::Count || self.drawing.points.len() < kind.min_points() {
            return;
        }
        let points = std::mem::take(&mut self.drawing.points);
        let (page, deduct) = (self.drawing.page, self.drawing.deduct);
        if let Some(project) = &mut self.project {
            let item = project.takeoff.ensure_item(kind);
            project.takeoff.add_measure(item, page, points, deduct);
        }
    }

    fn place(&mut self, page: usize, p: Point) {
        match self.drawing.tool {
            Tool::Count => {
                let deduct = self.drawing.deduct;
                if let Some(project) = &mut self.project {
                    let item = project.takeoff.ensure_item(Kind::Count);
                    project.takeoff.add_measure(item, page, vec![p], deduct);
                }
            }
            Tool::Linear | Tool::Area | Tool::Calibrate => {
                // Gambar tidak boleh melintasi halaman.
                if !self.drawing.points.is_empty() && self.drawing.page != page {
                    return;
                }
                // Item dibuat di klik pertama agar panel dan pil menunjukkannya.
                if self.drawing.points.is_empty()
                    && let Some(kind) = self.drawing.tool.kind()
                    && let Some(project) = &mut self.project
                {
                    project.takeoff.ensure_item(kind);
                }
                self.drawing.page = page;
                if self.drawing.points.last() != Some(&p) {
                    self.drawing.points.push(p);
                }
                if self.drawing.tool == Tool::Calibrate && self.drawing.points.len() == 2 {
                    let length = distance(self.drawing.points[0], self.drawing.points[1]);
                    self.drawing.points.clear();
                    if length > 0.0 {
                        self.drawing.calibration = Some((page, length));
                        self.dialogs.length.clear();
                    }
                }
            }
            Tool::Select | Tool::Hand => {}
        }
    }

    /// Titik sebuah ukuran di layar, termasuk titik yang sedang diseret.
    fn screen_points(&self, view: &Projection, measure: &takeoff::Measure) -> Vec<Pos2> {
        measure
            .pts
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let p = match self.drawing.drag {
                    Some((id, index, _, to)) if id == measure.id && index == i => to,
                    _ => p,
                };
                self.to_screen(view, measure.page, p)
            })
            .collect()
    }

    /// Ukuran di bawah penunjuk, yang digambar paling akhir didahulukan.
    fn hit(&self, view: &Projection, pointer: Pos2) -> Option<u64> {
        let takeoff = &self.project.as_ref()?.takeoff;
        takeoff.data.measures.iter().rev().find_map(|m| {
            let item = takeoff.item(m.item_id).filter(|i| !i.hidden)?;
            if m.page >= self.sizes.len() {
                return None;
            }
            let pts = self.screen_points(view, m);
            let hit = match item.kind {
                Kind::Count => pts.iter().any(|p| p.distance(pointer) <= GRAB + 3.0),
                Kind::Area => contains(&pts, pointer),
                Kind::Circle if pts.len() >= 2 => {
                    pts[0].distance(pointer) <= pts[0].distance(pts[1])
                }
                _ => pts
                    .windows(2)
                    .any(|w| segment_distance(pointer, w[0], w[1]) <= GRAB),
            };
            hit.then_some(m.id)
        })
    }

    /// Tangani tetikus untuk alat aktif. `true` bila seretan dipakai alat (kanvas tidak digeser).
    pub(crate) fn measure_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        let pointer = response.interact_pointer_pos();
        if self.measuring() {
            if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            // Klik ganda dan klik kanan menyelesaikan; klik pertama pasangan sudah menaruh titik.
            if response.double_clicked() || response.secondary_clicked() {
                self.finish_drawing();
            } else if response.clicked()
                && let Some(pointer) = pointer
                && let Some((page, p, _)) = self.aim(ui, view, pointer)
            {
                self.place(page, p);
            }
            return false;
        }
        if self.drawing.tool != Tool::Select || self.mode != Mode::Engineering {
            return false;
        }
        if response.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(id) = self.drawing.selected
            && let Some(project) = &self.project
            && let Some(m) = project.takeoff.data.measures.iter().find(|m| m.id == id)
            && !project.takeoff.item(m.item_id).is_some_and(|i| i.locked)
        {
            let handle = self
                .screen_points(view, m)
                .iter()
                .position(|p| p.distance(origin) <= GRAB);
            if let Some(index) = handle {
                self.drawing.drag = Some((id, index, m.page, m.pts[index]));
            }
        }
        if let Some((id, index, page, _)) = self.drawing.drag {
            if let Some(pointer) = pointer
                && let Some((on, p, _)) = self.aim(ui, view, pointer)
                && on == page
            {
                self.drawing.drag = Some((id, index, page, p));
            }
            if response.drag_stopped()
                && let Some((id, index, _, p)) = self.drawing.drag.take()
                && let Some(project) = &mut self.project
            {
                project.takeoff.move_point(id, index, p);
            }
            return true;
        }
        if response.clicked()
            && let Some(pointer) = pointer
        {
            self.drawing.selected = self.hit(view, pointer);
            if let Some(id) = self.drawing.selected
                && let Some(project) = &mut self.project
                && let Some(item) = project
                    .takeoff
                    .data
                    .measures
                    .iter()
                    .find(|m| m.id == id)
                    .map(|m| m.item_id)
            {
                project.takeoff.set_active(item);
            }
        }
        false
    }

    /// Gambar semua ukuran, gambar yang sedang dibuat, dan penanda snap.
    pub(crate) fn draw_measures(
        &mut self,
        ui: &Ui,
        painter: &Painter,
        response: &egui::Response,
        view: &Projection,
        pages: std::ops::RangeInclusive<usize>,
    ) {
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|_| response.hovered() || response.dragged());
        let wants_snap = self.mode == Mode::Engineering
            && (self.drawing.tool.places_points() || self.drawing.tool == Tool::Select);
        let aim = match hover {
            Some(pointer) if wants_snap => self.aim(ui, view, pointer),
            _ => None,
        };

        if self.mode == Mode::Engineering
            && let Some(project) = &self.project
        {
            let takeoff = &project.takeoff;
            for m in &takeoff.data.measures {
                let Some(item) = takeoff.item(m.item_id).filter(|i| !i.hidden) else {
                    continue;
                };
                if !pages.contains(&m.page) || m.pts.is_empty() {
                    continue;
                }
                let pts = self.screen_points(view, m);
                let tint = item_color(&item.color);
                let selected = self.drawing.selected == Some(m.id);
                let stroke = Stroke::new(if selected { 3.0 } else { 2.0 }, tint);
                match item.kind {
                    Kind::Count => {
                        for &p in &pts {
                            let radius = if selected { 7.0 } else { 5.0 };
                            painter.circle(p, radius, tint.gamma_multiply(0.75), stroke);
                        }
                    }
                    Kind::Circle if pts.len() >= 2 => {
                        painter.circle(
                            pts[0],
                            pts[0].distance(pts[1]),
                            tint.gamma_multiply(0.2),
                            stroke,
                        );
                    }
                    _ => {
                        if item.kind == Kind::Area {
                            let alpha = if m.deduct { 0.05 } else { 0.2 };
                            fill_polygon(painter, &pts, tint.gamma_multiply(alpha));
                        }
                        let mut line = pts.clone();
                        if item.kind == Kind::Area {
                            line.push(pts[0]);
                        }
                        if m.deduct {
                            painter.extend(Shape::dashed_line(&line, stroke, 6.0, 4.0));
                        } else {
                            painter.add(Shape::line(line, stroke));
                        }
                    }
                }
                if item.kind != Kind::Count
                    && let Some(q) = takeoff.quantity(m)
                {
                    let sign = if m.deduct { "−" } else { "" };
                    let text = format!("{sign}{}", format_quantity(q, item.kind.unit()));
                    chip(painter, label_point(item.kind, &pts), &text);
                }
                if selected {
                    for &p in &pts {
                        painter.circle(p, 4.5, Color32::WHITE, Stroke::new(2.0, tint));
                    }
                }
            }
        }

        self.draw_draft(painter, view, aim.map(|(page, p, _)| (page, p)));

        if let Some((page, p, Some(kind))) = aim {
            crate::viewer::marker(painter, self.to_screen(view, page, p), kind);
        }
    }

    fn draw_draft(&self, painter: &Painter, view: &Projection, aim: Option<(usize, Point)>) {
        if self.drawing.points.is_empty() || self.drawing.page >= self.sizes.len() {
            return;
        }
        let page = self.drawing.page;
        let mut points = self.drawing.points.clone();
        if let Some((on, p)) = aim
            && on == page
        {
            points.push(p);
        }
        let screen: Vec<Pos2> = points
            .iter()
            .map(|&p| self.to_screen(view, page, p))
            .collect();
        let accent = color(palette(painter.ctx()).accent);
        let stroke = Stroke::new(2.0, accent);
        if self.drawing.tool == Tool::Area && screen.len() >= 3 {
            fill_polygon(painter, &screen, accent.gamma_multiply(0.15));
            painter.extend(Shape::dashed_line(
                &[screen[screen.len() - 1], screen[0]],
                stroke,
                5.0,
                4.0,
            ));
        }
        painter.add(Shape::line(screen.clone(), stroke));
        for &p in &screen {
            painter.circle(p, 3.5, Color32::WHITE, stroke);
        }
        // Angka berjalan selama menggambar.
        let scale = self
            .project
            .as_ref()
            .and_then(|p| p.takeoff.scale_at(page, points.first().copied()));
        if let Some(s) = scale
            && screen.len() >= 2
        {
            let text = if self.drawing.tool == Tool::Area && points.len() >= 3 {
                format_quantity(takeoff::polygon_area(&points) * s * s, Unit::Square)
            } else {
                format_quantity(polyline_length(&points) * s, Unit::Metre)
            };
            chip(painter, screen[screen.len() - 1] + vec2(0.0, -20.0), &text);
        }
    }

    /// Pintasan mode Engineering. `true` bila Esc sudah dipakai.
    pub(crate) fn measure_keys(&mut self, ctx: &egui::Context) -> bool {
        if ctx.egui_wants_keyboard_input() || self.dialogs.any_open() || self.recoverable.is_some()
        {
            return false;
        }
        let command = ctx.input(|i| i.modifiers.command);
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if command {
            let shift = ctx.input(|i| i.modifiers.shift);
            if pressed(Key::Z) && !shift {
                self.undo();
            } else if pressed(Key::Y) || (pressed(Key::Z) && shift) {
                self.redo();
            }
            return false;
        }
        if self.mode != Mode::Engineering || self.project.is_none() {
            return false;
        }
        for (key, tool) in [
            (Key::V, Tool::Select),
            (Key::S, Tool::Calibrate),
            (Key::C, Tool::Count),
            (Key::L, Tool::Linear),
            (Key::A, Tool::Area),
        ] {
            if pressed(key) {
                self.set_tool(tool);
            }
        }
        if pressed(Key::D) {
            self.drawing.deduct = !self.drawing.deduct;
        }
        if pressed(Key::Enter) {
            self.finish_drawing();
        }
        if pressed(Key::Backspace) {
            self.drawing.points.pop();
        }
        if pressed(Key::Delete) {
            self.delete_selected();
        }
        // Esc bertahap: batal gambar, lepas pilihan, matikan Deduct, kembali ke Pilih.
        if pressed(Key::Escape) {
            if !self.drawing.points.is_empty() {
                self.drawing.cancel();
            } else if self.drawing.selected.is_some() {
                self.drawing.selected = None;
            } else if self.drawing.deduct {
                self.drawing.deduct = false;
            } else if self.drawing.tool != Tool::Select {
                self.set_tool(Tool::Select);
            } else {
                return false;
            }
            return true;
        }
        false
    }

    pub(crate) fn set_tool(&mut self, tool: Tool) {
        if self.drawing.tool != tool {
            self.drawing.cancel();
            self.drawing.tool = tool;
            if tool != Tool::Select {
                self.drawing.selected = None;
            }
        }
    }

    /// Saat menggambar, urungkan membuang titik terakhir.
    pub(crate) fn undo(&mut self) {
        if self.drawing.points.pop().is_some() {
            return;
        }
        if let Some(project) = &mut self.project
            && let Some(label) = project.takeoff.undo()
        {
            self.drawing.selected = None;
            self.toast(format!("Diurungkan: {label}"), false);
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(project) = &mut self.project
            && let Some(label) = project.takeoff.redo()
        {
            self.drawing.selected = None;
            self.toast(format!("Diulangi: {label}"), false);
        }
    }

    pub(crate) fn delete_selected(&mut self) {
        let Some(id) = self.drawing.selected else {
            return;
        };
        let removed = self
            .project
            .as_mut()
            .is_some_and(|p| p.takeoff.remove_measure(id));
        if removed {
            self.drawing.selected = None;
            self.toast("Ukuran dihapus".into(), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn area(p: &[Pos2]) -> f32 {
        triangulate(p)
            .iter()
            .map(|&[a, b, c]| {
                let (u, v) = (p[b] - p[a], p[c] - p[a]);
                (u.x * v.y - u.y * v.x).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn triangulation_covers_concave_polygons_in_both_directions() {
        // Bentuk L: 10x10 dikurangi 5x5.
        let l = [
            pos2(0., 0.),
            pos2(10., 0.),
            pos2(10., 5.),
            pos2(5., 5.),
            pos2(5., 10.),
            pos2(0., 10.),
        ];
        assert_eq!(area(&l), 75.0);
        let mut reversed = l;
        reversed.reverse();
        assert_eq!(area(&reversed), 75.0);
        assert!(contains(&l, pos2(2., 8.)) && !contains(&l, pos2(8., 8.)));
    }
}
