//! Alur Cari simbol (desain: halaman "27 Alur Cari simbol"): tandai area, tarik kotak contoh,
//! hasil sementara (hapus kelebihan dengan Del, klik yang terlewat, seret contoh baru), lalu terima. Koreksi tercatat
//! lewat `detect_log` dan dipelajari otomatis.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

use eframe::egui::{self, Align2, Color32, CursorIcon, Pos2, Rect, Stroke, StrokeKind, vec2};

use crate::detect_log::{Found, Packed, Run};
use crate::dialog::{self, Kind};
use crate::measure::{Projection, Tool};
use crate::symbols::Img;
use crate::takeoff::Point;
use crate::theme::{color, palette, tokens};
use crate::viewer::Viewer;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    /// Langkah 1: tarik kotak area yang dipindai.
    Area,
    /// Langkah 2: tarik kotak di sekitar satu simbol contoh.
    Sample,
    Searching,
    /// Hasil sementara; belum menjadi titik hitung.
    Review,
    /// Tarik kotak di sekitar simbol yang terlewat; hasil lama tetap.
    AddSample,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub score: f64,
    /// Ditambah pengguna dengan klik; bukan temuan detektor.
    pub manual: bool,
    turned: bool,
    /// Indeks `FindFlow::shapes`; kosong = digambar sebagai kotak.
    shape: Option<usize>,
}

/// Citra satu contoh dan tintanya (biasa, terpilih), dibuat saat pertama digambar.
struct Shape {
    img: Img,
    ink: OnceCell<[egui::TextureHandle; 2]>,
}

const ORANGE: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);

/// Garis tinta contoh berwarna oranye, ditebalkan `radius` piksel; sisanya tembus pandang.
fn ink(img: &Img, radius: usize) -> egui::ColorImage {
    let limit = crate::deskew::otsu(&img.gray);
    let dark = |x: usize, y: usize| {
        let g = img.gray[y * img.w + x];
        g <= limit && g < 250
    };
    let mut out = egui::ColorImage::filled([img.w, img.h], Color32::TRANSPARENT);
    for y in 0..img.h {
        for x in 0..img.w {
            if !dark(x, y) {
                continue;
            }
            for ny in y.saturating_sub(radius)..=(y + radius).min(img.h - 1) {
                for nx in x.saturating_sub(radius)..=(x + radius).min(img.w - 1) {
                    out.pixels[ny * img.w + nx] = ORANGE;
                }
            }
        }
    }
    out
}

pub struct FindFlow {
    pub page: usize,
    pub stage: Stage,
    pub hits: Vec<Hit>,
    /// Indeks `hits` yang dihapus pengguna (dicatat sebagai salah).
    pub gone: BTreeSet<usize>,
    pub picked: BTreeSet<usize>,
    /// Contoh pertama, dicatat di riwayat.
    pub template: Option<Packed>,
    drag: Option<(Point, Point)>,
    /// Titik sudut area bebas yang sedang digambar.
    pub poly: Vec<Point>,
    /// Ukuran kotak contoh terakhir, untuk titik tambahan saat belum ada temuan.
    sample: [f64; 2],
    shapes: Vec<Shape>,
}

impl FindFlow {
    fn new(page: usize, has_area: bool) -> Self {
        FindFlow {
            page,
            stage: if has_area { Stage::Sample } else { Stage::Area },
            hits: Vec::new(),
            gone: BTreeSet::new(),
            picked: BTreeSet::new(),
            template: None,
            drag: None,
            poly: Vec::new(),
            sample: [20.0, 20.0],
            shapes: Vec::new(),
        }
    }

    /// Gabungkan hasil baru; yang berimpit dengan hasil lama dibuang.
    pub fn add_hits(&mut self, found: &[Found]) {
        for f in found {
            let near = |h: &Hit| (h.x - f.x).hypot(h.y - f.y) < (h.w.min(h.h) * 0.6).max(1.0);
            if !self.hits.iter().any(near) {
                self.hits.push(Hit {
                    x: f.x,
                    y: f.y,
                    w: f.w,
                    h: f.h,
                    score: f.score,
                    manual: false,
                    turned: f.turned,
                    shape: self.shapes.len().checked_sub(1),
                });
            }
        }
    }

