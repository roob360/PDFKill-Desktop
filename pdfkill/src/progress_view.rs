//! Tab Progres: penanda di gambar, legenda tahap, dan daftar elemen di panel kanan.
//! Tampilan sesuai `desain/README.md` (bagian Progres).

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use std::path::Path;

use crate::brush::{PALE, Sweep, stage_dots};
use crate::dialog;
use crate::labels::{Box2, Placer};
use crate::measure::{
    Projection, chip_at, chip_size_at, contains, fill_polygon, segment_distance, swatch,
};
use crate::pdf_export::{self, Item, Rgb};
use crate::progress::{self, ColorMode, Marker, Progress, Shape as MarkShape, Sheet, is_iso_date};
use crate::progress_dialog::field_date;
use crate::report::{Report, export_name};
use crate::takeoff::Point;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, PanelTab, Viewer};

/// Belum bertanggal: garis putus kuning.
pub(crate) const PENDING: Color32 = Color32::from_rgb(0xf5, 0xa6, 0x23);
/// Jari-jari bawaan penanda titik, satuan PDF.
const DEFAULT_RADIUS: f64 = 9.0;
const ROW: f32 = 28.0;

/// "Tahap aktif": penanda baru di lembar ini langsung bertahap dan bertanggal.
pub struct Active {
    pub page: usize,
    pub stage: String,
    /// Isian tanggal.
    pub date: String,
}

/// Penanda yang sedang diseret.
#[derive(Clone, Debug)]
pub struct MarkDrag {
    pub page: usize,
    /// `Some` = satu titik; `None` = seluruh penanda terpilih.
    pub vertex: Option<(u64, usize)>,
    pub from: Point,
    pub to: Point,
}

/// Penanda dengan titik lebih banyak dari ini (lingkaran, coretan) hanya bisa digeser utuh.
pub(crate) const MAX_HANDLES: usize = 40;

/// Pilihan tampilan; tidak ikut tersimpan.
pub struct ProgressView {
    pub selected: BTreeSet<u64>,
    /// Daftar hanya yang belum bertanggal.
    pub pending_only: bool,
    pub all_sheets: bool,
    pub mode: ColorMode,
    pub labels: bool,
    pub percent: bool,
    /// Hanya tampilkan yang bertanggal sampai ini.
    pub until: Option<String>,
    pub active: Option<Active>,
    /// Isian kotak beri tanggal.
    pub date: String,
    /// Tempat strip alat di layar, agar legenda tidak tertindih.
    pub strip: Rect,
    /// Penanda yang diisi sejak kuas atau tahap dipilih, terbaru di depan.
    pub recent: Vec<u64>,
    pub sweep: Option<Sweep>,
    /// Isian tanggal tahap yang sedang diketik.
    pub edit: Option<(String, String)>,
    pub drag: Option<MarkDrag>,
    /// Isian nama, dan untuk siapa isian itu.
    pub name: String,
    pub name_for: Option<u64>,
    pub focus_name: bool,
    /// Tombol "Beri nama" di kaki panel ditekan untuk banyak elemen.
    pub rename_now: bool,
    pub prefix: String,
    pub start: String,
    /// Letak legenda di layar pada bingkai terakhir.
    pub legend_areas: std::cell::RefCell<Vec<(usize, Rect)>>,
    /// (halaman, titik pegang di legenda, letak sekarang)
    pub legend_drag: Option<(usize, Vec2, Point)>,
    /// Penanda dan titik halaman yang diklik kanan.
    pub menu_at: Option<(u64, Point)>,
    /// Titik awal kotak pilih (Shift + seret), dalam titik layar.
    pub box_from: Option<Pos2>,
}

impl Default for ProgressView {
    fn default() -> Self {
        Self {
            selected: BTreeSet::new(),
            pending_only: false,
            all_sheets: false,
            mode: ColorMode::default(),
            labels: true,
            percent: false,
            until: None,
            active: None,
            date: String::new(),
            strip: Rect::NOTHING,
            recent: Vec::new(),
            sweep: None,
            edit: None,
            drag: None,
            name: String::new(),
            name_for: None,
            focus_name: false,
            rename_now: false,
            prefix: "D-".into(),
            start: "1".into(),
            legend_areas: Default::default(),
            legend_drag: None,
            menu_at: None,
            box_from: None,
        }
    }
}

impl ProgressView {
    /// Titik penanda, termasuk seretan yang belum dilepas.
    fn points_of(&self, m: &Marker) -> Vec<Point> {
        let mut points = m.pts.clone();
        if let Some(drag) = &self.drag {
            match drag.vertex {
                Some((id, index)) if id == m.id => {
                    if let Some(p) = points.get_mut(index) {
                        *p = drag.to;
                    }
                }
                None if self.selected.contains(&m.id) => {
                    let (dx, dy) = (drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]);
                    for p in &mut points {
                        *p = [p[0] + dx, p[1] + dy];
                    }
                }
                _ => {}
            }
        }
        points
    }

    /// Belum bertanggal selalu tampil.
    pub fn visible(&self, m: &Marker) -> bool {
        match (&self.until, &m.date) {
            (Some(until), Some(date)) => date <= until,
            _ => true,
        }
    }

    pub(crate) fn toggle(&mut self, id: u64) {
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
    }
}

/// "5/11" dari "2026-11-05", seperti penulisan di lapangan.
pub(crate) fn short_date(iso: &str) -> String {
    if !is_iso_date(iso) {
        return String::new();
    }
    let number = |text: &str| text.trim_start_matches('0').to_owned();
    format!("{}/{}", number(&iso[8..10]), number(&iso[5..7]))
}

/// Warna penanda; `None` berarti belum bertahap atau belum bertanggal.
fn marker_color(progress: &Progress, m: &Marker, mode: ColorMode) -> Option<Color32> {
    let date = m.date.as_deref().filter(|d| is_iso_date(d));
    match progress.sheet(m.page) {
        Some(sheet) if mode == ColorMode::Stage => {
            sheet.last_stage(&m.st).map(|s| swatch(&s.color))
        }
        _ => date.map(|d| swatch(mode.date_color(d))),
    }
}

