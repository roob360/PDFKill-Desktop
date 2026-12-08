//! Markup proyek: pena, awan revisi, bentuk, stempel, dan catatan. Bentuk simpan sama dengan bagian
//! `annotations` di `.pkp` (`PDFKill/src/annot`); jenis lain (tanda tangan) disimpan apa
//! adanya. Koordinat: satuan PDF, asal kiri atas halaman.

use std::f64::consts::PI;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::history::Stack;
use crate::takeoff::{Point, distance};

pub const STAMPS: [&str; 6] = [
    "DISETUJUI",
    "DITOLAK",
    "REVISI",
    "UNTUK INFORMASI",
    "SESUAI LAPANGAN",
    "PERIKSA ULANG",
];
pub const DEFAULT_COLOR: &str = "#ff3b30";
pub const STAMP_SIZE: f64 = 20.0;
const TEXT_LIMIT: usize = 5000;

/// Bentuk disimpan sebagai `pen` berisi titik jiplakannya: aplikasi lama menolak jenis baru,
/// jadi ia cukup menampilkan garis tepinya.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum ShapeKind {
    Rect,
    Oval,
    Line,
    Arrow,
    /// Cap periksa. Bulat dan kotaknya memakai `Oval` penuh dan `Rect`.
    #[default]
    Check,
    Cross,
}