    /// Titik yang terlewat. Klik di bekas hasil terhapus mengembalikannya.
    pub fn add_manual(&mut self, p: Point) {
        let inside = |h: &Hit| (h.x - p[0]).abs() <= h.w / 2.0 && (h.y - p[1]).abs() <= h.h / 2.0;
        if let Some(i) = self.hits.iter().position(inside) {
            self.gone.remove(&i);
            return;
        }
        let [w, h] = self.hits.first().map_or(self.sample, |h| [h.w, h.h]);
        self.hits.push(Hit {
            x: p[0],
            y: p[1],
            w,
            h,
            score: 1.0,
            manual: true,
            turned: false,
            shape: None,
        });
    }

    /// Contoh yang dipakai temuan berikutnya.
    pub fn set_sample(&mut self, img: Img) {
        self.shapes.push(Shape {
            img,
            ink: OnceCell::new(),
        });
    }

    pub fn kept(&self) -> usize {
        self.hits.len() - self.gone.len()
    }
}

fn normalized(a: Point, b: Point) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    ]
}

impl Viewer {
    /// Mulai alur (dari tombol Cari simbol).
    pub(crate) fn begin_find(&mut self) {
        let page = self.page_at(self.center.1);
        let has_area = self.find_areas.contains_key(&page);
        self.find_flow = Some(FindFlow::new(page, has_area));
    }

    pub(crate) fn cancel_find(&mut self) {
        self.find_flow = None;
        if self.drawing.tool == Tool::Find {
            self.drawing.tool = Tool::Select;
        }
    }

    /// Dipanggil tiap bingkai: menutup alur bila alat lain dipilih, dan memulihkan tahap
    /// bila pencarian berhenti karena galat.
    pub(crate) fn tick_find(&mut self) {
        if self.find_flow.is_some() && self.drawing.tool != Tool::Find {
            self.find_flow = None;
        }
        let idle = self.task.is_none() && self.find_request.is_none();
        let empty = self.find_slot.lock().is_ok_and(|s| s.is_none());
        if let Some(flow) = &mut self.find_flow
            && flow.stage == Stage::Searching
            && idle
            && empty
        {
            flow.stage = if flow.hits.is_empty() {
                Stage::Sample
            } else {
                Stage::Review
            };
        }
    }