/// Teks label di samping penanda; kosong bila tidak ada yang perlu ditulis.
fn marker_text(m: &Marker, sheet: Option<&Sheet>, date: bool, percent: bool) -> String {
    let mut parts = Vec::new();
    if let Some(label) = m.label.as_deref().filter(|l| !l.is_empty()) {
        parts.push(label.to_owned());
    }
    if date && let Some(day) = m.date.as_deref().filter(|d| is_iso_date(d)) {
        parts.push(short_date(day));
    }
    if percent && let Some(sheet) = sheet {
        parts.push(format!("{}%", sheet.percent(&m.st)));
    }
    parts.join(" · ")
}

/// Baris legenda satu lembar menurut cara mewarnai.
fn legend_rows(sheet: Option<&Sheet>, here: &[&Marker], mode: ColorMode) -> Vec<(Color32, String)> {
    let mut rows = Vec::new();
    let pending = match sheet {
        Some(sheet) if mode == ColorMode::Stage => {
            for stage in &sheet.stages {
                let count = here
                    .iter()
                    .filter(|m| sheet.last_stage(&m.st).is_some_and(|s| s.id == stage.id))
                    .count();
                rows.push((swatch(&stage.color), format!("{} ({count})", stage.name)));
            }
            here.iter()
                .filter(|m| sheet.last_stage(&m.st).is_none())
                .count()
        }
        _ => {
            let mut groups = std::collections::BTreeMap::new();
            for date in here.iter().filter_map(|m| m.date.as_deref()) {
                if is_iso_date(date) {
                    groups
                        .entry(mode.group(date))
                        .or_insert((mode.date_color(date), 0usize))
                        .1 += 1;
                }
            }
            for (key, (tint, count)) in groups {
                let name = match mode {
                    ColorMode::Day => short_date(&key),
                    ColorMode::Week => format!("Minggu {}", short_date(&key)),
                    ColorMode::Month => format!("{}-{}", &key[5..7], &key[..4]),
                    ColorMode::Stage | ColorMode::Single => "Bertanggal".to_owned(),
                };
                rows.push((swatch(tint), format!("{name} ({count})")));
            }
            here.iter().filter(|m| m.date.is_none()).count()
        }
    };
    if pending > 0 {
        let name = if sheet.is_some() && mode == ColorMode::Stage {
            "Belum bertahap"
        } else {
            "Belum bertanggal"
        };
        rows.push((PENDING, format!("{name} ({pending})")));
    }
    rows
}

/// Kotak pembatas penanda di layar.
fn bounds(s: &OnScreen) -> Box2 {
    let mut area = Rect::NOTHING;
    for &p in &s.points {
        area.extend_with(p);
    }
    if s.points.len() == 1 {
        area = area.expand(s.size);
    }
    [area.min.x, area.min.y, area.max.x, area.max.y].map(f64::from)
}

/// Gambar satu halaman untuk ekspor PDF: hanya penanda bertanggal yang tampil, dan legenda.
fn page_items(progress: &Progress, view: &ProgressView, page: usize, tag: f64) -> Vec<Item> {
    let here: Vec<&Marker> = progress
        .data
        .items
        .iter()
        .filter(|m| m.page == page && view.visible(m))
        .filter(|m| m.date.as_deref().is_some_and(is_iso_date))
        .collect();
    if here.is_empty() {
        return Vec::new();
    }
    let font = 10.0 * tag;
    const BLUE: Rgb = [0x15, 0x30, 0xe8];
    let number = |m: &Marker, key: &str| m.extra.get(key).and_then(|v| v.as_f64());
    let box_of = |m: &Marker| -> Box2 {
        let pad = if m.shape == MarkShape::Point {
            number(m, "r").unwrap_or(DEFAULT_RADIUS)
        } else {
            0.0
        };
        m.pts
            .iter()
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
                [
                    b[0].min(p[0] - pad),
                    b[1].min(p[1] - pad),
                    b[2].max(p[0] + pad),
                    b[3].max(p[1] + pad),
                ]
            })
    };
    let mut placer = Placer::new(font);
    for m in &here {
        placer.block(box_of(m));
    }
    // Latar putih agar garis denah tidak mencoret tulisan.
    let backing = |at: [f64; 2], width: f64| Item::Box {
        rect: [
            at[0] - 1.5,
            at[1] - font * 0.82,
            at[0] + width + 1.5,
            at[1] + font * 0.22,
        ],
        fill: [255; 3],
        border: None,
    };
    let centered = |at: [f64; 2], text: String, color: Rgb, halo: bool| Item::Text {
        at: [
            at[0] - pdf_export::text_width(&text, font) / 2.0,
            at[1] + font * 0.35,
        ],
        text,
        size: font,
        color,
        halo,
    };

    let mut items = Vec::new();
    let mut labels = Vec::new();
    let mut points = Vec::new();
    for m in &here {
        let tint = marker_color(progress, m, view.mode).unwrap_or(PENDING);
        let color = [tint.r(), tint.g(), tint.b()];
        let b = box_of(m);
        match m.shape {
            MarkShape::Point => {
                let Some(&at) = m.pts.first() else {
                    continue;
                };
                items.push(Item::Point {
                    at,
                    radius: number(m, "r").unwrap_or(DEFAULT_RADIUS),
                    square: m.extra.get("style").and_then(|v| v.as_str()) != Some("bulat"),
                    color,
                });
            }
            MarkShape::Line | MarkShape::Poly => items.push(Item::Path {
                points: m.pts.clone(),
                closed: m.shape == MarkShape::Poly,
                color,
                width: if m.shape == MarkShape::Line {
                    number(m, "w").unwrap_or(3.0)
                } else {
                    1.5
                },
                fill: m.shape == MarkShape::Poly,
            }),
        }
        let date = marker_text(
            &Marker {
                label: None,
                ..(*m).clone()
            },
            progress.sheet(m.page),
            true,
            view.percent,
        )
        .replace(" · ", " ");
        let middle = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let name = m.label.clone().filter(|l| !l.is_empty());
        if m.shape == MarkShape::Point {
            if let Some(name) = name {
                labels.push(centered(middle, name, [255; 3], true));
            }
            points.push((b, date));
        } else {
            // Garis dan area: nama lalu tanggal di tengah.
            let below = if name.is_some() { font * 1.2 } else { 0.0 };
            if let Some(name) = name {
                labels.push(centered(middle, name, [0x11; 3], true));
            }
            let width = pdf_export::text_width(&date, font);
            let base = [middle[0] - width / 2.0, middle[1] + below + font * 0.35];
            labels.push(backing(base, width));
            labels.push(centered([middle[0], middle[1] + below], date, BLUE, false));
        }
    }
    points.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
    for (mark, text) in points {
        let width = pdf_export::text_width(&text, font);
        let place = placer.place(mark, width, font * 1.1);
        let at = [place[0], place[1] + font * 0.85];
        labels.push(backing(at, width));
        labels.push(Item::Text {
            at,
            text,
            size: font,
            color: BLUE,
            halo: false,
        });
    }
    items.extend(labels);

    if progress.legend_shown() {
        let sheet = progress.sheet(page);
        let rows = legend_rows(sheet, &here, view.mode);
        let title = sheet.map_or("Progres".to_owned(), |s| s.work.clone());
        let legend = progress.data.extra.get("legend");
        let scale = legend
            .and_then(|l| l["scale"].as_f64())
            .unwrap_or(1.0)
            .clamp(0.5, 4.0);
        let [x, y] = legend
            .map(|l| &l["pos"][page.to_string()])
            .and_then(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
            .unwrap_or([12.0, 12.0]);
        let (size, line, pad) = (11.0 * scale, 17.0 * scale, 8.0 * scale);
        let widest = rows
            .iter()
            .map(|(_, text)| pdf_export::text_width(text, size) + 16.0 * scale)
            .fold(pdf_export::text_width(&title, size), f64::max);
        let height = (rows.len() as f64 + 1.0) * line + pad * 2.0;
        items.push(Item::Box {
            rect: [x, y, x + widest + pad * 2.0, y + height],
            fill: [255; 3],
            border: Some([0x99; 3]),
        });
        let text = |at: [f64; 2], text: String| Item::Text {
            at,
            text,
            size,
            color: [0x11; 3],
            halo: false,
        };
        items.push(text([x + pad, y + pad + line * 0.72], title));
        for (i, (tint, name)) in rows.into_iter().enumerate() {
            let top = y + pad + line * (i as f64 + 1.0);
            let key = [
                x + pad,
                top + line * 0.18,
                x + pad + 10.0 * scale,
                top + line * 0.18 + 10.0 * scale,
            ];
            items.push(Item::Box {
                rect: key,
                fill: [tint.r(), tint.g(), tint.b()],
                border: None,
            });
            items.push(text([x + pad + 16.0 * scale, top + line * 0.72], name));
        }
    }
    items
}

