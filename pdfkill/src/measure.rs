//! Alat ukur di kanvas: menaruh titik, menggambar hasil, memilih dan menggeser titik.

use eframe::egui::{
    self, Color32, CursorIcon, Key, Mesh, Painter, Pos2, Rect, Shape, Stroke, Ui, vec2,
};
use hayro::kurbo;

use crate::progress::{self, MarkTool};
use crate::takeoff::{
    self, DimKind, Dimension, Kind, Point, Unit, arc_points, distance, format_quantity,
    polyline_length,
};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, PanelTab, Viewer};
use crate::worker::Request;

/// Warna garis dimensi (sama dengan aplikasi lama).
const DIM_COLOR: Color32 = Color32::from_rgb(0x00, 0xa9, 0x9d);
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
    /// Ruas lepas: tiap dua klik satu ukuran.
    Segment,
    /// Pusat lalu titik tepi.
    Circle,
    /// Awal, titik lewat, akhir.
    Arc,
    Dimension(DimKind),
    Calibrate,
    /// Periksa skala dengan jarak yang diketahui.
    Verify,
    /// Kotak berskala sendiri.
    Region,
    /// Titik acuan koordinat.
    Coordinate,
    /// Penanda progres.
    Mark(MarkTool),
    /// Klik di dalam ruangan: luas takeoff dari garis vektor halaman.
    Room,
    /// Klik di dalam ruangan: area penanda progres dari garis vektor halaman.
    RoomMark,
    /// Empat sudut persegi panjang bergambar miring (koreksi perspektif).
    Rectify,
    /// Kotak contoh; semua simbol serupa di halaman dihitung.
    Find,
    /// Kotak area yang dibaca di semua lembar.
    Zone,
    /// Titik yang sama di gambar lama lalu baru: menyejajarkan tumpukan revisi.
    Align,
    /// Dua titik lalu elevasinya: kemiringan dalam persen dan derajat.
    Slope,
}

impl Tool {
    pub fn places_points(self) -> bool {
        !matches!(self, Tool::Select | Tool::Hand)
    }

    pub fn kind(self) -> Option<Kind> {
        match self {
            Tool::Count => Some(Kind::Count),
            Tool::Linear => Some(Kind::Linear),
            Tool::Area => Some(Kind::Area),
            Tool::Segment => Some(Kind::Segment),
            Tool::Circle => Some(Kind::Circle),
            Tool::Arc => Some(Kind::Arc),
            _ => None,
        }
    }

    /// Alat yang membuat item bertipe `kind`.
    pub fn for_kind(kind: Kind) -> Tool {
        match kind {
            Kind::Count => Tool::Count,
            Kind::Linear => Tool::Linear,
            Kind::Area => Tool::Area,
            Kind::Segment => Tool::Segment,
            Kind::Circle => Tool::Circle,
            Kind::Arc => Tool::Arc,
        }
    }