    /// Tetikus dan papan ketik untuk alur. `true` bila seretan dipakai.
    pub(crate) fn find_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        let Some(stage) = self.find_flow.as_ref().map(|f| f.stage) else {
            return false;
        };
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let page = self.find_flow.as_ref().map_or(0, |f| f.page);
        // Hapus hasil terpilih.
        if stage == Stage::Review
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
            && let Some(flow) = &mut self.find_flow
        {
            let picked: Vec<usize> = flow.picked.iter().copied().collect();
            flow.gone.extend(picked);
            flow.picked.clear();
        }
        if stage == Stage::Area {
            self.area_input(ui, response, view, page);
            return true;
        }
        // Di Tinjau, seretan langsung menjadi contoh tambahan.
        let wants_box = matches!(stage, Stage::Sample | Stage::AddSample | Stage::Review);
        if wants_box {
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Some(origin) = ui.input(|i| i.pointer.press_origin())
                && let Some((on, p)) = self.locate(view, origin)
                && on == page
                && let Some(flow) = &mut self.find_flow
            {
                flow.drag = Some((p, p));
            }
            if let Some(pointer) = response.interact_pointer_pos()
                && let Some((on, p)) = self.locate(view, pointer)
                && on == page
                && let Some(flow) = &mut self.find_flow
                && let Some((a, _)) = flow.drag
            {
                flow.drag = Some((a, p));
            }
            if response.drag_stopped()
                && let Some(flow) = &mut self.find_flow
                && let Some((a, b)) = flow.drag.take()
            {
                let area = normalized(a, b);
                if area[2] - area[0] >= 2.0 && area[3] - area[1] >= 2.0 {
                    self.finish_find_box(page, a, b);
                }
            }
        }
        if stage == Stage::Review
            && response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.click_hit(
                view,
                pointer,
                ui.input(|i| i.modifiers.shift || i.modifiers.command),
            );
        }
        // Alur memegang semua klik; kalau tidak, klik lolos ke `place()` dan memulai pencarian kedua.
        true
    }

    /// Area bebas: klik tiap sudut, tutup dengan klik ganda, Enter, atau klik sudut pertama.
    /// Seretan membuat kotak. Backspace membatalkan sudut terakhir.
    fn area_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        view: &Projection,
        page: usize,
    ) {
        let key = |k| !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(k));
        let (enter, back) = (key(egui::Key::Enter), key(egui::Key::Backspace));
        let at = response
            .interact_pointer_pos()
            .and_then(|p| self.locate(view, p))
            .filter(|(on, _)| *on == page)
            .map(|(_, p)| p);
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .and_then(|o| self.locate(view, o))
            .filter(|(on, _)| *on == page)
            .map(|(_, p)| p);
        let (w, tops) = (self.sizes[page].0 as f64, self.tops[page]);
        let to_screen =
            |v: &Projection, _page: usize, p: Point| v.screen(p[0] - w / 2.0, p[1] + tops);
        let Some(flow) = &mut self.find_flow else {
            return;
        };
        if response.drag_started() {
            flow.drag = origin.map(|p| (p, p));
        }
        if let (Some(p), Some((a, _))) = (at, flow.drag) {
            flow.drag = Some((a, p));
        }
        let mut done = enter && flow.poly.len() >= 3;
        if response.drag_stopped()
            && let Some((a, b)) = flow.drag.take()
        {
            let r = normalized(a, b);
            if r[2] - r[0] >= 2.0 && r[3] - r[1] >= 2.0 {
                flow.poly = vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]];
                done = true;
            }
        }
        if back {
            flow.poly.pop();
        }
        if response.clicked()
            && let Some(p) = at
        {
            // Klik dekat sudut pertama menutup bentuk.
            let first = flow.poly.first().copied();
            let near = first.is_some_and(|f| {
                let (a, b) = (to_screen(view, page, f), to_screen(view, page, p));
                a.distance(b) < 10.0
            });
            if flow.poly.len() >= 3 && near {
                done = true;
            } else {
                flow.poly.push(p);
            }
        }
        if response.double_clicked() && flow.poly.len() >= 3 {
            done = true;
        }
        if done {
            let poly = std::mem::take(&mut flow.poly);
            flow.stage = Stage::Sample;
            self.find_areas.insert(page, poly);
        }
    }

    /// Kotak selesai ditarik pada tahap yang menunggu kotak.
    fn finish_find_box(&mut self, page: usize, a: Point, b: Point) {
        let Some(stage) = self.find_flow.as_ref().map(|f| f.stage) else {
            return;
        };
        match stage {
            Stage::Sample | Stage::AddSample | Stage::Review => {
                if let Some(flow) = &mut self.find_flow {
                    flow.sample = [(a[0] - b[0]).abs(), (a[1] - b[1]).abs()];
                }
                let area = self.find_areas.get(&page).cloned();
                self.find_request = Some((page, a, b, area));
                if let Some(flow) = &mut self.find_flow {
                    flow.stage = Stage::Searching;
                }
            }
            _ => {}
        }
    }

    fn click_hit(&mut self, view: &Projection, pointer: Pos2, add: bool) {
        let Some(flow) = &self.find_flow else {
            return;
        };
        let page = flow.page;
        let box_of = |h: &Hit| {
            Rect::from_two_pos(
                self.to_screen(view, page, [h.x - h.w / 2.0, h.y - h.h / 2.0]),
                self.to_screen(view, page, [h.x + h.w / 2.0, h.y + h.h / 2.0]),
            )
            .expand(4.0)
        };
        let hit = flow
            .hits
            .iter()
            .enumerate()
            .filter(|(i, _)| !flow.gone.contains(i))
            .find(|(_, h)| box_of(h).contains(pointer))
            .map(|(i, _)| i);
        let on_page = self
            .locate(view, pointer)
            .filter(|(on, _)| *on == page)
            .map(|(_, p)| p);
        // Tanda × pada hasil terpilih menghapusnya.
        let cross = flow.picked.iter().copied().find(|&i| {
            let r = box_of(&flow.hits[i]);
            Rect::from_center_size(r.right_top(), vec2(18.0, 18.0)).contains(pointer)
        });
        let Some(flow) = &mut self.find_flow else {
            return;
        };
        if let Some(i) = cross {
            flow.gone.insert(i);
            flow.picked.remove(&i);
        } else if let Some(i) = hit {
            if !add {
                flow.picked.clear();
            }
            if !flow.picked.remove(&i) {
                flow.picked.insert(i);
            }
        } else if !flow.picked.is_empty() {
            // Klik pertama di tempat kosong hanya melepas pilihan.
            if !add {
                flow.picked.clear();
            }
        } else if let Some(p) = on_page {
            flow.add_manual(p);
        }
    }

    /// Area, kotak yang sedang ditarik, dan hasil sementara.
    pub(crate) fn draw_find(
        &self,
        painter: &egui::Painter,
        ctx: &egui::Context,
        view: &Projection,
    ) {
        let Some(flow) = &self.find_flow else {
            return;
        };
        let t = palette(ctx);
        let accent = color(t.accent);
        let rect_of = |a: Point, b: Point| {
            Rect::from_two_pos(
                self.to_screen(view, flow.page, a),
                self.to_screen(view, flow.page, b),
            )
        };
        let path = |poly: &[Point]| -> Vec<Pos2> {
            poly.iter()
                .map(|&p| self.to_screen(view, flow.page, p))
                .collect()
        };
        if let Some(a) = self.find_areas.get(&flow.page) {
            let pts = path(a);
            painter.add(egui::Shape::closed_line(pts, Stroke::new(1.5, accent)));
        }
        if !flow.poly.is_empty() {
            let pts = path(&flow.poly);
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.5, accent)));
            for p in pts {
                painter.circle_filled(p, 3.5, accent);
            }
        }
        for (i, h) in flow.hits.iter().enumerate() {
            if flow.gone.contains(&i) {
                continue;
            }
            // Sudut kiri atas, kanan atas, kanan bawah, kiri bawah; ikut putaran tampilan.
            let quad = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
                let at = [h.x + x * h.w / 2.0, h.y + y * h.h / 2.0];
                self.to_screen(view, flow.page, at)
            });
            let r = Rect::from_points(&quad).expand(3.0);
            let side = quad[0].distance(quad[1]).min(quad[1].distance(quad[2]));
            let picked = flow.picked.contains(&i);
            let shape = h.shape.and_then(|k| flow.shapes.get(k));
            if side < 12.0 {
                painter.circle_filled(r.center(), if picked { 6.0 } else { 4.0 }, ORANGE);
            } else if h.manual {
                let width = if picked { 5.0 } else { 3.0 };
                let radius = (side / 4.0).max(6.0);
                painter.circle_stroke(r.center(), radius, Stroke::new(width, ORANGE));
            } else if let Some(shape) = shape {
                let textures = shape.ink.get_or_init(|| {
                    // Tebal sebanding ukuran contoh agar tetap terlihat saat diperkecil.
                    let side = shape.img.w.min(shape.img.h);
                    [side.div_ceil(40), side.div_ceil(18)].map(|radius| {
                        ctx.load_texture(
                            "tanda-simbol",
                            ink(&shape.img, radius),
                            egui::TextureOptions::LINEAR,
                        )
                    })
                });
                let mut uv = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
                if h.turned {
                    uv.rotate_right(1);
                }
                let mut mesh = egui::Mesh::with_texture(textures[usize::from(picked)].id());
                for (pos, (u, v)) in quad.into_iter().zip(uv) {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos,
                        uv: egui::pos2(u, v),
                        color: Color32::WHITE,
                    });
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                painter.add(mesh);
            } else {
                painter.rect_stroke(r, 3.0, Stroke::new(1.5, ORANGE), StrokeKind::Outside);
            }
            if picked {
                let c = r.right_top();
                painter.circle_filled(c, 8.0, color(t.danger));
                painter.text(
                    c,
                    Align2::CENTER_CENTER,
                    "×",
                    egui::FontId::proportional(13.0),
                    Color32::WHITE,
                );
            }
        }
        if let Some((a, b)) = flow.drag {
            let r = rect_of(a, b);
            let tint = if flow.stage == Stage::Area {
                accent
            } else {
                ORANGE
            };
            painter.rect_filled(r, 2.0, tint.gamma_multiply(0.12));
            painter.rect_stroke(r, 2.0, Stroke::new(1.5, tint), StrokeKind::Inside);
        }
    }

    /// Bilah petunjuk dan tombol di bawah kanvas.
    pub(crate) fn find_pill(&mut self, ctx: &egui::Context) {
        let Some(stage) = self.find_flow.as_ref().map(|f| f.stage) else {
            return;
        };
        let (kept, has_area) = self.find_flow.as_ref().map_or((0, false), |f| {
            (f.kept(), self.find_areas.contains_key(&f.page))
        });
        let text = match stage {
            Stage::Area => "Langkah 1 dari 3 · Klik sudut area bebas (klik ganda menutup) atau seret kotak".to_owned(),
            Stage::Sample if has_area => {
                "Langkah 2 dari 3 · Tarik kotak di sekitar SATU simbol contoh".to_owned()
            }
            Stage::Sample => "Langkah 2 dari 3 · Seluruh halaman dipindai. Tarik kotak di sekitar SATU simbol contoh".to_owned(),
            Stage::Searching => "Mencari simbol…".to_owned(),
            Stage::Review if kept == 0 => "Tidak ada simbol ditemukan · klik untuk menambah atau seret contoh lain".to_owned(),
            Stage::Review => format!("{kept} simbol · klik menambah · seret contoh baru · Del hapus"),
            Stage::AddSample => "Tarik kotak di sekitar simbol yang terlewat".to_owned(),
        };
        let t = palette(ctx);
        let at = egui::pos2(
            self.focus_point(self.canvas_rect).x,
            self.canvas_rect.bottom() - 64.0,
        );
        let (mut area, mut whole, mut accept, mut more, mut cancel, mut done) =
            (false, false, false, false, false, false);
        egui::Area::new(egui::Id::unique("pil-cari-simbol"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(at)
            .show(ctx, |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(text).color(color(t.text)));
                        match stage {
                            Stage::Area => {
                                whole = dialog::button(ui, Kind::Plain, "Seluruh halaman").clicked()
                            }
                            Stage::Sample => {
                                area = dialog::button(ui, Kind::Plain, "Ubah area").clicked();
                            }
                            Stage::Review => {
                                if kept > 0 {
                                    accept = dialog::button(
                                        ui,
                                        Kind::Primary,
                                        &format!("Terima {kept}"),
                                    )
                                    .clicked();
                                }
                                more = dialog::button(ui, Kind::Plain, "Tambah contoh").clicked();
                                cancel = dialog::button(ui, Kind::Plain, "Batal").clicked();
                            }
                            Stage::AddSample => {
                                done = dialog::button(ui, Kind::Plain, "Selesai").clicked()
                            }
                            Stage::Searching => {}
                        }
                    });
                });
            });
        let Some(page) = self.find_flow.as_ref().map(|f| f.page) else {
            return;
        };
        if whole {
            self.find_areas.remove(&page);
        }
        if let Some(flow) = &mut self.find_flow {
            if area {
                flow.stage = Stage::Area;
            }
            if whole {
                flow.stage = Stage::Sample;
                flow.poly.clear();
            }
            if area {
                flow.poly.clear();
            }
            if more {
                flow.stage = Stage::AddSample;
            }
            if done {
                flow.stage = Stage::Review;
            }
        }
        if cancel {
            self.cancel_find();
        }
        if accept {
            self.accept_find(ctx);
        }
    }

    /// Hasil sementara masuk dari utas pencarian.
    pub(crate) fn take_find_result(&mut self) {
        let Some((page, outcome)) = self.find_slot.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        let Some(flow) = &mut self.find_flow else {
            return;
        };
        flow.page = page;
        // Simbol yang sudah dihitung (hasil Terima sebelumnya) tidak diusulkan lagi.
        let counted = self.project.as_ref().map(|p| &p.takeoff);
        let fresh: Vec<_> = outcome
            .run
            .found
            .iter()
            .filter(|f| {
                let radius = (f.w.min(f.h) * 0.6).max(1.0);
                !counted.is_some_and(|t| t.counted_near(page, [f.x, f.y], radius))
            })
            .cloned()
            .collect();
        let skipped = outcome.run.found.len() - fresh.len();
        flow.set_sample(outcome.sample);
        flow.add_hits(&fresh);
        if flow.template.is_none() {
            flow.template = outcome.run.template;
        }
        flow.stage = Stage::Review;
        // Jumlah temuan sudah ada di bilah; toast hanya untuk yang dilewati.
        if skipped > 0 {
            self.toast(
                format!("{skipped} simbol yang sudah dihitung dilewati"),
                false,
            );
        }
    }

    /// Terima: hasil yang tersisa jadi titik hitung; yang dihapus tercatat salah dan dipelajari.
    fn accept_find(&mut self, ctx: &egui::Context) {
        let Some(flow) = self.find_flow.take() else {
            return;
        };
        let kept: Vec<&Hit> = flow
            .hits
            .iter()
            .enumerate()
            .filter(|(i, _)| !flow.gone.contains(i))
            .map(|(_, h)| h)
            .collect();
        let removed = flow.gone.len();
        let corrected = removed > 0 || flow.hits.iter().any(|h| h.manual);
        let Some(project) = &mut self.project else {
            return;
        };
        let item = project.takeoff.add_item(crate::takeoff::Kind::Count);
        let centers: Vec<Point> = kept.iter().map(|h| [h.x, h.y]).collect();
        let added = project.takeoff.add_points(item, flow.page, centers);
        // Ukuran tiap simbol dipakai Progres untuk kotak elemennya.
        let boxes: HashMap<u64, [f64; 2]> = project
            .takeoff
            .data
            .measures
            .iter()
            .rev()
            .take(added)
            .zip(kept.iter().rev())
            .map(|(m, h)| {
                (
                    m.id,
                    [(h.w * 10.0).round() / 10.0, (h.h * 10.0).round() / 10.0],
                )
            })
            .collect();
        for (id, size) in boxes {
            project.takeoff.edit_measure(id, |m| {
                m.extra.insert("box".into(), serde_json::json!(size));
            });
        }
        let threshold = project
            .takeoff
            .detect_log()
            .calib
            .map_or(0.8, |c| c.threshold);
        let run = Run {
            date: String::new(),
            item,
            threshold,
            template: flow.template.clone(),
            // Semua temuan detektor, termasuk yang dihapus: pembanding dengan titik akhir =
            // koreksi. Titik tambahan tidak ikut, agar terhitung sebagai yang terlewat.
            found: flow
                .hits
                .iter()
                .filter(|h| !h.manual)
                .map(|h| Found {
                    page: flow.page,
                    x: h.x,
                    y: h.y,
                    w: h.w,
                    h: h.h,
                    score: (h.score * 1000.0).round() / 1000.0,
                    turned: h.turned,
                })
                .collect(),
        };
        self.record_find(run);
        self.cancel_find();
        if corrected {
            self.start_learning(ctx);
        }
        self.toast(
            format!("{added} simbol dihitung di \"Simbol\"; koreksi dicatat untuk belajar"),
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_overlapping_hits_and_counts_deleted() {
        let f = |x: f64| Found {
            turned: false,
            page: 0,
            x,
            y: 10.0,
            w: 8.0,
            h: 8.0,
            score: 0.9,
        };
        let mut flow = FindFlow::new(0, false);
        assert_eq!(flow.stage, Stage::Area);
        flow.add_hits(&[f(10.0), f(50.0)]);
        flow.add_hits(&[f(11.0), f(90.0)]);
        assert_eq!(flow.hits.len(), 3);
        flow.gone.insert(1);
        assert_eq!(flow.kept(), 2);
        // Titik tambahan memakai ukuran temuan; klik di bekas terhapus mengembalikannya.
        flow.add_manual([200.0, 10.0]);
        assert_eq!(
            (flow.kept(), flow.hits[3].w, flow.hits[3].manual),
            (3, 8.0, true)
        );
        flow.add_manual([50.0, 10.0]);
        assert_eq!((flow.kept(), flow.hits.len()), (4, 4));
        assert_eq!(FindFlow::new(0, true).stage, Stage::Sample);
    }
}