impl ShapeKind {
    const ALL: [Self; 6] = [
        Self::Rect,
        Self::Oval,
        Self::Line,
        Self::Arrow,
        Self::Check,
        Self::Cross,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Oval => "oval",
            Self::Line => "line",
            Self::Arrow => "arrow",
            Self::Check => "check",
            Self::Cross => "cross",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rect => "Kotak",
            Self::Oval => "Oval",
            Self::Line => "Garis",
            Self::Arrow => "Panah",
            Self::Check => "Centang",
            Self::Cross => "Silang",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// Hanya Kotak dan Oval yang bisa diisi.
    pub fn closed(self) -> bool {
        matches!(self, Self::Rect | Self::Oval)
    }

    /// Titik jiplakan dari seretan `a` ke `b`.
    pub fn trace(self, a: Point, b: Point) -> Vec<Point> {
        match self {
            Self::Rect => vec![a, [b[0], a[1]], b, [a[0], b[1]], a],
            Self::Oval => {
                let (cx, cy) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
                let (rx, ry) = ((b[0] - a[0]).abs() / 2.0, (b[1] - a[1]).abs() / 2.0);
                (0..=64)
                    .map(|i| {
                        let angle = 2.0 * PI * f64::from(i % 64) / 64.0;
                        [cx + rx * angle.cos(), cy + ry * angle.sin()]
                    })
                    .collect()
            }
            Self::Line => vec![a, b],
            Self::Check => {
                let at = |x: f64, y: f64| [a[0] + (b[0] - a[0]) * x, a[1] + (b[1] - a[1]) * y];
                vec![at(0.0, 0.5625), at(0.3125, 0.875), at(1.0, 0.125)]
            }
            // Dua coretan dalam satu garis: kembali lewat tengah.
            Self::Cross => {
                let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                vec![a, b, middle, [b[0], a[1]], [a[0], b[1]]]
            }
            Self::Arrow => {
                let back = (a[1] - b[1]).atan2(a[0] - b[0]);
                let head = (distance(a, b) / 3.0).min(14.0);
                let barb = |side: f64| {
                    let angle = back + side * PI / 6.0;
                    [b[0] + head * angle.cos(), b[1] + head * angle.sin()]
                };
                vec![a, b, barb(1.0), b, barb(-1.0)]
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Fill {
    None,
    #[default]
    Soft,
    Solid,
}

impl Fill {
    pub fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Soft => "soft",
            Self::Solid => "solid",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        [Self::None, Self::Soft, Self::Solid]
            .into_iter()
            .find(|f| f.key() == key)
    }

    /// Kepekatan isian; `None` bila tanpa isian.
    pub fn alpha(self) -> Option<f64> {
        match self {
            Self::None => None,
            Self::Soft => Some(0.2),
            Self::Solid => Some(1.0),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Annot {
    pub id: u64,
    #[serde(rename = "type")]
    pub kind: String,
    pub page: usize,
    pub pts: Vec<Point>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Annot {
    pub fn color(&self) -> &str {
        self.color.as_deref().unwrap_or(DEFAULT_COLOR)
    }

    /// Tebal garis dalam poin; 2 bila tidak diisi.
    pub fn line_width(&self) -> f64 {
        self.extra.get("lw").and_then(Value::as_f64).unwrap_or(2.0)
    }

    pub fn shape(&self) -> Option<ShapeKind> {
        ShapeKind::parse(self.extra.get("shape")?.as_str()?).filter(|_| self.kind == "pen")
    }

    pub fn fill(&self) -> Fill {
        self.extra
            .get("fill")
            .and_then(Value::as_str)
            .and_then(Fill::parse)
            .filter(|_| self.shape().is_some_and(ShapeKind::closed))
            .unwrap_or(Fill::None)
    }

    pub fn label(&self) -> &'static str {
        if let Some(shape) = self.shape() {
            return shape.label();
        }
        match self.kind.as_str() {
            "pen" => "Pena",
            "cloud" => "Awan revisi",
            "stamp" => "Stempel",
            "note" => "Catatan",
            "sign" => "Tanda tangan",
            _ => "Anotasi",
        }
    }

    /// Ujung garis dan panah; keduanya diubah lewat ujung, bukan kotak.
    pub fn ends(&self) -> Option<[Point; 2]> {
        let open = matches!(self.shape()?, ShapeKind::Line | ShapeKind::Arrow);
        match self.pts.as_slice() {
            &[a, b, ..] if open => Some([a, b]),
            _ => None,
        }
    }

    /// Ubah ukuran pena, bentuk, dan awan: titiknya dipindah ke kotak `to`. Untuk garis dan
    /// panah `to` berisi kedua ujungnya `[ax, ay, bx, by]`.
    pub fn reshape(&mut self, to: [f64; 4]) {
        if let (Some(_), Some(shape)) = (self.ends(), self.shape()) {
            self.pts = shape.trace([to[0], to[1]], [to[2], to[3]]);
            return;
        }
        if !matches!(self.kind.as_str(), "pen" | "cloud") {
            return;
        }
        let from = self.bounds();
        // Sisi selebar nol (garis tegak) hanya digeser.
        let map = |v: f64, axis: usize| {
            let (a, b) = (from[axis], from[axis + 2]);
            let (c, d) = (to[axis], to[axis + 2]);
            if b - a > 0.0 {
                c + (v - a) * (d - c) / (b - a)
            } else {
                c + (v - a)
            }
        };
        for p in &mut self.pts {
            *p = [map(p[0], 0), map(p[1], 1)];
        }
    }

    /// Kotak pembatas [x0, y0, x1, y1].
    pub fn bounds(&self) -> [f64; 4] {
        let Some(&[x, y]) = self.pts.first() else {
            return [0.0; 4];
        };
        let number = |key: &str| self.extra.get(key).and_then(Value::as_f64).unwrap_or(0.0);
        match self.kind.as_str() {
            "stamp" => {
                let text = self.text.as_deref().unwrap_or("");
                let size = self.size.unwrap_or(STAMP_SIZE);
                let (w, h) = text_box(text, size);
                [x, y, x + w + 16.0, y + h + 10.0]
            }
            "note" => [x - 9.0, y - 9.0, x + 9.0, y + 9.0],
            "sign" => [x, y, x + number("w"), y + number("h")],
            _ => self.pts.iter().fold([x, y, x, y], |b, &[x, y]| {
                [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
            }),
        }
    }

    /// Apakah titik halaman mengenai markup ini.
    pub fn hit(&self, p: Point, tolerance: f64) -> bool {
        let near = |line: &[Point]| {
            line.windows(2)
                .any(|w| segment_distance(p, w[0], w[1]) <= tolerance)
        };
        let [x0, y0, x1, y1] = self.bounds();
        let inside = p[0] >= x0 - tolerance
            && p[0] <= x1 + tolerance
            && p[1] >= y0 - tolerance
            && p[1] <= y1 + tolerance;
        match self.kind.as_str() {
            "pen" => near(&self.pts) || (self.fill() != Fill::None && inside),
            // Hanya tepinya, agar isi di dalam awan tetap bisa diklik.
            "cloud" => near(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]),
            _ => inside,
        }
    }
}

fn segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    };
    distance(p, [a[0] + t * dx, a[1] + t * dy])
}

/// Perkiraan kotak teks tanpa mengukur fon: lebar rata-rata 0,56 em.
pub fn text_box(text: &str, size: f64) -> (f64, f64) {
    let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
    let lines = text.lines().count().max(1);
    (
        longest.max(1) as f64 * size * 0.56,
        lines as f64 * size * 1.25,
    )
}

/// Titik-titik awan revisi: busur-busur kecil menghadap keluar sepanjang tepi kotak.
pub fn cloud(a: Point, b: Point) -> Vec<Point> {
    const RADIUS: f64 = 9.0;
    const STEPS: u32 = 8;
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    // Searah jarum jam di layar (y ke bawah).
    let corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]];
    let mut out = Vec::new();
    for edge in corners.windows(2) {
        let (from, to) = (edge[0], edge[1]);
        let length = distance(from, to);
        if length == 0.0 {
            continue;
        }
        let count = (length / (2.0 * RADIUS)).round().max(1.0) as u32;
        let along = [(to[0] - from[0]) / length, (to[1] - from[1]) / length];
        let outward = [along[1], -along[0]];
        let half = length / count as f64 / 2.0;
        for k in 0..count {
            let middle = (2 * k + 1) as f64 * half;
            for s in 0..=STEPS {
                let angle = PI * (1.0 - s as f64 / STEPS as f64);
                let (u, v) = (middle + half * angle.cos(), half * angle.sin());
                out.push([
                    from[0] + along[0] * u + outward[0] * v,
                    from[1] + along[1] * u + outward[1] * v,
                ]);
            }
        }
    }
    out
}

fn yes() -> bool {
    true
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    #[serde(default)]
    pub items: Vec<Annot>,
    #[serde(default = "yes")]
    pub show: bool,
    #[serde(default)]
    pub next_id: u64,
    /// Entri yang tidak terbaca; disimpan kembali apa adanya.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Value>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            show: true,
            next_id: 1,
            others: Vec::new(),
        }
    }
}

impl Data {
    /// Dari bagian `annotations` proyek. Entri yang tidak dikenali tidak membuat berkas
    /// gagal dibuka.
    pub fn from_project(value: &Value) -> Self {
        let mut data = Data {
            show: value["show"].as_bool() != Some(false),
            next_id: value["nextId"].as_u64().unwrap_or(1),
            ..Data::default()
        };
        for entry in value["items"].as_array().into_iter().flatten() {
            match serde_json::from_value(entry.clone()) {
                Ok(annot) => data.items.push(annot),
                Err(_) => data.others.push(entry.clone()),
            }
        }
        data
    }