    /// Jumlah klik yang langsung menyelesaikan gambar; `None` bila ditutup dengan Enter.
    fn fixed_points(self) -> Option<usize> {
        match self {
            Tool::Segment | Tool::Circle | Tool::Calibrate | Tool::Verify | Tool::Region => Some(2),
            Tool::Arc => Some(3),
            Tool::Dimension(kind) => Some(kind.points()),
            Tool::Coordinate => Some(1),
            Tool::Rectify => Some(4),
            Tool::Find => Some(2),
            Tool::Zone => Some(2),
            Tool::Align => Some(4),
            Tool::Slope => Some(2),
            Tool::Mark(mark) => mark.clicks(),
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
            Tool::Segment => "Ruas",
            Tool::Circle => "Lingkaran",
            Tool::Arc => "Busur",
            Tool::Dimension(DimKind::Distance) => "Dimensi",
            Tool::Dimension(kind) => kind.label(),
            Tool::Calibrate => "Kalibrasi",
            Tool::Verify => "Verifikasi skala",
            Tool::Region => "Region berskala",
            Tool::Coordinate => "Titik acuan",
            Tool::Mark(mark) => mark.label(),
            Tool::Room => "Ruangan",
            Tool::RoomMark => "Area otomatis",
            Tool::Rectify => "Koreksi perspektif",
            Tool::Find => "Cari simbol",
            Tool::Zone => "Baca area",
            Tool::Align => "Titik acuan revisi",
            Tool::Slope => "Kemiringan",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Tool::Calibrate | Tool::Verify => "Klik dua titik yang jaraknya diketahui",
            Tool::Region => "Klik dua sudut berseberangan",
            Tool::Zone => {
                "Klik dua sudut kotak di sekitar tulisan (skala, nomor, atau judul gambar)"
            }
            Tool::Align => {
                "Klik satu titik di gambar LAMA, lalu titik yang sama di gambar BARU; pasangan kedua (opsional) menghitung skala dan putaran"
            }
            Tool::Slope => "Klik dua titik, lalu isi elevasinya",
            Tool::Find => "Tarik kotak: area yang dipindai, lalu satu simbol contoh",
            Tool::Rectify => {
                "Klik empat sudut persegi panjang: kiri atas, kanan atas, kanan bawah, kiri bawah"
            }
            Tool::Coordinate => "Klik titik yang koordinatnya diketahui",
            Tool::Count => "Klik tiap benda",
            Tool::Segment => "Tiap dua klik satu ruas",
            Tool::Circle => "Klik pusat, lalu tepi",
            Tool::Arc => "Klik awal, titik lewat, akhir",
            Tool::Dimension(DimKind::Radius) => "Klik pusat, lalu tepi",
            Tool::Dimension(DimKind::Angle) => "Klik lengan, titik sudut, lengan",
            Tool::Dimension(_) => "Klik dua titik",
            Tool::Mark(mark) => mark.hint(),
            Tool::Room | Tool::RoomMark => "Klik di dalam ruangan yang dindingnya tertutup",
            _ => "Klik titik · Enter selesai · Alt tanpa snap",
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

pub(crate) fn fill_polygon(painter: &Painter, points: &[Pos2], tint: Color32) {
    let mut mesh = Mesh::default();
    for &p in points {
        mesh.colored_vertex(p, tint);
    }
    for [a, b, c] in triangulate(points) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    painter.add(Shape::mesh(mesh));
}

// Per utas, seperti format angka: tampilan hanya di satu utas.
thread_local! {
    static LABEL_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

thread_local! {
    /// Zoom kanvas saat ini; dipakai ukuran label otomatis.
    static LABEL_ZOOM: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    static LABEL_AUTO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `percent` 0 = otomatis: label mengecil saat gambar diperkecil agar tidak menutupi elemen.
pub(crate) fn set_label_percent(percent: u32) {
    LABEL_AUTO.set(percent == 0);
    LABEL_SCALE.set((percent as f32 / 100.0).clamp(0.5, 3.0));
}

pub(crate) fn set_label_zoom(zoom: f32) {
    LABEL_ZOOM.set(zoom);
}

fn label_scale() -> f32 {
    if LABEL_AUTO.get() {
        LABEL_ZOOM.get().clamp(0.55, 1.1)
    } else {
        LABEL_SCALE.get()
    }
}

/// Ukuran kotak label `text` di layar pada skala `k`.
pub(crate) fn chip_size_at(painter: &Painter, text: &str, k: f32) -> egui::Vec2 {
    let galley = painter.layout_no_wrap(text.to_owned(), chip_font(k), Color32::WHITE);
    galley.size() + vec2(12.0, 6.0) * k
}

// Dibulatkan setengah piksel agar zoom tidak membuat ratusan ukuran huruf di atlas.
fn chip_font(k: f32) -> egui::FontId {
    theme::body(((tokens::FONT_LABEL * k * 2.0).round() / 2.0).max(1.0))
}

pub(crate) fn chip(painter: &Painter, at: Pos2, text: &str) {
    chip_at(painter, at, text, label_scale());
}

pub(crate) fn chip_at(painter: &Painter, at: Pos2, text: &str, k: f32) {
    let galley = painter.layout_no_wrap(text.to_owned(), chip_font(k), Color32::WHITE);
    let area = Rect::from_center_size(at, galley.size() + vec2(12.0, 6.0) * k);
    painter.rect_filled(
        area,
        tokens::RADIUS_SM * k.min(1.0),
        Color32::from_black_alpha(215),
    );
    painter.galley(area.min + vec2(6.0, 3.0) * k, galley, Color32::WHITE);
}

pub(crate) fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let t = if d.length_sq() == 0.0 {
        0.0
    } else {
        ((p - a).dot(d) / d.length_sq()).clamp(0.0, 1.0)
    };
    p.distance(a + d * t)
}

pub(crate) fn contains(polygon: &[Pos2], p: Pos2) -> bool {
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

/// Kaca pembesar: gambar kecil halaman di sekitar kursor, diperbesar 3 kali.
#[derive(Default)]
pub struct Loupe {
    pub texture: Option<egui::TextureHandle>,
    pub busy: bool,
    /// Posisi layar, halaman, dan skala permintaan terakhir.
    last: Option<(Pos2, usize, f32)>,
}

/// Diameter menurut desain (bab Kaca pembesar).
const LOUPE_SIZE: f32 = 128.0;
const LOUPE_ZOOM: f32 = 3.0;

impl Viewer {
    /// Minta gambar baru bila kursor sudah bergeser cukup jauh dan tidak ada permintaan jalan.
    fn update_loupe(&mut self, view: &Projection, ppp: f32, page: usize, p: Point, pointer: Pos2) {
        let here = self.to_screen(view, page, p);
        let per_unit = (self.to_screen(view, page, [p[0] + 1.0, p[1]]).x - here.x).abs();
        if self.loupe.busy || per_unit <= 0.0 {
            return;
        }
        if let Some((at, on, scale)) = self.loupe.last
            && on == page
            && at.distance(pointer) < 4.0
            && (scale - per_unit).abs() < 1e-3
        {
            return;
        }
        let half = f64::from(LOUPE_SIZE / (2.0 * LOUPE_ZOOM * per_unit));
        let rect = [p[0] - half, p[1] - half, p[0] + half, p[1] + half];
        self.loupe.busy = true;
        self.loupe.last = Some((pointer, page, per_unit));
        let scale = per_unit * LOUPE_ZOOM * ppp;
        self.send(Request::Grab(page, rect, crate::worker::Grab::Loupe(scale)));
    }

    fn draw_loupe(&self, painter: &Painter, pointer: Pos2) {
        let Some(texture) = &self.loupe.texture else {
            return;
        };
        let t = palette(painter.ctx());
        let area = painter.clip_rect();
        let size = egui::Vec2::splat(LOUPE_SIZE);
        // Di kanan atas kursor (desain "Kaca pembesar saat mengukur"); pindah bila tidak muat.
        let gap = tokens::SPACE_6 + tokens::SPACE_1;
        let mut min = pointer + vec2(gap, -gap - size.y);
        if min.x + size.x > area.right() {
            min.x = pointer.x - gap - size.x;
        }
        if min.y < area.top() {
            min.y = pointer.y + gap;
        }
        let rect = Rect::from_min_size(min, size);
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let round = egui::CornerRadius::same((LOUPE_SIZE / 2.0) as u8);
        let shape = egui::epaint::RectShape::filled(rect, round, Color32::WHITE)
            .with_texture(texture.id(), uv);
        painter.add(shape);
        // Cincin digambar terpisah: garis tepi pada bentuk bertekstur membuat egui panik.
        painter.circle_stroke(
            rect.center(),
            LOUPE_SIZE / 2.0,
            Stroke::new(2.0, color(t.accent)),
        );
        let ink = Stroke::new(1.0, color(t.accent));
        let c = rect.center();
        painter.hline(c.x - tokens::SPACE_2..=c.x + tokens::SPACE_2, c.y, ink);
        painter.vline(c.x, c.y - tokens::SPACE_2..=c.y + tokens::SPACE_2, ink);
    }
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
    pub(crate) fn aim(
        &mut self,
        ui: &Ui,
        view: &Projection,
        pointer: Pos2,
    ) -> Option<(usize, Point, Option<crate::snap::Kind>)> {
        let (page, raw) = self.locate(view, pointer)?;
        let (alt, shift) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
        let previous = self
            .drawing
            .points
            .last()
            .copied()
            .filter(|_| page == self.drawing.page);
        // Titik gambar yang sedang dibuat juga bisa disnap, agar garis dapat ditutup tepat.
        if self.mode == Mode::Engineering
            && self.snap_on
            && !alt
            && previous.is_some()
            && let Some((_, earlier)) = self.drawing.points.split_last()
        {
            let radius = SNAP_RADIUS / self.zoom;
            let gap = |q: &Point| (q[0] - raw[0]).hypot(q[1] - raw[1]);
            let own = earlier.iter().filter(|q| gap(q) <= radius);
            if let Some(&q) = own.min_by(|a, b| gap(a).total_cmp(&gap(b))) {
                return Some((page, q, Some(crate::snap::Kind::Vertex)));
            }
        }
        let locked = previous.filter(|_| shift || self.ortho_on);
        // Polar: dikunci ke kelipatan 45 derajat bila sudah dekat; snap tetap didahulukan.
        let free = match previous {
            Some(previous) if locked.is_some() => takeoff::ortho(previous, raw),
            Some(previous) if self.polar_on => takeoff::polar(previous, raw),
            _ => raw,
        };
        if self.mode != Mode::Engineering || !self.snap_on || alt {
            return Some((page, free, None));
        }
        match self.snaps.get(&page) {
            Some(index) => {
                let radius = SNAP_RADIUS / self.zoom;
                let near = |p: Point| index.nearest(kurbo::Point::new(p[0], p[1]), radius);
                match near(raw).or_else(|| locked.and_then(|_| near(free))) {
                    Some((q, kind)) => {
                        // Terkunci tegak lurus: garis tetap lurus, panjangnya mengikuti snap.
                        let p = match locked {
                            Some(a) if free[1] == a[1] => [q.x, a[1]],
                            Some(a) => [a[0], q.y],
                            None => [q.x, q.y],
                        };
                        Some((page, p, Some(kind)))
                    }
                    None => Some((page, free, None)),
                }
            }
            None => {
                if self.analyzing != Some(page) {
                    self.analyzing = Some(page);
                    self.send(Request::Analyze(page));
                }
                Some((page, free, None))
            }
        }
    }

    /// Selesaikan gambar bila titiknya cukup.
    pub(crate) fn finish_drawing(&mut self) {
        let tool = self.drawing.tool;
        if let Tool::Mark(mark) = tool {
            self.finish_mark(mark);
            return;
        }
        let needed = match tool {
            Tool::Dimension(kind) => kind.points(),
            _ => match tool.kind() {
                Some(kind) if kind != Kind::Count => kind.min_points(),
                _ => return,
            },
        };
        if self.drawing.points.len() < needed {
            return;
        }
        let points = std::mem::take(&mut self.drawing.points);
        let (page, deduct) = (self.drawing.page, self.drawing.deduct);
        let Some(project) = &mut self.project else {
            return;
        };
        if let Tool::Dimension(kind) = tool {
            project.takeoff.show_dimensions(true);
            project.takeoff.add_dimension(page, points, kind);
        } else if let Some(kind) = tool.kind() {
            let item = project.takeoff.ensure_item(kind);
            project.takeoff.add_measure(item, page, points, deduct);
        }
    }

    /// Jadikan titik yang sudah diklik sebuah penanda progres.
    fn finish_mark(&mut self, mark: MarkTool) {
        let shape = mark.shape();
        if self.drawing.points.len() < mark.clicks().unwrap_or(shape.min_points()) {
            return;
        }
        let mut points = std::mem::take(&mut self.drawing.points);
        if mark == MarkTool::Free {
            points = progress::simplify(&points, 1.2 / self.zoom);
        }
        self.add_marker(self.drawing.page, shape, mark.outline(&points));
    }

    /// Cap "Tahap aktif" untuk penanda baru di halaman ini. Lembar lain hanya dicap bila
    /// pekerjaan dan tahapnya sama.
    fn active_stamp(&mut self, page: usize) -> Option<progress::Stamp> {
        let active = self.marks.active.as_ref()?;
        let project = self.project.as_ref()?;
        let source = project.progress.sheet(active.page)?;
        let same = project
            .progress
            .sheet(page)
            .is_some_and(|s| s.work == source.work && s.stages == source.stages);
        let date = progress::parse_date(&active.date);
        let stage = if source.stages.iter().any(|s| s.id == active.stage) {
            active.stage.clone()
        } else {
            source.stages.first()?.id.clone()
        };
        let sheet_number = active.page + 1;
        match date {
            Some(date) if same => Some(progress::Stamp { stage, date }),
            Some(_) => {
                self.toast(
                    format!("Tahap aktif hanya untuk lembar {sheet_number}; tanpa tanggal"),
                    false,
                );
                None
            }
            None => {
                self.toast("Tanggal tahap aktif tidak dikenali".into(), false);
                None
            }
        }
    }

    fn add_marker(&mut self, page: usize, shape: progress::Shape, points: Vec<Point>) {
        let stamp = self.active_stamp(page);
        let Some(project) = &mut self.project else {
            return;
        };
        project.progress.set_shown(true);
        let id = project
            .progress
            .add(page, shape, points, Default::default(), stamp.as_ref());
        if let Some(id) = id {
            self.select_new_mark(id);
        }
    }

    /// Deteksi ruangan di titik klik dan jadikan luas takeoff atau area penanda progres.
    fn place_room(&mut self, page: usize, p: Point, marker: bool) {
        let result = self.room_at(page, p);
        let room = match result {
            Ok(room) => room,
            Err(message) => {
                self.toast(message, false);
                return;
            }
        };
        let points: Vec<Point> = room.pts;
        if marker {
            self.add_marker(page, progress::Shape::Poly, points);
        } else {
            let deduct = self.drawing.deduct;
            if let Some(project) = &mut self.project {
                let item = project.takeoff.ensure_item(Kind::Area);
                project.takeoff.add_measure(item, page, points, deduct);
            }
        }
        if room.low_confidence {
            self.toast(
                "Ruangan terdeteksi; periksa batasnya (keyakinan rendah)".into(),
                false,
            );
        }
    }

    fn room_at(&self, page: usize, p: Point) -> Result<crate::rooms::Room, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let pdf =
            hayro::hayro_syntax::Pdf::new(project.pdf.clone()).map_err(|e| format!("{e:?}"))?;
        let pages = pdf.pages();
        let sheet = pages.get(page).ok_or("Halaman tidak ada")?;
        let content = crate::extract::page_content(
            sheet,
            &hayro::hayro_interpret::InterpreterCache::new(),
            &hayro::hayro_interpret::InterpreterSettings::default(),
        );
        let raster = project.takeoff.raster(page);
        if content.segs.is_empty() && raster.is_empty() {
            return Err(
                "Halaman ini tidak punya garis vektor (pindaian); gambar luasnya manual".into(),
            );
        }
        let segs: Vec<[[f64; 2]; 2]> = content
            .segs
            .iter()
            .chain(&raster)
            .map(|[a, b]| [[a.x, a.y], [b.x, b.y]])
            .collect();
        let (w, h) = sheet.render_dimensions();
        crate::rooms::detect(&segs, p, (f64::from(w), f64::from(h)))
            .map_err(|m| m.message().to_owned())
    }

    /// Klik pada penanda titik yang sudah ada memilihnya, tidak menumpuk titik baru.
    fn place_point(&mut self, page: usize, p: Point) {
        let (w, h) = self.sizes[page];
        let Some(project) = &self.project else {
            return;
        };
        let radius = project.progress.auto_radius(page, (w as f64, h as f64));
        if let Some(id) = project.progress.point_at(page, p, radius) {
            self.marks.selected = [id].into();
            return;
        }
        let stamp = self.active_stamp(page);
        let Some(project) = &mut self.project else {
            return;
        };
        project.progress.set_shown(true);
        let extra = progress::point_extra(radius);
        let id = project
            .progress
            .add(page, progress::Shape::Point, vec![p], extra, stamp.as_ref());
        if let Some(id) = id {
            self.select_new_mark(id);
        }
    }

    fn place(&mut self, page: usize, p: Point) {
        let tool = self.drawing.tool;
        if !tool.places_points() || tool == Tool::Mark(MarkTool::Free) {
            return;
        }
        if tool == Tool::Mark(MarkTool::Point) {
            self.place_point(page, p);
            return;
        }
        if matches!(tool, Tool::Room | Tool::RoomMark) {
            self.place_room(page, p, tool == Tool::RoomMark);
            return;
        }
        if tool == Tool::Count {
            let deduct = self.drawing.deduct;
            if let Some(project) = &mut self.project {
                let item = project.takeoff.ensure_item(Kind::Count);
                project.takeoff.add_measure(item, page, vec![p], deduct);
            }
            return;
        }
        // Gambar tidak boleh melintasi halaman.
        if !self.drawing.points.is_empty() && self.drawing.page != page {
            return;
        }
        // Item dibuat di klik pertama agar panel dan pil menunjukkannya.
        if self.drawing.points.is_empty()
            && let Some(kind) = tool.kind()
            && let Some(project) = &mut self.project
        {
            project.takeoff.ensure_item(kind);
        }
        self.drawing.page = page;
        if self.drawing.points.last() == Some(&p) {
            return;
        }
        // Klik titik awal menutup luas.
        let closes = tool == Tool::Area || tool == Tool::Mark(MarkTool::Area);
        if closes && self.drawing.points.len() >= 3 && self.drawing.points[0] == p {
            self.finish_drawing();
            return;
        }
        self.drawing.points.push(p);
        if tool == Tool::Align && self.drawing.points.len() == 2 {
            self.align_first_pair();
            return;
        }
        if tool.fixed_points() != Some(self.drawing.points.len()) {
            return;
        }
        if tool == Tool::Coordinate {
            self.drawing.points.clear();
            self.open_coordinate(page, p);
        } else if tool == Tool::Align {
            self.open_align_pairs();
        } else if tool == Tool::Slope {
            let (a, b) = (self.drawing.points[0], self.drawing.points[1]);
            self.drawing.points.clear();
            self.open_slope(page, a, b);
        } else if tool == Tool::Zone {
            let (a, b) = (self.drawing.points[0], self.drawing.points[1]);
            self.drawing.points.clear();
            self.open_zone(page, a, b);
        } else if tool == Tool::Find {
            let (a, b) = (self.drawing.points[0], self.drawing.points[1]);
            self.drawing.points.clear();
            self.find_request = Some((page, a, b, None));
        } else if tool == Tool::Rectify {
            let pts = [
                self.drawing.points[0],
                self.drawing.points[1],
                self.drawing.points[2],
                self.drawing.points[3],
            ];
            self.drawing.points.clear();
            self.open_page_tool_with(crate::pages::PageOp::Rectify, (page + 1).to_string());
            if let Some(form) = &mut self.dialogs.pages {
                form.rect = Some(pts);
            }
        } else if tool == Tool::Region {
            let pts = [self.drawing.points[0], self.drawing.points[1]];
            self.drawing.points.clear();
            self.open_region(page, pts);
        } else if tool == Tool::Verify {
            let length = distance(self.drawing.points[0], self.drawing.points[1]);
            self.drawing.points.clear();
            if length > 0.0 {
                self.open_verify(page, length);
            }
        } else if tool == Tool::Calibrate {
            let length = distance(self.drawing.points[0], self.drawing.points[1]);
            self.drawing.points.clear();
            if length > 0.0 {
                self.drawing.calibration = Some((page, length));
                self.dialogs.length.clear();
            }
        } else {
            self.finish_drawing();
        }
    }

    /// Posisi titik, mengikuti seretan yang belum dilepas.
    fn dragged(&self, id: u64, index: usize, p: Point) -> Point {
        match self.drawing.drag {
            Some((on, i, _, to)) if on == id && i == index => to,
            _ => p,
        }
    }

    /// Item yang digambar: tidak disembunyikan dan lolos "solo".
    fn item_visible(&self, item: &takeoff::Item) -> bool {
        !item.hidden && self.takeoff_state.solo.is_none_or(|id| id == item.id)
    }

    /// Titik sebuah ukuran di layar, termasuk titik yang sedang diseret.
    pub(crate) fn screen_points(&self, view: &Projection, measure: &takeoff::Measure) -> Vec<Pos2> {
        measure
            .pts
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let p = self.dragged(measure.id, i, p);
                self.to_screen(view, measure.page, p)
            })
            .collect()
    }

    /// Ukuran atau dimensi di bawah penunjuk, yang digambar paling akhir didahulukan.
    fn hit(&self, view: &Projection, pointer: Pos2) -> Option<u64> {
        let takeoff = &self.project.as_ref()?.takeoff;
        // Halaman yang tidak digambar tidak boleh ikut terpilih.
        let only = self.only_page();
        let near = |line: &[Pos2]| {
            line.windows(2)
                .any(|w| segment_distance(pointer, w[0], w[1]) <= GRAB)
        };
        if takeoff.dimensions_shown() {
            let dimension = takeoff.data.dimensions.iter().rev().find(|d| {
                d.page < self.sizes.len()
                    && only.is_none_or(|p| p == d.page)
                    && self
                        .dimension_lines(view, d)
                        .is_some_and(|(lines, _)| lines.iter().any(|l| near(l)))
            });
            if let Some(d) = dimension {
                return Some(d.id);
            }
        }
        takeoff.data.measures.iter().rev().find_map(|m| {
            let item = takeoff.item(m.item_id).filter(|i| self.item_visible(i))?;
            if m.page >= self.sizes.len()
                || only.is_some_and(|p| p != m.page)
                || (m.deduct && !takeoff.deduct_shown())
            {
                return None;
            }
            let pts = self.screen_points(view, m);
            let hit = match item.kind {
                Kind::Count => pts.iter().any(|p| p.distance(pointer) <= GRAB + 3.0),
                // Tepi area yang terpilih ikut kena, agar klik ganda di tepi bisa menyisipkan titik.
                Kind::Area => {
                    contains(&pts, pointer)
                        || (self.drawing.selected == Some(m.id)
                            && near(&[pts.as_slice(), &pts[..1]].concat()))
                }
                Kind::Circle if pts.len() >= 2 => {
                    pts[0].distance(pointer) <= pts[0].distance(pts[1])
                }
                Kind::Arc => near(&self.arc_on_screen(view, m.page, &m.pts)),
                _ => near(&pts),
            };
            hit.then_some(m.id)
        })
    }

    /// Klik ganda pada ukuran Garis/Luas yang terpilih: di titik sudut menghapusnya,
    /// di tepi menyisipkan titik baru. `true` bila ada yang berubah.
    fn edit_vertices(&mut self, view: &Projection, pointer: Pos2) -> bool {
        let Some(id) = self.drawing.selected else {
            return false;
        };
        let Some(project) = &self.project else {
            return false;
        };
        let Some(m) = project.takeoff.data.measures.iter().find(|m| m.id == id) else {
            return false;
        };
        let Some(kind) = project.takeoff.item(m.item_id).map(|i| i.kind) else {
            return false;
        };
        let pts = self.screen_points(view, m);
        let page = m.page;
        if !matches!(kind, Kind::Linear | Kind::Area) || pts.len() < 2 {
            return false;
        }
        let Some(project) = &mut self.project else {
            return false;
        };
        match vertex_or_edge(&pts, pointer, kind == Kind::Area) {
            Some(Spot::Vertex(index)) => project.takeoff.remove_point(id, index),
            Some(Spot::Edge(index, at)) => {
                let Some((on, p)) = self.locate(view, at) else {
                    return false;
                };
                on == page
                    && self
                        .project
                        .as_mut()
                        .is_some_and(|pr| pr.takeoff.insert_point(id, index, p))
            }
            None => false,
        }
    }

    /// Klik ganda pada penanda Progres: sama seperti `edit_vertices`. Dicari di bawah kursor,
    /// sebab klik pertamanya bisa justru melepas pilihan.
    fn edit_mark_vertices(&mut self, view: &Projection, pointer: Pos2) -> bool {
        let Some(id) = self.marker_at(view, pointer) else {
            return false;
        };
        self.marks.selected.clear();
        self.marks.toggle(id);
        let Some(m) = self.project.as_ref().and_then(|p| p.progress.marker(id)) else {
            return false;
        };
        // Garis bebas dan lingkaran bertitik banyak tidak punya pegangan, jadi dilewati.
        if m.shape == crate::progress::Shape::Point
            || m.pts.len() > crate::progress_view::MAX_HANDLES
        {
            return false;
        }
        let (page, closed) = (m.page, m.shape == crate::progress::Shape::Poly);
        let pts: Vec<Pos2> = m
            .pts
            .iter()
            .map(|&p| self.to_screen(view, page, p))
            .collect();
        match vertex_or_edge(&pts, pointer, closed) {
            Some(Spot::Vertex(index)) => self
                .project
                .as_mut()
                .is_some_and(|p| p.progress.remove_point(id, index)),
            Some(Spot::Edge(index, at)) => {
                let Some((on, p)) = self.locate(view, at) else {
                    return false;
                };
                on == page
                    && self
                        .project
                        .as_mut()
                        .is_some_and(|pr| pr.progress.insert_point(id, index, p))
            }
            None => false,
        }
    }

    fn arc_on_screen(&self, view: &Projection, page: usize, pts: &[Point]) -> Vec<Pos2> {
        let points = match pts {
            &[a, b, c] => arc_points(a, b, c),
            _ => pts.to_vec(),
        };
        points
            .into_iter()
            .map(|p| self.to_screen(view, page, p))
            .collect()
    }

    /// Garis-garis dimensi di layar dan letak labelnya.
    fn dimension_lines(&self, view: &Projection, d: &Dimension) -> Option<(Vec<Vec<Pos2>>, Pos2)> {
        let kind = d.kind();
        if d.pts.len() < kind.points() || d.page >= self.sizes.len() {
            return None;
        }
        let p: Vec<Pos2> = d
            .pts
            .iter()
            .enumerate()
            .map(|(i, &p)| self.to_screen(view, d.page, self.dragged(d.id, i, p)))
            .collect();
        if kind == DimKind::Angle {
            let [a, v, b] = [p[0], p[1], p[2]];
            let radius = v.distance(a).min(v.distance(b)) * 0.4;
            let from = (a - v).angle();
            let mut sweep = (b - v).angle() - from;
            // Lengkung mengikuti sudut yang lebih kecil.
            if sweep > std::f32::consts::PI {
                sweep -= std::f32::consts::TAU;
            } else if sweep < -std::f32::consts::PI {
                sweep += std::f32::consts::TAU;
            }
            let arc: Vec<Pos2> = (0..=24)
                .map(|i| v + egui::Vec2::angled(from + sweep * i as f32 / 24.0) * radius)
                .collect();
            let label = v + egui::Vec2::angled(from + sweep / 2.0) * (radius * 1.45 + 8.0);
            return Some((vec![vec![a, v], vec![v, b], arc], label));
        }
        let (a, b) = (p[0], p[1]);
        let along = (b - a).normalized();
        let tick = vec2(-along.y, along.x) * 6.0;
        let end = |q: Pos2| vec![q - tick, q + tick];
        let mut lines = vec![vec![a, b], end(b)];
        if kind == DimKind::Radius {
            lines.push(vec![a - vec2(7.0, 0.0), a + vec2(7.0, 0.0)]);
            lines.push(vec![a - vec2(0.0, 7.0), a + vec2(0.0, 7.0)]);
        } else {
            lines.push(end(a));
        }
        Some((lines, a + (b - a) * 0.5))
    }

    /// Tangani tetikus untuk alat aktif. `true` bila seretan dipakai alat (kanvas tidak digeser).
    pub(crate) fn measure_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        let pointer = response.interact_pointer_pos();
        if self.measuring() && self.drawing.tool == Tool::Mark(MarkTool::Free) {
            if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            if response.drag_started()
                && let Some(origin) = ui.input(|i| i.pointer.press_origin())
                && let Some((page, p)) = self.locate(view, origin)
            {
                self.drawing.page = page;
                self.drawing.points = vec![p];
            }
            if let Some(pointer) = pointer
                && !self.drawing.points.is_empty()
                && let Some((page, p)) = self.locate(view, pointer)
                && page == self.drawing.page
                && self.drawing.points.last() != Some(&p)
            {
                self.drawing.points.push(p);
            }
            if response.drag_stopped() {
                self.finish_drawing();
                self.drawing.points.clear();
            }
            return true;
        }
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
        if self.tab == PanelTab::Progress {
            let used = if self.brush().is_some() {
                self.brush_sweep(ui, response, view)
            } else {
                self.mark_drag(ui, response, view)
            };
            if used {
                return true;
            }
        }
        if self.tab == PanelTab::Takeoff && self.takeoff_legend_drag(ui, response, view) {
            return true;
        }
        if response.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && let Some(id) = self.drawing.selected
            && let Some(project) = &self.project
            && let Some(d) = project.takeoff.data.dimensions.iter().find(|d| d.id == id)
        {
            let handle = d
                .pts
                .iter()
                .position(|&p| self.to_screen(view, d.page, p).distance(origin) <= GRAB);
            if let Some(index) = handle {
                self.drawing.drag = Some((id, index, d.page, d.pts[index]));
            }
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
                && !project.takeoff.move_point(id, index, p)
            {
                project.takeoff.move_dimension_point(id, index, p);
            }
            return true;
        }
        if response.double_clicked()
            && self.tab == PanelTab::Takeoff
            && let Some(pointer) = pointer
            && self.edit_vertices(view, pointer)
        {
            return true;
        }
        if response.double_clicked()
            && self.tab == PanelTab::Progress
            && self.brush().is_none()
            && let Some(pointer) = pointer
            && self.edit_mark_vertices(view, pointer)
        {
            return true;
        }
        if response.secondary_clicked()
            && self.tab == PanelTab::Takeoff
            && let Some(pointer) = ui.input(|i| i.pointer.interact_pos())
        {
            self.drawing.selected = self.hit(view, pointer);
        }
        if response.clicked()
            && let Some(pointer) = pointer
        {
            if self.tab == PanelTab::Progress && self.brush().is_some() {
                self.brush_click(view, pointer);
                return false;
            }
            if self.tab == PanelTab::Progress {
                let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
                self.click_marker(view, pointer, add);
                return false;
            }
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
        let takeoff_tab = self.tab == PanelTab::Takeoff;
        let wants_snap = self.mode == Mode::Engineering
            && self.drawing.tool != Tool::Mark(MarkTool::Free)
            && (self.drawing.tool.places_points()
                || (takeoff_tab && self.drawing.tool == Tool::Select));
        let aim = match hover {
            Some(pointer) if wants_snap => self.aim(ui, view, pointer),
            _ => None,
        };

        if self.mode == Mode::Engineering && !takeoff_tab {
            self.draw_markers(painter, view, pages.clone());
            self.draw_sweep(painter, view);
            self.draw_box_select(ui, painter);
        }
        if self.mode == Mode::Engineering
            && takeoff_tab
            && let Some(project) = &self.project
        {
            let takeoff = &project.takeoff;
            for m in &takeoff.data.measures {
                let Some(item) = takeoff.item(m.item_id).filter(|i| self.item_visible(i)) else {
                    continue;
                };
                if !pages.contains(&m.page)
                    || m.pts.is_empty()
                    || (m.deduct && !takeoff.deduct_shown())
                {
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
                    Kind::Arc => {
                        let line = self.arc_on_screen(view, m.page, &m.pts);
                        if m.deduct {
                            painter.extend(Shape::dashed_line(&line, stroke, 6.0, 4.0));
                        } else {
                            painter.add(Shape::line(line, stroke));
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
                    && takeoff.labels_shown()
                    && let Some(q) = takeoff.quantity(m)
                {
                    let sign = if m.deduct { "−" } else { "" };
                    let tag = m.extra.get("tag").and_then(|v| v.as_str());
                    let tag = tag.map_or(String::new(), |t| format!("{t}: "));
                    let text = format!("{tag}{sign}{}", format_quantity(q, item.kind.unit()));
                    let at = match item.kind {
                        Kind::Circle => pts[0],
                        Kind::Arc => {
                            label_point(Kind::Linear, &self.arc_on_screen(view, m.page, &m.pts))
                        }
                        kind => label_point(kind, &pts),
                    };
                    chip(painter, at, &text);
                }
                if selected {
                    for &p in &pts {
                        painter.circle(p, 4.5, Color32::WHITE, Stroke::new(2.0, tint));
                    }
                }
            }
        }

        if self.mode == Mode::Engineering
            && takeoff_tab
            && let Some(project) = &self.project
            && project.takeoff.dimensions_shown()
        {
            for d in &project.takeoff.data.dimensions {
                if !pages.contains(&d.page) {
                    continue;
                }
                let Some((lines, label)) = self.dimension_lines(view, d) else {
                    continue;
                };
                let width = if self.drawing.selected == Some(d.id) {
                    3.0
                } else {
                    1.5
                };
                for line in lines {
                    painter.add(Shape::line(line, Stroke::new(width, DIM_COLOR)));
                }
                chip(painter, label, &project.takeoff.dimension_text(d));
            }
        }

        if self.mode == Mode::Engineering && takeoff_tab {
            self.draw_regions(painter, view, &pages);
            self.draw_takeoff_legends(painter, view, &pages);
        }
        self.draw_draft(painter, view, aim.map(|(page, p, _)| (page, p)));

        if self.ribbon.settings.crosshair
            && self.measuring()
            && let Some((page, p, _)) = aim
        {
            let at = self.to_screen(view, page, p);
            let area = painter.clip_rect();
            let stroke = Stroke::new(
                1.0,
                color(palette(painter.ctx()).accent).gamma_multiply(0.7),
            );
            painter.hline(area.x_range(), at.y, stroke);
            painter.vline(at.x, area.y_range(), stroke);
        }

        if let Some((page, p, Some(kind))) = aim {
            crate::viewer::marker(painter, self.to_screen(view, page, p), kind);
        }
        if self.measuring()
            && !self.ribbon.settings.loupe_off
            && let (Some((page, p, _)), Some(pointer)) = (aim, hover)
        {
            self.update_loupe(view, ui.ctx().pixels_per_point(), page, p, pointer);
            self.draw_loupe(painter, pointer);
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
        let tool = self.drawing.tool;
        let accent = if matches!(tool, Tool::Dimension(_)) {
            DIM_COLOR
        } else {
            color(palette(painter.ctx()).accent)
        };
        let stroke = Stroke::new(2.0, accent);
        match tool {
            Tool::Mark(mark) => {
                let outline: Vec<Pos2> = mark
                    .outline(&points)
                    .iter()
                    .map(|&p| self.to_screen(view, page, p))
                    .collect();
                let mut line = outline.clone();
                if mark.shape() == progress::Shape::Poly && outline.len() >= 3 {
                    fill_polygon(painter, &outline, accent.gamma_multiply(0.15));
                    line.push(outline[0]);
                }
                painter.add(Shape::line(line, stroke));
            }
            Tool::Circle if screen.len() >= 2 => {
                let radius = screen[0].distance(screen[1]);
                painter.circle(screen[0], radius, accent.gamma_multiply(0.12), stroke);
                painter.add(Shape::line(screen[..2].to_vec(), stroke));
            }
            Tool::Arc if screen.len() >= 3 => {
                painter.add(Shape::line(
                    self.arc_on_screen(view, page, &points[..3]),
                    stroke,
                ));
            }
            _ => {
                if tool == Tool::Area && screen.len() >= 3 {
                    fill_polygon(painter, &screen, accent.gamma_multiply(0.15));
                    painter.extend(Shape::dashed_line(
                        &[screen[screen.len() - 1], screen[0]],
                        stroke,
                        5.0,
                        4.0,
                    ));
                }
                painter.add(Shape::line(screen.clone(), stroke));
            }
        }
        // Coretan bebas dan penanda tidak butuh angka.
        if tool == Tool::Mark(MarkTool::Free) {
            return;
        }
        for &p in &screen {
            painter.circle(p, 3.5, Color32::WHITE, stroke);
        }
        if matches!(tool, Tool::Mark(_)) {
            return;
        }
        // Angka berjalan selama menggambar.
        let scale = self
            .project
            .as_ref()
            .and_then(|p| p.takeoff.scale_at(page, points.first().copied()));
        let text = match (tool, scale) {
            (Tool::Dimension(DimKind::Angle), _) => points
                .get(..3)
                .and_then(|p| takeoff::angle_at(p[0], p[1], p[2]))
                .map(|a| format!("{}°", takeoff::format_number(a, 1))),
            (_, Some(s)) if points.len() >= 2 => Some(match tool {
                Tool::Area if points.len() >= 3 => {
                    format_quantity(takeoff::polygon_area(&points) * s * s, Unit::Square)
                }
                Tool::Circle => format!(
                    "r {}",
                    format_quantity(distance(points[0], points[1]) * s, Unit::Metre)
                ),
                Tool::Arc if points.len() >= 3 => format_quantity(
                    takeoff::arc_length(points[0], points[1], points[2]) * s,
                    Unit::Metre,
                ),
                _ => format_quantity(polyline_length(&points) * s, Unit::Metre),
            }),
            _ => None,
        };
        if let Some(text) = text {
            chip(painter, screen[screen.len() - 1] + vec2(0.0, -20.0), &text);
        }
    }

    /// Pintasan mode Engineering. `true` bila Esc sudah dipakai.
    pub(crate) fn measure_keys(&mut self, ctx: &egui::Context) -> bool {
        if ctx.egui_wants_keyboard_input()
            || self.dialogs.any_open()
            || self.app_form.is_some()
            || self.recoverable.is_some()
        {
            return false;
        }
        let command = ctx.input(|i| i.modifiers.command);
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if command {
            let shift = ctx.input(|i| i.modifiers.shift);
            if pressed(Key::A) && self.mode == Mode::Engineering && self.tab == PanelTab::Progress {
                self.select_marks(shift, false);
            } else if pressed(Key::G)
                && self.mode == Mode::Engineering
                && self.tab == PanelTab::Progress
            {
                self.group_selected(shift);
            } else if pressed(Key::Z) && !shift {
                self.undo();
            } else if pressed(Key::Y) || (pressed(Key::Z) && shift) {
                self.redo();
            }
            return false;
        }
        if self.mode != Mode::Engineering || self.project.is_none() {
            return false;
        }
        // Di tab Progres, huruf bentuk yang sama membuat penanda.
        if self.tab == PanelTab::Progress {
            for (key, mark) in [
                (Key::C, MarkTool::Point),
                (Key::L, MarkTool::Line),
                (Key::A, MarkTool::Area),
                (Key::B, MarkTool::Arc),
                (Key::F, MarkTool::Free),
                (Key::R, MarkTool::Rect),
                (Key::O, MarkTool::Circle),
            ] {
                if pressed(key) {
                    self.set_tool(Tool::Mark(mark));
                    // Sudah dipakai: jangan dibaca lagi sebagai alat Takeoff.
                    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
                }
            }
        }
        for (key, tool) in crate::keymap::bindings(&self.ribbon.settings) {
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
        // Angka memilih tahap kuas.
        if self.tab == PanelTab::Progress && self.brush().is_some() {
            for (i, key) in [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ]
            .into_iter()
            .enumerate()
            {
                if pressed(key) {
                    self.brush_stage(i);
                }
            }
        }
        if pressed(Key::F2) && self.tab == PanelTab::Progress && !self.marks.selected.is_empty() {
            self.right_panel = true;
            self.marks.focus_name = true;
        }
        // Esc bertahap: batal gambar, lepas pilihan, matikan Deduct, kembali ke Pilih.
        if pressed(Key::Escape) {
            if self.marks.drag.take().is_some() {
                // Seretan dibatalkan.
            } else if !self.drawing.points.is_empty() {
                self.drawing.cancel();
            } else if self.marks.sweep.take().is_some() {
                // Kotak dibatalkan.
            } else if self.marks.active.is_some() {
                self.stop_brush();
            } else if self.tab == PanelTab::Progress && !self.marks.selected.is_empty() {
                self.marks.selected.clear();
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
        self.text_edit = None;
        // Alat ukur milik Takeoff, alat tandai milik Progres.
        // Alat tab Otomatis tetap di tab itu; hasilnya saja yang masuk panel Takeoff.
        if tool.places_points() && !matches!(tool, Tool::Find | Tool::Rectify) {
            self.ribbon.other = None;
        }
        match tool {
            Tool::Mark(_) => {
                self.tab = PanelTab::Progress;
                self.right_panel = true;
            }
            _ if tool.places_points() => self.tab = PanelTab::Takeoff,
            _ => {}
        }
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
        let undone = self.project.as_mut().and_then(|p| p.undo());
        if let Some(label) = undone {
            self.drawing.selected = None;
            self.forget_missing_marks();
            self.toast(format!("Diurungkan: {label}"), false);
        } else if let Some(old) = self.page_history.pop() {
            self.restore_pages(old);
            // Kembali ke isi tersimpan: salinan hasil Edit tidak boleh ditawarkan lagi.
            if !self.dirty() {
                self.forget_recovery();
            }
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(project) = &mut self.project
            && let Some(label) = project.redo()
        {
            self.drawing.selected = None;
            self.forget_missing_marks();
            self.toast(format!("Diulangi: {label}"), false);
        }
    }

    pub(crate) fn forget_missing_marks(&mut self) {
        if let Some(project) = &self.project {
            self.marks
                .selected
                .retain(|&id| project.progress.marker(id).is_some());
        }
    }

    pub(crate) fn delete_selected(&mut self) {
        if self.tab == PanelTab::Progress {
            self.delete_marks();
            return;
        }
        let Some(id) = self.drawing.selected else {
            return;
        };
        let Some(project) = &mut self.project else {
            return;
        };
        let what = if project.takeoff.remove_measure(id) {
            "Ukuran dihapus"
        } else if project.takeoff.remove_dimension(id) {
            "Dimensi dihapus"
        } else {
            return;
        };
        self.drawing.selected = None;
        self.toast(what.into(), true);
    }

    pub(crate) fn delete_marks(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        let count = self.marks.selected.len();
        if project.progress.remove(&self.marks.selected) {
            self.marks.selected.clear();
            self.toast(format!("{count} penanda dihapus"), true);
        }
    }
}

enum Spot {
    Vertex(usize),
    /// Urutan titik baru dan letaknya di layar.
    Edge(usize, Pos2),
}

/// Titik sudut atau tepi yang kena klik (koordinat layar).
fn vertex_or_edge(pts: &[Pos2], pointer: Pos2, closed: bool) -> Option<Spot> {
    if let Some(index) = pts.iter().position(|p| p.distance(pointer) <= GRAB) {
        return Some(Spot::Vertex(index));
    }
    let n = pts.len();
    let edges = if closed { n } else { n.saturating_sub(1) };
    let (i, _) = (0..edges)
        .map(|i| (i, segment_distance(pointer, pts[i], pts[(i + 1) % n])))
        .filter(|(_, d)| *d <= GRAB)
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let (a, b) = (pts[i], pts[(i + 1) % n]);
    let d = b - a;
    let t = if d.length_sq() == 0.0 {
        0.0
    } else {
        ((pointer - a).dot(d) / d.length_sq()).clamp(0.0, 1.0)
    };
    Some(Spot::Edge(i + 1, a + d * t))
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