/// Penanda dalam koordinat layar.
struct OnScreen {
    points: Vec<Pos2>,
    /// Jari-jari titik atau tebal garis.
    size: f32,
}

const VIEW_WIDTH: f32 = 268.0;

/// Nama di kiri, persen di kanan, slider selebar popup. `Some` bila digeser.
fn percent_slider(ui: &mut Ui, name: &str, low: u32, now: u32) -> Option<u32> {
    let mut value = now;
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(format!("{now}%"));
        });
    });
    ui.spacing_mut().slider_width = VIEW_WIDTH;
    ui.add(
        egui::Slider::new(&mut value, low..=400)
            .step_by(10.0)
            .trailing_fill(true)
            .show_value(false),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, name));
    (value != now).then_some(value)
}

impl Viewer {
    fn marker_on_screen(&self, view: &Projection, m: &Marker) -> Option<OnScreen> {
        if m.page >= self.sizes.len() || m.pts.len() < m.shape.min_points() {
            return None;
        }
        let points = self
            .marks
            .points_of(m)
            .iter()
            .map(|&p| self.to_screen(view, m.page, p))
            .collect();
        let number = |key: &str| m.extra.get(key).and_then(|v| v.as_f64());
        let size = match m.shape {
            MarkShape::Point => (number("r").unwrap_or(DEFAULT_RADIUS) * view.zoom).max(3.0) as f32,
            // Tebal sendiri ikut membesar; otomatis tetap di layar.
            _ => number("w").map_or(5.0, |w| (w * view.zoom).max(1.0) as f32),
        };
        Some(OnScreen { points, size })
    }

    /// Penanda di bawah penunjuk.
    pub(crate) fn marker_at(&self, view: &Projection, pointer: Pos2) -> Option<u64> {
        let progress = &self.project.as_ref()?.progress;
        if !progress.data.show {
            return None;
        }
        progress.data.items.iter().rev().find_map(|m| {
            if !self.marks.visible(m) {
                return None;
            }
            let s = self.marker_on_screen(view, m)?;
            let hit = match m.shape {
                MarkShape::Point => s.points[0].distance(pointer) <= s.size + 3.0,
                MarkShape::Line => s
                    .points
                    .windows(2)
                    .any(|w| segment_distance(pointer, w[0], w[1]) <= s.size / 2.0 + 4.0),
                MarkShape::Poly => contains(&s.points, pointer),
            };
            hit.then_some(m.id)
        })
    }

    pub(crate) fn click_marker(&mut self, view: &Projection, pointer: Pos2, add: bool) {
        match self.marker_at(view, pointer) {
            Some(id) => {
                if !add && !self.marks.selected.contains(&id) {
                    self.marks.selected.clear();
                }
                // Anggota kelompok ikut terpilih atau terlepas bersama.
                let on = !self.marks.selected.contains(&id);
                for member in self.members_of(id) {
                    if on != self.marks.selected.contains(&member) {
                        self.marks.toggle(member);
                    }
                }
            }
            None if !add => self.marks.selected.clear(),
            None => {}
        }
    }