    pub fn to_project(&self) -> Value {
        let mut items: Vec<Value> = self
            .items
            .iter()
            .filter_map(|a| serde_json::to_value(a).ok())
            .collect();
        items.extend(self.others.iter().cloned());
        serde_json::json!({ "items": items, "show": self.show, "nextId": self.next_id })
    }
}

#[derive(Default)]
pub struct Markup {
    pub data: Data,
    /// Naik setiap ada perubahan data.
    pub revision: u64,
    stack: Stack<(Vec<Annot>, &'static str)>,
}

impl Markup {
    pub fn new(mut data: Data) -> Self {
        let largest = data.items.iter().map(|a| a.id).max().unwrap_or(0);
        data.next_id = data.next_id.max(largest + 1);
        Self {
            data,
            ..Self::default()
        }
    }

    pub fn item(&self, id: u64) -> Option<&Annot> {
        self.data.items.iter().find(|a| a.id == id)
    }

    fn change(&mut self, label: &'static str, apply: impl FnOnce(&mut Vec<Annot>)) -> bool {
        let before = self.data.items.clone();
        apply(&mut self.data.items);
        if before == self.data.items {
            return false;
        }
        self.stack.push((before, label));
        self.revision += 1;
        true
    }

    /// `None` bila jenis, jumlah titik, atau isinya tidak sah.
    pub fn add(
        &mut self,
        kind: &str,
        page: usize,
        pts: Vec<Point>,
        color: &str,
        text: Option<String>,
    ) -> Option<u64> {
        self.add_styled(kind, page, pts, color, text, None)
    }

    /// Seperti `add`, dengan tebal garis `width` (poin) bila diberikan.
    pub fn add_styled(
        &mut self,
        kind: &str,
        page: usize,
        pts: Vec<Point>,
        color: &str,
        text: Option<String>,
        width: Option<f64>,
    ) -> Option<u64> {
        self.push(kind, page, pts, color, text, width, Map::new())
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        kind: &str,
        page: usize,
        pts: Vec<Point>,
        color: &str,
        text: Option<String>,
        width: Option<f64>,
        mut extra: Map<String, Value>,
    ) -> Option<u64> {
        let needed = match kind {
            "pen" | "cloud" => 2,
            "stamp" | "note" => 1,
            _ => return None,
        };
        let text = text.map(|t| t.chars().take(TEXT_LIMIT).collect::<String>());
        let empty = text.as_deref().is_none_or(|t| t.trim().is_empty());
        let finite = pts.iter().flatten().all(|v| v.is_finite());
        let colored = color.len() == 7
            && color.starts_with('#')
            && color[1..].chars().all(|c| c.is_ascii_hexdigit());
        if pts.len() < needed || !finite || !colored || (kind == "stamp" && empty) {
            return None;
        }
        let id = self.data.next_id;
        self.data.next_id += 1;
        // Isian tambahan: aplikasi lama mengabaikannya dan memakai tebal bawaan.
        if let Some(w) = width.filter(|w| (0.5..=40.0).contains(w)) {
            extra.insert("lw".into(), w.into());
        }
        let annot = Annot {
            id,
            kind: kind.to_owned(),
            page,
            pts,
            color: Some(color.to_owned()),
            text,
            size: (kind == "stamp").then_some(STAMP_SIZE),
            hidden: false,
            extra,
        };
        self.change("tambah markup", |items| items.push(annot));
        Some(id)
    }

    /// Bentuk dari seretan `a` ke `b`; `None` bila terlalu gepeng atau isinya tidak sah.
    #[allow(clippy::too_many_arguments)]
    pub fn add_shape(
        &mut self,
        shape: ShapeKind,
        page: usize,
        [a, b]: [Point; 2],
        color: &str,
        width: Option<f64>,
        fill: Fill,
    ) -> Option<u64> {
        let (w, h) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
        let flat = if shape.closed() {
            w < 1.0 || h < 1.0
        } else {
            w < 1.0 && h < 1.0
        };
        if flat {
            return None;
        }
        let mut extra = Map::new();
        extra.insert("shape".into(), shape.key().into());
        if shape.closed() && fill != Fill::None {
            extra.insert("fill".into(), fill.key().into());
        }
        self.push("pen", page, shape.trace(a, b), color, None, width, extra)
    }

    /// Tempel tanda tangan (gambar PNG data URL) dengan pojok kiri atas `at`, ukuran `w` x `h`.
    pub fn add_sign(&mut self, page: usize, at: Point, img: &str, w: f64, h: f64) -> Option<u64> {
        if !at.iter().all(|v| v.is_finite()) || !(w > 0.0 && w < 5000.0 && h > 0.0 && h < 5000.0) {
            return None;
        }
        let id = self.data.next_id;
        self.data.next_id += 1;
        let mut extra = Map::new();
        extra.insert("img".into(), Value::String(img.to_owned()));
        extra.insert("w".into(), w.into());
        extra.insert("h".into(), h.into());
        let annot = Annot {
            id,
            kind: "sign".into(),
            page,
            pts: vec![at],
            color: None,
            text: None,
            size: None,
            hidden: false,
            extra,
        };
        self.change("tempel tanda tangan", |items| items.push(annot));
        Some(id)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        self.change("hapus markup", |items| items.retain(|a| a.id != id))
    }

    /// Beberapa markup sekaligus sebagai satu langkah urungkan.
    pub fn remove_many(&mut self, ids: &[u64]) -> bool {
        self.change("hapus markup", |items| {
            items.retain(|a| !ids.contains(&a.id))
        })
    }

    pub fn shift(&mut self, id: u64, dx: f64, dy: f64) -> bool {
        self.change("geser markup", |items| {
            if let Some(a) = items.iter_mut().find(|a| a.id == id) {
                for p in &mut a.pts {
                    *p = [p[0] + dx, p[1] + dy];
                }
            }
        })
    }

    /// Lihat `Annot::reshape`.
    pub fn reshape(&mut self, id: u64, to: [f64; 4]) -> bool {
        if !to.iter().all(|v| v.is_finite()) {
            return false;
        }
        self.change("ubah ukuran markup", |items| {
            if let Some(a) = items.iter_mut().find(|a| a.id == id) {
                a.reshape(to);
            }
        })
    }