    fn members_of(&self, id: u64) -> Vec<u64> {
        let project = self.project.as_ref();
        project.map_or_else(|| vec![id], |p| p.progress.members(id))
    }

    /// Seret titik atau seluruh penanda terpilih. `true` bila seretan dipakai di sini.
    pub(crate) fn mark_drag(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        if self.progress_legend_drag(ui, response, view) || self.box_select(ui, response, view) {
            return true;
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.marks.drag = self.drag_from(view, origin);
        }
        let Some(mut drag) = self.marks.drag.clone() else {
            return false;
        };
        if let Some(pointer) = response.interact_pointer_pos() {
            // Satu titik ikut snap; menggeser utuh mengikuti tangan.
            let target = if drag.vertex.is_some() {
                self.aim(ui, view, pointer).map(|(page, p, _)| (page, p))
            } else {
                self.locate(view, pointer)
            };
            if let Some((page, p)) = target
                && page == drag.page
            {
                drag.to = p;
            }
        }
        if response.drag_stopped() {
            self.marks.drag = None;
            if let Some(project) = &mut self.project {
                match drag.vertex {
                    Some((id, index)) => {
                        project.progress.move_vertex(id, index, drag.to);
                    }
                    None => {
                        let (dx, dy) = (drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]);
                        project.progress.shift(&self.marks.selected, dx, dy);
                    }
                }
            }
        } else {
            self.marks.drag = Some(drag);
        }
        true
    }

    fn progress_legend_drag(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let hit = self
                .marks
                .legend_areas
                .borrow()
                .iter()
                .find(|(_, area)| area.contains(origin))
                .copied();
            if let Some((page, area)) = hit
                && let Some((_, at)) = self.locate(view, area.min)
            {
                self.marks.legend_drag = Some((page, origin - area.min, at));
            }
        }
        let Some((page, grab, mut to)) = self.marks.legend_drag else {
            return false;
        };
        if let Some(pointer) = response.interact_pointer_pos()
            && let Some((on, p)) = self.locate(view, pointer - grab)
            && on == page
        {
            to = p;
        }
        if response.drag_stopped() {
            self.marks.legend_drag = None;
            if let Some(project) = &mut self.project {
                project.progress.place_legend(page, Some(to), None);
            }
        } else {
            self.marks.legend_drag = Some((page, grab, to));
        }
        true
    }

    /// Seret dari ruang kosong (bukan dari penanda terpilih): pilih semua penanda yang seluruh
    /// titiknya di dalam kotak. Shift menambah ke pilihan; tanpa Shift pilihan diganti.
    fn box_select(&mut self, ui: &Ui, response: &egui::Response, view: &Projection) -> bool {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            && (ui.input(|i| i.modifiers.shift) || self.drag_from(view, origin).is_none())
        {
            self.marks.box_from = Some(origin);
        }
        let Some(from) = self.marks.box_from else {
            return false;
        };
        let Some(to) = ui.input(|i| i.pointer.latest_pos()) else {
            return true;
        };
        let area = Rect::from_two_pos(from, to);
        if response.drag_stopped() {
            self.marks.box_from = None;
            let Some(project) = &self.project else {
                return true;
            };
            let inside: Vec<u64> = project
                .progress
                .data
                .items
                .iter()
                .filter(|m| m.page < self.sizes.len() && self.marks.visible(m))
                .filter(|m| {
                    m.pts
                        .iter()
                        .all(|&p| area.contains(self.to_screen(view, m.page, p)))
                })
                .map(|m| m.id)
                .collect();
            if !ui.input(|i| i.modifiers.shift) {
                self.marks.selected.clear();
            }
            let whole: Vec<u64> = inside.iter().flat_map(|&id| self.members_of(id)).collect();
            self.marks.selected.extend(whole);
        }
        true
    }

    pub(crate) fn draw_box_select(&self, ui: &Ui, painter: &Painter) {
        if let Some(from) = self.marks.box_from
            && let Some(to) = ui.input(|i| i.pointer.latest_pos())
        {
            let tint = theme::selection(painter.ctx());
            painter.rect(
                Rect::from_two_pos(from, to),
                0.0,
                tint.gamma_multiply(0.12),
                Stroke::new(1.0, tint),
                StrokeKind::Inside,
            );
        }
    }

    /// Apa yang bisa diseret dari titik layar ini.
    fn drag_from(&self, view: &Projection, origin: Pos2) -> Option<MarkDrag> {
        let progress = &self.project.as_ref()?.progress;
        let (page, from) = self.locate(view, origin)?;
        let vertex = progress
            .data
            .items
            .iter()
            .rev()
            .filter(|m| {
                m.page == page && self.marks.selected.contains(&m.id) && self.marks.visible(m)
            })
            .filter(|m| m.shape != MarkShape::Point && m.pts.len() <= MAX_HANDLES)
            .find_map(|m| {
                m.pts
                    .iter()
                    .position(|&p| self.to_screen(view, page, p).distance(origin) <= 8.0)
                    .map(|index| (m.id, index))
            });
        // Selain pegangan, hanya penanda yang sudah dipilih yang ikut tergeser; sisanya
        // tetap menggeser gambar.
        let on_selected = self
            .marker_at(view, origin)
            .is_some_and(|id| self.marks.selected.contains(&id));
        (vertex.is_some() || on_selected).then_some(MarkDrag {
            page,
            vertex,
            from,
            to: from,
        })
    }

    /// Isian nama di kaki panel: satu elemen diberi nama, banyak elemen dinomori.
    fn name_box(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let ids = self.marks.selected.clone();
        let single = (ids.len() == 1)
            .then(|| ids.first().and_then(|&id| project.progress.marker(id)))
            .flatten();
        if let Some(m) = single {
            let (id, current) = (m.id, m.label.clone().unwrap_or_default());
            let hint = m.name();
            let editing = ui.memory(|mem| mem.has_focus(egui::Id::unique("isian-nama")));
            if self.marks.name_for != Some(id) || !editing {
                self.marks.name_for = Some(id);
                self.marks.name.clone_from(&current);
            }
            let field = crate::dialog::field_with_id(
                ui,
                egui::Id::unique("isian-nama"),
                &mut self.marks.name,
                &format!("Nama (otomatis: {hint})"),
            );
            if std::mem::take(&mut self.marks.focus_name) {
                field.request_focus();
            }
            if field.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                let name = self.marks.name.clone();
                if name.trim() != current {
                    self.apply_names(|p| p.rename(&[(id, name)]));
                }
            }
            return;
        }
        let apply = std::mem::take(&mut self.marks.rename_now);
        ui.horizontal(|ui| {
            ui.label("Nama");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.marks.prefix)
                    .hint_text("Awalan")
                    .desired_width(58.0),
            );
            if std::mem::take(&mut self.marks.focus_name) {
                field.request_focus();
            }
            ui.label("mulai");
            ui.add(egui::TextEdit::singleline(&mut self.marks.start).desired_width(36.0));
        });
        if apply {
            let (prefix, start) = (self.marks.prefix.clone(), self.marks.start.trim().parse());
            let start = start.unwrap_or(1);
            self.apply_names(|p| p.name_in_order(&ids, &prefix, start));
        }
    }

    fn apply_names(&mut self, change: impl FnOnce(&mut Progress) -> Result<bool, String>) {
        let Some(project) = &mut self.project else {
            return;
        };
        match change(&mut project.progress) {
            Ok(true) => self.toast("Nama diubah".into(), true),
            Ok(false) => {}
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn draw_markers(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: std::ops::RangeInclusive<usize>,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let progress = &project.progress;
        if !progress.data.show {
            return;
        }
        // Penanda lebih dulu didaftarkan agar label titik menghindarinya.
        let k = (self.ribbon.settings.tag_percent() as f32 / 100.0 * self.zoom as f32)
            .clamp(0.05, 12.0);
        let mut placer = Placer::new(f64::from(18.0 * k));
        let mut points = Vec::new();
        for m in &progress.data.items {
            if !pages.contains(&m.page) || !self.marks.visible(m) {
                continue;
            }
            if let Some(s) = self.marker_on_screen(view, m) {
                placer.block(bounds(&s));
            }
        }
        for m in &progress.data.items {
            if !pages.contains(&m.page) || !self.marks.visible(m) {
                continue;
            }
            let Some(s) = self.marker_on_screen(view, m) else {
                continue;
            };
            let selected = self.marks.selected.contains(&m.id);
            // Saat kuas menyala, yang ditonjolkan hanya tahap yang sedang diisi.
            let brushed = self
                .brush()
                .filter(|_| self.brush_covers(m.page))
                .map(|(_, sheet, index)| &sheet.stages[index]);
            let own = match brushed {
                Some(stage) if m.st.contains_key(&stage.id) => Some(swatch(&stage.color)),
                Some(_) if !m.st.is_empty() => Some(PALE),
                Some(_) => None,
                None => marker_color(progress, m, self.marks.mode),
            };
            let tint = if selected {
                theme::selection(painter.ctx())
            } else {
                own.unwrap_or(PENDING)
            };
            // Belum bertanggal digambar putus-putus.
            let solid = own.is_some();
            let stroke = |width: f32| Stroke::new(width, tint);
            let outline = |points: Vec<Pos2>, width: f32| {
                if solid {
                    painter.add(Shape::line(points, stroke(width)));
                } else {
                    painter.extend(Shape::dashed_line(&points, stroke(width), 8.0, 5.0));
                }
            };
            match m.shape {
                MarkShape::Point => {
                    let fill = tint.gamma_multiply(if solid { 0.55 } else { 0.18 });
                    if m.extra.get("style").and_then(|v| v.as_str()) != Some("bulat") {
                        let square = Rect::from_center_size(s.points[0], Vec2::splat(s.size * 2.0));
                        painter.rect(square, 0.0, fill, stroke(2.0), StrokeKind::Middle);
                    } else {
                        painter.circle(s.points[0], s.size, fill, stroke(2.0));
                    }
                }
                MarkShape::Line => outline(s.points.clone(), s.size),
                MarkShape::Poly => {
                    fill_polygon(painter, &s.points, tint.gamma_multiply(0.25));
                    let mut closed = s.points.clone();
                    closed.push(s.points[0]);
                    outline(closed, 2.0);
                }
            }
            // Pegangan pada titik penanda terpilih.
            if selected && m.shape != MarkShape::Point && s.points.len() <= MAX_HANDLES {
                for &at in &s.points {
                    painter.circle(at, 4.5, Color32::WHITE, Stroke::new(2.0, tint));
                }
            }
            let text = match brushed {
                Some(stage) => {
                    let date = m.st.get(&stage.id).map(|d| short_date(d));
                    match (m.label.as_deref().filter(|l| !l.is_empty()), date) {
                        (Some(name), Some(date)) => format!("{name} · {date}"),
                        (Some(name), None) => name.to_owned(),
                        (None, date) => date.unwrap_or_default(),
                    }
                }
                None => marker_text(
                    m,
                    progress.sheet(m.page),
                    self.marks.labels,
                    self.marks.percent,
                ),
            };
            if !text.is_empty() && m.shape == MarkShape::Point {
                points.push((bounds(&s), text));
            } else if !text.is_empty() {
                let middle = s.points.iter().fold(Vec2::ZERO, |sum, p| sum + p.to_vec2())
                    / s.points.len() as f32;
                chip_at(
                    painter,
                    middle.to_pos2() + vec2(0.0, -s.size - 13.0 * k),
                    &text,
                    k,
                );
            }
        }
        // Urut atas ke bawah, kiri ke kanan, seperti membaca.
        points.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
        for (mark, text) in points {
            let size = chip_size_at(painter, &text, k);
            let [x0, y0, x1, y1] = placer.place(mark, f64::from(size.x), f64::from(size.y));
            let middle = pos2(((x0 + x1) / 2.0) as f32, ((y0 + y1) / 2.0) as f32);
            chip_at(painter, middle, &text, k);
        }
        self.draw_legends(painter, view, pages);
    }

    /// Legenda tahap di tiap lembar bertahap yang tampil.
    fn draw_legends(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: std::ops::RangeInclusive<usize>,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let progress = &project.progress;
        let legend = progress.data.extra.get("legend");
        self.marks.legend_areas.borrow_mut().clear();
        if !progress.legend_shown() {
            return;
        }
        let scale = legend
            .and_then(|l| l["scale"].as_f64())
            .unwrap_or(1.0)
            .clamp(0.5, 4.0) as f32;
        let scale = (scale * self.zoom as f32).clamp(0.05, 12.0);
        for page in pages {
            let sheet = progress.sheet(page);
            let here: Vec<&Marker> = progress
                .data
                .items
                .iter()
                .filter(|m| m.page == page && self.marks.visible(m))
                .collect();
            // Lembar tanpa tahap hanya berlegenda bila tanggalnya dibedakan.
            let useful = sheet.is_some() || self.marks.mode != ColorMode::Stage;
            if page >= self.sizes.len() || here.is_empty() || !useful {
                continue;
            }
            let mut rows = legend_rows(sheet, &here, self.marks.mode);
            let mut heading = sheet.map_or("Progres".to_owned(), |s| s.work.clone());
            if let Some((_, sheet, index)) = self.brush()
                && self.brush_covers(page)
            {
                let stage = &sheet.stages[index];
                let done = here.iter().filter(|m| m.st.contains_key(&stage.id)).count();
                let fresh = here.iter().filter(|m| m.st.is_empty()).count();
                heading = format!("Mengisi: {}", stage.name);
                rows = vec![
                    (swatch(&stage.color), format!("Sudah ({done})")),
                    (PALE, format!("Belum ({})", here.len() - done - fresh)),
                    (PENDING, format!("Belum mulai ({fresh})")),
                ];
            }
            let mut at = legend
                .map(|l| &l["pos"][page.to_string()])
                .and_then(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
                .unwrap_or([12.0, 12.0]);
            if let Some((on, _, to)) = self.marks.legend_drag
                && on == page
            {
                at = to;
            }
            let origin = self.to_screen(view, page, at);
            let font = theme::body(12.0 * scale);
            let title =
                painter.layout_no_wrap(heading, theme::strong(13.0 * scale), Color32::BLACK);
            let labels: Vec<_> = rows
                .iter()
                .map(|(_, text)| painter.layout_no_wrap(text.clone(), font.clone(), Color32::BLACK))
                .collect();
            let line = 18.0 * scale;
            let widest = labels
                .iter()
                .map(|g| g.size().x + 18.0 * scale)
                .fold(title.size().x, f32::max);
            let mut area = Rect::from_min_size(
                origin,
                vec2(
                    widest + 20.0 * scale,
                    (rows.len() as f32 + 1.0) * line + 12.0 * scale,
                ),
            );
            if area.intersects(self.marks.strip) {
                let down = self.marks.strip.bottom() + 6.0 - area.top();
                area = area.translate(vec2(0.0, down));
            }
            self.marks.legend_areas.borrow_mut().push((page, area));
            painter.rect(
                area,
                6.0,
                Color32::from_white_alpha(235),
                Stroke::new(1.0, Color32::from_gray(150)),
                StrokeKind::Inside,
            );
            let left = area.left() + 10.0 * scale;
            painter.galley(pos2(left, area.top() + 6.0 * scale), title, Color32::BLACK);
            for (i, ((tint, _), galley)) in rows.iter().zip(labels).enumerate() {
                let y = area.top() + 6.0 * scale + (i as f32 + 1.0) * line;
                let key =
                    Rect::from_min_size(pos2(left, y + 3.0 * scale), Vec2::splat(11.0 * scale));
                painter.rect_filled(key, 2.0, *tint);
                painter.galley(pos2(left + 18.0 * scale, y), galley, Color32::BLACK);
            }
        }
    }

    pub(crate) fn view_menu(&mut self, ui: &mut Ui) {
        ui.set_width(VIEW_WIDTH);
        ui.label("Warna");
        for (mode, label) in ColorMode::ALL {
            ui.radio_value(&mut self.marks.mode, mode, label);
        }
        let custom = self.ribbon.settings.single_hex.clone();
        let current = self.ribbon.settings.single_color.unwrap_or(1);
        let mut single = current;
        let mut preset = false;
        ui.horizontal(|ui| {
            ui.label("Warna tunggal");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Paling kanan: warna bebas lewat pemilih; yang terpilih berbingkai.
                let mut free = custom
                    .clone()
                    .unwrap_or_else(|| progress::SINGLE_COLORS[current.min(3)].1.to_owned());
                if crate::color_pick::button(ui, &mut free, 22.0) {
                    self.ribbon.set_single_hex(&free);
                }
                for (i, (name, hex)) in progress::SINGLE_COLORS.iter().enumerate().rev() {
                    let (area, dot) =
                        ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                    if custom.is_none() && single == i {
                        ui.painter()
                            .rect_filled(area, 4.0, ui.visuals().selection.bg_fill);
                    }
                    ui.painter().rect_filled(area.shrink(3.0), 4.0, swatch(hex));
                    dot.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
                    if dot.on_hover_text(*name).clicked() {
                        single = i;
                        preset = true;
                    }
                }
            });
        });
        if single != current || (preset && custom.is_some()) {
            self.ribbon.set_single_color(single);
        }
        ui.separator();
        let tag = self.ribbon.settings.tag_percent();
        if let Some(percent) = percent_slider(ui, "Ukuran tag", 10, tag) {
            self.ribbon.set_tag_percent(percent);
        }
        if let Some(project) = &mut self.project {
            let now = (project.progress.legend_scale() * 100.0).round() as u32;
            if let Some(percent) = percent_slider(ui, "Ukuran legenda", 50, now) {
                project
                    .progress
                    .place_legend(0, None, Some(f64::from(percent) / 100.0));
            }
        }
        ui.label(
            egui::RichText::new("Mengikuti ukuran kertas: ikut mengecil saat zoom out.")
                .size(tokens::FONT_CAPTION)
                .color(color(palette(ui.ctx()).text_2)),
        );
        ui.separator();
        ui.checkbox(&mut self.marks.labels, "Tanggal di gambar");
        ui.checkbox(&mut self.marks.percent, "Persen di gambar");
        if let Some(project) = &mut self.project {
            let mut legend = project.progress.legend_shown();
            if ui.checkbox(&mut legend, "Legenda").changed() {
                project.progress.set_legend(legend);
            }
        }
    }

    /// Tanggal-tanggal yang ada, untuk saringan "Sampai tanggal".
    fn dates(&self) -> BTreeSet<String> {
        self.project
            .iter()
            .flat_map(|p| &p.progress.data.items)
            .filter_map(|m| m.date.clone())
            .filter(|d| is_iso_date(d))
            .collect()
    }

    pub(crate) fn until_menu(&mut self, ui: &mut Ui) {
        let dates = self.dates();
        if dates.is_empty() {
            ui.label("Belum ada elemen bertanggal.");
            return;
        }
        if ui
            .selectable_label(self.marks.until.is_none(), "Semua tanggal")
            .clicked()
        {
            self.marks.until = None;
        }
        for date in dates.iter().rev() {
            let chosen = self.marks.until.as_ref() == Some(date);
            if ui.selectable_label(chosen, field_date(date)).clicked() {
                self.marks.until = Some(date.clone());
            }
        }
    }

    /// "Sampai tanggal": hanya yang sudah dikerjakan pada tanggal itu.
    pub(crate) fn until_pill(&mut self, ui: &mut Ui) {
        if self.mode != Mode::Engineering || self.tab != PanelTab::Progress {
            return;
        }
        if self.dates().is_empty() {
            return;
        }
        let shown = self
            .marks
            .until
            .as_deref()
            .map_or("semua".to_owned(), field_date);
        crate::shell::floating(ui).show(ui, |ui| {
            // Setinggi pil di sebelahnya.
            ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
            egui::ComboBox::from_id_salt("sampai")
                .selected_text(format!("Sampai: {shown}"))
                .width(150.0)
                .show_ui(ui, |ui| self.until_menu(ui))
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Sampai tanggal")
                });
        });
    }

    /// Salinan PDF dengan penanda bertanggal yang sedang tampil.
    pub(crate) fn export_progress_pdf(&mut self, path: &Path) -> Result<usize, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let pages: Vec<(usize, Vec<Item>)> = (0..self.sizes.len())
            .map(|page| {
                let tag = f64::from(self.ribbon.settings.tag_percent()) / 100.0;
                (page, page_items(&project.progress, &self.marks, page, tag))
            })
            .filter(|(_, items)| !items.is_empty())
            .collect();
        if pages.is_empty() {
            return Err("Belum ada penanda bertanggal untuk diekspor".into());
        }
        // PDF sumber tidak boleh tertimpa.
        if path.canonicalize().ok() == project.source_path.canonicalize().ok() && path.exists() {
            return Err("Pilih nama lain; berkas asli tidak boleh ditimpa".into());
        }
        let bytes = pdf_export::burn(&project.pdf, &pages)?;
        std::fs::write(path, bytes).map_err(|e| {
            format!("Tidak bisa menulis (mungkin sedang terbuka di pembaca PDF): {e}")
        })?;
        Ok(pages.len())
    }

    pub(crate) fn ask_export_pdf(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .set_file_name(export_name(&self.name, "progres", "pdf"))
            .save_file()
        else {
            return;
        };
        match self.export_progress_pdf(&path) {
            Ok(pages) => self.toast_file(format!("Peta progres disimpan ({pages} halaman)"), &path),
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn progress_content(&mut self, ui: &mut Ui) {
        if self.brush().is_some() {
            self.brush_content(ui);
            return;
        }
        // Daftar bergulir menambah lebar bilah gulir; tahan agar kaki tidak keluar panel.
        ui.set_max_width(ui.available_width());
        let chosen = self.marks.selected.len();
        if chosen > 0 {
            ui.spacing_mut().item_spacing.y = 4.0;
            self.name_box(ui);
            self.stage_detail(ui);
            ui.separator();
        }
        let t = palette(ui.ctx());
        let page = self.page_at(self.center.1);
        let Some(project) = &self.project else {
            return;
        };
        let progress = &project.progress;
        let sheet = progress.sheet(page);
        let summary = progress.summary(page);
        let note = |ui: &mut Ui, text: String| {
            ui.label(
                egui::RichText::new(text)
                    .color(color(t.text_2))
                    .size(tokens::FONT_CAPTION),
            );
        };

        let mut setup = false;
        if chosen == 0 {
            let headline = match summary.overall {
                Some(percent) => format!("{} elemen · {percent}% selesai", summary.total),
                None => format!("{} elemen · {} bertanggal", summary.total, summary.dated),
            };
            let work = sheet.map_or("belum bertahap".to_owned(), |s| s.work.clone());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Lembar {} · {work}", page + 1))
                            .font(theme::strong(tokens::FONT_HEADING)),
                    );
                    note(ui, headline);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    setup = dialog::row_button(ui, "Atur lembar", true).clicked();
                });
            });
            ui.add_space(tokens::SPACE_1);
            let fraction = match summary.overall {
                Some(percent) => percent as f32 / 100.0,
                None if summary.total > 0 => summary.dated as f32 / summary.total as f32,
                None => 0.0,
            };
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
            ui.painter().rect_filled(bar, 3.0, color(t.surface_2));
            let mut filled = bar;
            filled.set_width(bar.width() * fraction);
            ui.painter().rect_filled(filled, 3.0, color(t.success));

            if let Some(sheet) = sheet {
                let title = format!("Tahap ({})", sheet.stages.len());
                egui::CollapsingHeader::new(
                    egui::RichText::new(title).font(theme::strong(tokens::FONT_BODY)),
                )
                .default_open(false)
                .show(ui, |ui| {
                    for (stage, &count) in sheet.stages.iter().zip(&summary.stage_counts) {
                        ui.horizontal(|ui| {
                            let (dot, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().rect_filled(dot, 3.0, swatch(&stage.color));
                            ui.label(&stage.name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let share = count as f64 / summary.total.max(1) as f64;
                                ui.label(format!("{}%", (share * 100.0).round()));
                                note(ui, format!("{count} elemen"));
                            });
                        });
                    }
                });
            }
        }
        let mut pending_only = self.marks.pending_only;
        let mut all_sheets = self.marks.all_sheets;
        let mut shown = progress.data.show;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Elemen").font(theme::strong(tokens::FONT_BODY)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                note(ui, format!("{} penanda", progress.data.items.len()));
            });
        });
        let third = (ui.available_width() - 2.0 * tokens::SPACE_2) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            ui.spacing_mut().button_padding.x = 2.0;
            let kind = |on: bool| {
                if on {
                    dialog::Kind::Primary
                } else {
                    dialog::Kind::Plain
                }
            };
            if dialog::wide_button(ui, kind(!pending_only), "Semua", third).clicked() {
                pending_only = false;
            }
            if dialog::wide_button(ui, kind(pending_only), "Belum", third).clicked() {
                pending_only = true;
            }
            if dialog::wide_button(ui, kind(all_sheets), "Semua lembar", third).clicked() {
                all_sheets = !all_sheets;
            }
        });
        ui.checkbox(&mut shown, "Tampilkan di gambar");

        let rows: Vec<(u64, usize, String, String)> = progress
            .data
            .items
            .iter()
            .filter(|m| all_sheets || m.page == page)
            .filter(|m| !pending_only || m.date.is_none())
            .map(|m| {
                let state = match progress.sheet(m.page) {
                    Some(s) => format!("{}%", s.percent(&m.st)),
                    None => m
                        .date
                        .as_deref()
                        .map_or("Belum bertanggal".into(), short_date),
                };
                let name = if all_sheets {
                    format!("{} · hal {}", m.name(), m.page + 1)
                } else {
                    m.name()
                };
                (m.id, m.page, name, state)
            })
            .collect();
        let empty = progress.data.items.is_empty();

        let footer = 120.0;
        let list = (ui.available_height() - footer).max(60.0);
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .max_width(ui.available_width())
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show_rows(ui, ROW, rows.len(), |ui, range| {
                for (id, page, name, state) in &rows[range] {
                    let (row, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    let picked = self.marks.selected.contains(id);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, name)
                    });
                    if picked {
                        ui.painter().rect_filled(
                            row,
                            CornerRadius::same(tokens::RADIUS_SM as u8),
                            color(t.accent_soft),
                        );
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(row, tokens::RADIUS_SM, color(t.hover));
                    }
                    let tick = Rect::from_center_size(
                        pos2(row.left() + 12.0, row.center().y),
                        Vec2::splat(13.0),
                    );
                    ui.painter().rect(
                        tick,
                        3.0,
                        if picked {
                            color(t.accent)
                        } else {
                            Color32::TRANSPARENT
                        },
                        Stroke::new(1.0, color(t.line)),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        pos2(row.left() + 26.0, row.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        theme::body(tokens::FONT_BODY),
                        color(t.text),
                    );
                    ui.painter().text(
                        pos2(row.right() - 8.0, row.center().y),
                        Align2::RIGHT_CENTER,
                        state,
                        theme::body(tokens::FONT_CAPTION),
                        color(t.text_2),
                    );
                    if let Some(project) = &self.project
                        && let Some(sheet) = project.progress.sheet(*page)
                        && let Some(m) = project.progress.marker(*id)
                    {
                        let right = pos2(row.right() - 44.0, row.center().y);
                        stage_dots(ui.painter(), right, sheet, m, color(t.line));
                    }
                    if response.clicked() {
                        clicked = Some((*id, *page, picked));
                    }
                }
            });
        if chosen == 0 {
            let text = if empty {
                "Belum ada penanda. Pilih alat di ribbon."
            } else {
                "Klik elemen untuk memilih."
            };
            note(ui, text.into());
        }
        ui.spacing_mut().item_spacing.y = tokens::SPACE_2;
        let (rename, remove) =
            dialog::pair_plain(ui, ("Beri nama", chosen > 0), ("Hapus penanda", chosen > 0));
        let (export, print) = dialog::pair(ui, ("Rekap Excel", !empty), ("Ekspor PDF", !empty));
        if rename {
            self.marks.focus_name = chosen == 1;
            self.marks.rename_now = chosen > 1;
        }

        self.marks.pending_only = pending_only;
        self.marks.all_sheets = all_sheets;
        if let Some(project) = &mut self.project {
            project.progress.set_shown(shown);
        }
        if remove {
            self.delete_marks();
        }
        if setup {
            self.open_sheet_setup();
        }
        if export {
            self.ask_export(Report::Progress);
        }
        if print {
            self.ask_export_pdf();
        }
        if let Some((id, page, picked)) = clicked {
            self.marks.toggle(id);
            if !picked {
                self.go_to(page);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(short_date("2026-11-05"), "5/11");
        assert_eq!(short_date("x"), "");
        let mut m: Marker = serde_json::from_value(serde_json::json!(
            { "id": 1, "page": 0, "shape": "point", "pts": [[0, 0]], "date": "2026-11-20" }
        ))
        .unwrap();
        assert_eq!(marker_text(&m, None, true, false), "20/11");
        m.label = Some("D-01".into());
        assert_eq!(marker_text(&m, None, true, false), "D-01 · 20/11");
        assert_eq!(marker_text(&m, None, false, true), "D-01");

        let view = ProgressView {
            until: Some("2026-11-19".into()),
            ..ProgressView::default()
        };
        assert!(!view.visible(&m));
        m.date = None;
        assert!(view.visible(&m), "belum bertanggal selalu tampil");
    }
}