    /// Warna, tebal, dan isian markup yang sudah ada. Yang tidak berlaku untuk jenisnya
    /// diabaikan.
    pub fn restyle(&mut self, id: u64, color: &str, width: f64, fill: Fill) -> bool {
        let colored = color.len() == 7
            && color.starts_with('#')
            && color[1..].chars().all(|c| c.is_ascii_hexdigit());
        if !colored || !(0.5..=40.0).contains(&width) {
            return false;
        }
        self.change("ubah gaya markup", |items| {
            let Some(a) = items.iter_mut().find(|a| a.id == id) else {
                return;
            };
            a.color = Some(color.to_owned());
            if matches!(a.kind.as_str(), "pen" | "cloud") && width != a.line_width() {
                a.extra.insert("lw".into(), width.into());
            }
            if a.shape().is_some_and(ShapeKind::closed) {
                match fill {
                    Fill::None => a.extra.remove("fill"),
                    _ => a.extra.insert("fill".into(), fill.key().into()),
                };
            }
        })
    }

    /// Ubah ukuran huruf stempel (poin).
    pub fn set_stamp_size(&mut self, id: u64, size: f64) -> bool {
        if !(4.0..=200.0).contains(&size) {
            return false;
        }
        self.change("ubah ukuran stempel", |items| {
            if let Some(a) = items.iter_mut().find(|a| a.id == id && a.kind == "stamp") {
                a.size = Some(size);
            }
        })
    }

    /// Pindah dan ubah ukuran tanda tangan ke kotak `[x0, y0, x1, y1]`.
    pub fn set_sign_rect(&mut self, id: u64, rect: [f64; 4]) -> bool {
        let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
        if !rect.iter().all(|v| v.is_finite()) || !(w > 0.0 && w < 5000.0 && h > 0.0 && h < 5000.0)
        {
            return false;
        }
        self.change("ubah ukuran tanda tangan", |items| {
            if let Some(a) = items.iter_mut().find(|a| a.id == id && a.kind == "sign") {
                a.pts = vec![[rect[0], rect[1]]];
                a.extra.insert("w".into(), w.into());
                a.extra.insert("h".into(), h.into());
            }
        })
    }

    pub fn set_hidden(&mut self, id: u64, hidden: bool) -> bool {
        self.change("sembunyikan markup", |items| {
            if let Some(a) = items.iter_mut().find(|a| a.id == id) {
                a.hidden = hidden;
            }
        })
    }

    /// Tampil atau sembunyi semua; ikut tersimpan, bukan langkah urungkan.
    pub fn set_show(&mut self, show: bool) {
        if show != self.data.show {
            self.data.show = show;
            self.revision += 1;
        }
    }

    /// Markup paling atas di titik itu.
    pub fn at(&self, page: usize, p: Point, tolerance: f64) -> Option<u64> {
        if !self.data.show {
            return None;
        }
        self.data
            .items
            .iter()
            .rev()
            .find(|a| a.page == page && !a.hidden && a.hit(p, tolerance))
            .map(|a| a.id)
    }

    pub fn can_undo(&self) -> bool {
        self.stack.can_undo()
    }

    pub fn undo_order(&self) -> Option<u64> {
        self.stack.undo_order()
    }

    pub fn redo_order(&self) -> Option<u64> {
        self.stack.redo_order()
    }

    pub fn undo(&mut self) -> Option<&'static str> {
        self.replay(false)
    }

    pub fn redo(&mut self) -> Option<&'static str> {
        self.replay(true)
    }

    fn replay(&mut self, forward: bool) -> Option<&'static str> {
        let items = &mut self.data.items;
        let label = self.stack.step(forward, |(saved, label)| {
            // Tiap langkah menyimpan keadaan "seberang"; ditukar setiap dipakai.
            std::mem::swap(items, saved);
            *label
        })?;
        self.revision += 1;
        Some(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_move_remove_undo_and_unknown_kinds_survive() {
        let source = serde_json::json!({
            "items": [{ "id": 4, "type": "sign", "page": 0, "pts": [[1.0, 2.0]],
                        "img": "data:image/png;base64,AA==", "w": 30.0, "h": 10.0 }],
            "show": true, "nextId": 5
        });
        let data: Data = serde_json::from_value(source.clone()).unwrap();
        assert_eq!(serde_json::to_value(&data).unwrap(), source);

        let mut m = Markup::new(data);
        assert!(m.add("stamp", 0, vec![[0., 0.]], "#ff0000", None).is_none());
        assert!(m.add("pen", 0, vec![[0., 0.]], "#ff0000", None).is_none());
        assert!(
            m.add("pen", 0, vec![[0., 0.], [9., 0.]], "red", None)
                .is_none()
        );
        let id = m
            .add("pen", 0, vec![[0., 0.], [100., 0.]], "#ff0000", None)
            .unwrap();
        assert_eq!(id, 5);
        assert_eq!(m.at(0, [50., 2.], 3.0), Some(id));
        assert!(m.shift(id, 0.0, 10.0));
        assert_eq!(m.item(id).unwrap().pts[0], [0., 10.]);
        assert_eq!(m.undo(), Some("geser markup"));
        assert_eq!(m.item(id).unwrap().pts[0], [0., 0.]);
        assert_eq!(m.redo(), Some("geser markup"));
        assert_eq!(m.item(id).unwrap().pts[0], [0., 10.]);
        m.undo();
        m.undo();
        assert!(m.item(id).is_none());
    }

    #[test]
    fn shapes_are_saved_as_pen_and_filled_ones_can_be_hit_inside() {
        // Ubah ukuran dan gaya: kotak diskalakan, panah dibentuk ulang dari ujungnya.
        let mut m = Markup::new(Data::default());
        let ends = [[10.0, 10.0], [30.0, 20.0]];
        let rect = m
            .add_shape(ShapeKind::Rect, 0, ends, "#ff3b30", None, Fill::None)
            .unwrap();
        assert!(m.reshape(rect, [0.0, 0.0, 40.0, 40.0]));
        assert_eq!(m.item(rect).unwrap().bounds(), [0.0, 0.0, 40.0, 40.0]);
        assert!(m.restyle(rect, "#0a84ff", 8.0, Fill::Solid));
        let a = m.item(rect).unwrap();
        assert_eq!(
            (a.color(), a.line_width(), a.fill()),
            ("#0a84ff", 8.0, Fill::Solid)
        );
        assert!(!m.restyle(rect, "biru", 8.0, Fill::Solid));
        let arrow = m
            .add_shape(ShapeKind::Arrow, 0, ends, "#ff3b30", None, Fill::None)
            .unwrap();
        m.reshape(arrow, [10.0, 10.0, 10.0, 90.0]);
        let a = m.item(arrow).unwrap();
        assert_eq!(a.ends(), Some([[10.0, 10.0], [10.0, 90.0]]));
        assert_eq!(a.pts.len(), 5);
        let mut m = Markup::default();
        let drag = [[0., 0.], [100., 60.]];
        let solid = m
            .add_shape(ShapeKind::Rect, 0, drag, "#ff0000", None, Fill::Solid)
            .unwrap();
        assert!(m.item(solid).unwrap().hit([50., 30.], 1.0));
        let hollow = m
            .add_shape(ShapeKind::Oval, 1, drag, "#ff0000", None, Fill::None)
            .unwrap();
        assert!(!m.item(hollow).unwrap().hit([50., 30.], 1.0));
        let arrow = m
            .add_shape(ShapeKind::Arrow, 0, drag, "#ff0000", None, Fill::Solid)
            .unwrap();
        let back = Data::from_project(&m.data.to_project());
        let [a, b, c] = [0, 1, 2].map(|i| &back.items[i]);
        assert_eq!(
            (a.kind.as_str(), a.label(), a.fill()),
            ("pen", "Kotak", Fill::Solid)
        );
        assert_eq!((b.label(), b.bounds()), ("Oval", [0., 0., 100., 60.]));
        assert_eq!((c.label(), c.fill()), ("Panah", Fill::None));
        assert_eq!(c.id, arrow);
        let flat = [[0., 0.], [100., 0.]];
        assert!(
            m.add_shape(ShapeKind::Rect, 0, flat, "#ff0000", None, Fill::None)
                .is_none()
        );
        assert!(
            m.add_shape(ShapeKind::Line, 0, flat, "#ff0000", None, Fill::None)
                .is_some()
        );
    }

    #[test]
    fn cloud_bulges_outward() {
        let points = cloud([0., 0.], [90., 54.]);
        let top = points.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        let right = points.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        assert!(top < -8.0 && right > 98.0);
    }
}
