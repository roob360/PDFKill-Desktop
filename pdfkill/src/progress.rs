//! Peta progres: penanda elemen di denah, tahap pekerjaan per lembar, dan persen selesai.
//!
//! Aturan mengikuti `PDFKill/src/progress/{model,stages,panelmodel}.js`. Bentuk simpan sama
//! dengan bagian `progress` di berkas `.pkp`.

// Dipakai antarmuka pada langkah berikutnya; hapus baris ini saat sudah tersambung.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::history::Stack;
use crate::takeoff::Point;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Point,
    Line,
    Poly,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Shape::Point => "Titik",
            Shape::Line => "Garis",
            Shape::Poly => "Area",
        }
    }

    pub fn min_points(self) -> usize {
        match self {
            Shape::Point => 1,
            Shape::Line => 2,
            Shape::Poly => 3,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Marker {
    pub id: u64,
    pub page: usize,
    pub shape: Shape,
    pub pts: Vec<Point>,
    /// Tanggal tahap terakhir yang selesai (`YYYY-MM-DD`); `null` bila belum bertanggal.
    #[serde(default)]
    pub date: Option<String>,
    /// Tanggal per tahap.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub st: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Gaya, ukuran titik, tebal garis, dan isian lain.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Marker {
    pub fn name(&self) -> String {
        match &self.label {
            Some(label) if !label.is_empty() => label.clone(),
            _ => format!("{} {}", self.shape.name(), self.id),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stage {
    pub id: String,
    pub name: String,
    pub color: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Pengaturan satu lembar: satu jenis pekerjaan dengan daftar tahap.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Sheet {
    pub work: String,
    pub stages: Vec<Stage>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    #[serde(default)]
    pub items: Vec<Marker>,
    /// Halaman (mulai 0) ke pengaturan lembar.
    #[serde(default)]
    pub sheets: BTreeMap<String, Sheet>,
    #[serde(default = "yes")]
    pub show: bool,
    #[serde(default)]
    pub next_id: u64,
    /// Legenda dan lainnya.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            sheets: BTreeMap::new(),
            show: true,
            next_id: 1,
            extra: Map::new(),
        }
    }
}

/// `true` bila tanggal `YYYY-MM-DD` itu benar-benar ada.
pub fn is_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = text.get(range)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => 0,
    };
    day >= 1 && day <= days
}

/// Tanggal ketikan: "20-05-2026", "20/5/2026", "20.5.2026", atau "2026-05-20".
pub fn parse_date(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.trim().split(['-', '/', '.', ' ']).collect();
    let [a, b, c] = parts[..] else {
        return None;
    };
    let (year, month, day) = if a.len() == 4 { (a, b, c) } else { (c, b, a) };
    if year.len() != 4 || month.len() > 2 || day.len() > 2 {
        return None;
    }
    let iso = format!("{year}-{month:0>2}-{day:0>2}");
    is_iso_date(&iso).then_some(iso)
}

fn done(st: &BTreeMap<String, String>, id: &str) -> bool {
    st.get(id).is_some_and(|d| is_iso_date(d))
}

impl Stage {
    /// Bobot relatif tahap dalam persentase lembar; 1 bila tidak diatur. Disimpan di isian
    /// tambahan `weight`, jadi aplikasi lama mengabaikannya dan berkas tetap terbaca.
    pub fn weight(&self) -> f64 {
        self.extra
            .get("weight")
            .and_then(Value::as_f64)
            .filter(|w| w.is_finite() && *w >= 0.0)
            .unwrap_or(1.0)
    }
}

impl Sheet {
    /// `true` bila ada tahap dengan bobot yang tidak sama.
    pub fn weighted(&self) -> bool {
        self.stages
            .windows(2)
            .any(|w| (w[0].weight() - w[1].weight()).abs() > 1e-9)
    }

    /// Bagian 0..1 yang sudah selesai: jumlah bobot tahap bertanggal dibagi jumlah semua bobot.
    pub fn share(&self, st: &BTreeMap<String, String>) -> f64 {
        let total: f64 = self.stages.iter().map(Stage::weight).sum();
        if total <= 0.0 {
            return 0.0;
        }
        let finished: f64 = self
            .stages
            .iter()
            .filter(|s| done(st, &s.id))
            .map(Stage::weight)
            .sum();
        finished / total
    }

    /// Tahap terakhir menurut urutan yang sudah selesai.
    pub fn last_stage(&self, st: &BTreeMap<String, String>) -> Option<&Stage> {
        self.stages.iter().rev().find(|s| done(st, &s.id))
    }

    /// Bobot tahap bertanggal dibagi jumlah bobot, dalam persen bulat.
    pub fn percent(&self, st: &BTreeMap<String, String>) -> u32 {
        (self.share(st) * 100.0).round() as u32
    }
}

pub const MAX_STAGES: usize = 20;
const MAX_NAME: usize = 60;
const MAX_LABEL: usize = 200;

/// Warna yang berbeda satu sama lain dan terbaca di atas denah putih.
pub const PALETTE: [&str; 12] = [
    "#e6194b", "#3cb44b", "#4363d8", "#f58231", "#911eb4", "#008080", "#9a6324", "#f032e6",
    "#808000", "#000075", "#e8a800", "#00a0c8",
];
/// Warna bila tanggal tidak dibedakan.
pub const SINGLE_COLOR: &str = "#f26b73";

/// Pilihan warna tunggal (nama, warna), sama dengan aplikasi lama.
pub const SINGLE_COLORS: [(&str, &str); 4] = [
    ("Merah", "#e0201b"),
    ("Merah muda", SINGLE_COLOR),
    ("Oranye", "#f58231"),
    ("Hijau", "#2fa84f"),
];

thread_local! {
    static SINGLE: std::cell::Cell<usize> = const { std::cell::Cell::new(1) };
}

thread_local! {
    /// Warna tunggal pilihan bebas; mengalahkan `SINGLE` bila ada.
    static SINGLE_HEX: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

pub fn set_single_color(index: usize) {
    SINGLE.set(index.min(SINGLE_COLORS.len() - 1));
    SINGLE_HEX.set(None);
}

/// Warna tunggal bebas (`#rrggbb`). shortcut: tiap perubahan membocorkan 7 byte karena
/// `date_color` mengembalikan `&'static str`; ganti ke `String` bila jadi masalah.
pub fn set_single_hex(hex: &str) {
    SINGLE_HEX.set(Some(Box::leak(hex.to_owned().into_boxed_str())));
}

pub fn single_color() -> &'static str {
    SINGLE_HEX
        .get()
        .unwrap_or_else(|| SINGLE_COLORS[SINGLE.get()].1)
}

/// Cara mewarnai penanda. Pilihan tampilan; tidak ikut tersimpan.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum ColorMode {
    /// Lembar bertahap: warna tahap terakhir. Lainnya satu warna.
    #[default]
    Stage,
    Single,
    Day,
    Week,
    Month,
}

impl ColorMode {
    pub const ALL: [(ColorMode, &str); 5] = [
        (ColorMode::Stage, "Per tahap"),
        (ColorMode::Single, "Satu warna"),
        (ColorMode::Day, "Per hari"),
        (ColorMode::Week, "Per minggu"),
        (ColorMode::Month, "Per bulan"),
    ];

    /// Kunci kelompok tanggal: harinya, Senin awal minggu, atau bulannya.
    pub fn group(self, iso: &str) -> String {
        if !is_iso_date(iso) {
            return String::new();
        }
        match self {
            ColorMode::Month => iso[..7].to_owned(),
            ColorMode::Week => {
                let day = day_number(iso);
                // 1 Januari 1970 hari Kamis.
                civil_date(day - (day + 3).rem_euclid(7))
            }
            ColorMode::Day => iso.to_owned(),
            ColorMode::Stage | ColorMode::Single => "semua".to_owned(),
        }
    }

    /// Tanggal yang sama selalu berwarna sama.
    pub fn date_color(self, iso: &str) -> &'static str {
        let key = self.group(iso);
        let index = match self {
            ColorMode::Stage | ColorMode::Single => return single_color(),
            _ if key.is_empty() => return single_color(),
            ColorMode::Day => day_number(&key),
            ColorMode::Week => day_number(&key).div_euclid(7),
            ColorMode::Month => {
                let year: i64 = key[..4].parse().unwrap_or_default();
                let month: i64 = key[5..7].parse().unwrap_or_default();
                year * 12 + month
            }
        };
        PALETTE[(index.unsigned_abs() % PALETTE.len() as u64) as usize]
    }
}

/// Jumlah hari sejak 1 Januari 1970 untuk tanggal yang sudah sah.
pub(crate) fn day_number(iso: &str) -> i64 {
    let number = |a: usize, b: usize| iso[a..b].parse::<i64>().unwrap_or_default();
    let (mut year, month, day) = (number(0, 4), number(5, 7), number(8, 10));
    year -= i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_date(day: i64) -> String {
    let time =
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(day.max(0).unsigned_abs() * 86_400);
    crate::project::iso_time(time)[..10].to_owned()
}

/// Baris isian tahap dari dialog.
#[derive(Clone)]
pub struct StageInput {
    /// `None` untuk tahap baru.
    pub id: Option<String>,
    pub name: String,
    pub color: String,
    /// Bobot relatif; semua sama = persentase rata.
    pub weight: f64,
}

/// Susun pengaturan lembar dari isian dialog (aturan `buildConf` aplikasi lama).
pub fn build_sheet(work: &str, rows: &[StageInput]) -> Result<Sheet, String> {
    let work = work.trim();
    if work.is_empty() {
        return Err("Isi nama pekerjaan dulu (mis. Dinding).".into());
    }
    if work.chars().count() > MAX_NAME {
        return Err(format!("Nama pekerjaan maksimal {MAX_NAME} huruf."));
    }
    if rows.is_empty() {
        return Err("Tambahkan minimal satu tahap.".into());
    }
    if rows.len() > MAX_STAGES {
        return Err(format!("Maksimal {MAX_STAGES} tahap."));
    }
    let mut used: BTreeSet<String> = rows.iter().filter_map(|r| r.id.clone()).collect();
    let mut names = BTreeSet::new();
    let mut next = 1;
    let mut stages = Vec::new();
    for row in rows {
        let name = row.name.trim();
        if name.is_empty() {
            return Err("Ada tahap tanpa nama.".into());
        }
        if name.chars().count() > MAX_NAME {
            return Err(format!("Nama tahap maksimal {MAX_NAME} huruf."));
        }
        if !names.insert(name.to_lowercase()) {
            return Err(format!("Nama tahap \"{name}\" dipakai dua kali."));
        }
        let id = row.id.clone().unwrap_or_else(|| {
            while used.contains(&format!("s{next}")) {
                next += 1;
            }
            let id = format!("s{next}");
            used.insert(id.clone());
            id
        });
        if !row.weight.is_finite() || !(0.0..=1000.0).contains(&row.weight) {
            return Err(format!("Bobot tahap \"{name}\" harus 0 sampai 1000."));
        }
        stages.push(Stage {
            id,
            name: name.to_owned(),
            color: row.color.to_lowercase(),
            extra: Map::new(),
        });
    }
    let total: f64 = rows.iter().map(|r| r.weight).sum();
    if total <= 0.0 {
        return Err("Jumlah bobot tahap harus lebih dari 0.".into());
    }
    // Bobot disimpan hanya bila tidak sama; yang rata tetap seperti berkas lama.
    let unequal = rows
        .windows(2)
        .any(|w| (w[0].weight - w[1].weight).abs() > 1e-9);
    if unequal {
        for (stage, row) in stages.iter_mut().zip(rows) {
            stage.extra.insert("weight".into(), json!(row.weight));
        }
    }
    Ok(Sheet {
        work: work.to_owned(),
        stages,
        extra: Map::new(),
    })
}

/// Tanggal dan tahap yang langsung diberikan pada penanda baru.
#[derive(Clone, Debug)]
pub struct Stamp {
    pub stage: String,
    pub date: String,
}

pub fn point_extra(radius: f64) -> Map<String, Value> {
    Map::from_iter([
        ("style".to_owned(), Value::from("kotak")),
        ("r".to_owned(), Value::from(radius)),
    ])
}

/// Alat gambar penanda. Bentuk selain titik, garis, dan area disimpan sebagai garis atau
/// area biasa (aturan `PDFKill/src/progress/shapes.js`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MarkTool {
    Point,
    Line,
    Area,
    Arc,
    Free,
    Rect,
    Circle,
}

impl MarkTool {
    pub fn label(self) -> &'static str {
        match self {
            MarkTool::Point => "Titik",
            MarkTool::Line => "Garis penanda",
            MarkTool::Area => "Area penanda",
            MarkTool::Arc => "Garis lengkung",
            MarkTool::Free => "Garis bebas",
            MarkTool::Rect => "Persegi",
            MarkTool::Circle => "Lingkaran penanda",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            MarkTool::Point => "Klik tiap elemen",
            MarkTool::Line | MarkTool::Area => "Klik titik · Enter selesai · Alt tanpa snap",
            MarkTool::Arc => "Klik awal, titik lewat, akhir",
            MarkTool::Free => "Tahan lalu seret",
            MarkTool::Rect => "Klik dua sudut berhadapan",
            MarkTool::Circle => "Klik pusat, lalu tepi",
        }
    }

    pub fn shape(self) -> Shape {
        match self {
            MarkTool::Point => Shape::Point,
            MarkTool::Line | MarkTool::Arc | MarkTool::Free => Shape::Line,
            MarkTool::Area | MarkTool::Rect | MarkTool::Circle => Shape::Poly,
        }
    }

    /// Jumlah klik yang langsung menyelesaikan gambar.
    pub fn clicks(self) -> Option<usize> {
        match self {
            MarkTool::Point => Some(1),
            MarkTool::Arc => Some(3),
            MarkTool::Rect | MarkTool::Circle => Some(2),
            MarkTool::Line | MarkTool::Area | MarkTool::Free => None,
        }
    }

    /// Titik bentuk jadi dari titik yang diklik.
    pub fn outline(self, p: &[Point]) -> Vec<Point> {
        match (self, p) {
            (MarkTool::Arc, &[a, b, c, ..]) => crate::takeoff::arc_points(a, b, c),
            (MarkTool::Rect, &[a, b, ..]) => vec![a, [b[0], a[1]], b, [a[0], b[1]]],
            (MarkTool::Circle, &[c, edge, ..]) => {
                let (dx, dy) = (edge[0] - c[0], edge[1] - c[1]);
                let (r, from) = (dx.hypot(dy), dy.atan2(dx));
                (0..64)
                    .map(|i| {
                        let a = from + std::f64::consts::TAU * f64::from(i) / 64.0;
                        [c[0] + r * a.cos(), c[1] + r * a.sin()]
                    })
                    .collect()
            }
            _ => p.to_vec(),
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
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Sederhanakan coretan (Douglas-Peucker): buang titik yang nyaris di garis lurus.
pub fn simplify(points: &[Point], tolerance: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0, points.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        let mut worst = (tolerance, None);
        for k in i + 1..j {
            let d = segment_distance(points[k], points[i], points[j]);
            if d > worst.0 {
                worst = (d, Some(k));
            }
        }
        if let Some(k) = worst.1 {
            keep[k] = true;
            stack.push((i, k));
            stack.push((k, j));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(&p, kept)| kept.then_some(p))
        .collect()
}

/// Ringkasan satu lembar.
#[derive(PartialEq, Debug, Default)]
pub struct Summary {
    pub total: usize,
    pub dated: usize,
    pub pending: usize,
    /// Rata-rata persen semua elemen; `None` bila lembar belum bertahap atau kosong.
    pub overall: Option<u32>,
    /// Jumlah elemen yang sudah melewati tiap tahap, urut seperti pengaturan.
    pub stage_counts: Vec<usize>,
}

/// Keadaan yang dipulihkan oleh urungkan.
#[derive(Clone)]
struct Snapshot {
    items: Vec<Marker>,
    sheets: BTreeMap<String, Sheet>,
}

#[derive(Default)]
pub struct Progress {
    pub data: Data,
    /// Naik setiap ada perubahan data.
    pub revision: u64,
    stack: Stack<(Snapshot, &'static str)>,
}

impl Progress {
    pub fn new(mut data: Data) -> Self {
        let largest = data.items.iter().map(|m| m.id).max().unwrap_or(0);
        data.next_id = data.next_id.max(largest + 1);
        Self {
            data,
            ..Self::default()
        }
    }

    pub fn sheet(&self, page: usize) -> Option<&Sheet> {
        self.data.sheets.get(&page.to_string())
    }

    pub fn marker(&self, id: u64) -> Option<&Marker> {
        self.data.items.iter().find(|m| m.id == id)
    }

    pub fn summary(&self, page: usize) -> Summary {
        let here: Vec<&Marker> = self.data.items.iter().filter(|m| m.page == page).collect();
        let dated = here
            .iter()
            .filter(|m| m.date.as_deref().is_some_and(is_iso_date))
            .count();
        let sheet = self.sheet(page);
        let overall = sheet.filter(|_| !here.is_empty()).map(|s| {
            let sum: u32 = here.iter().map(|m| s.percent(&m.st)).sum();
            (sum as f64 / here.len() as f64).round() as u32
        });
        let stage_counts = sheet.map_or_else(Vec::new, |s| {
            s.stages
                .iter()
                .map(|stage| here.iter().filter(|m| done(&m.st, &stage.id)).count())
                .collect()
        });
        Summary {
            total: here.len(),
            dated,
            pending: here.len() - dated,
            overall,
            stage_counts,
        }
    }

    /// Satu langkah urungkan berisi keadaan sebelum perubahan.
    pub(crate) fn change(&mut self, label: &'static str, apply: impl FnOnce(&mut Data)) -> bool {
        let before = Snapshot {
            items: self.data.items.clone(),
            sheets: self.data.sheets.clone(),
        };
        apply(&mut self.data);
        if before.items == self.data.items && before.sheets == self.data.sheets {
            return false;
        }
        self.stack.push((before, label));
        self.revision += 1;
        true
    }

    /// `None` bila jumlah titik tidak sesuai bentuk. Dengan `stamp`, penanda baru langsung
    /// bertahap dan bertanggal dalam satu langkah urungkan.
    pub fn add(
        &mut self,
        page: usize,
        shape: Shape,
        pts: Vec<Point>,
        extra: Map<String, Value>,
        stamp: Option<&Stamp>,
    ) -> Option<u64> {
        let stamp = stamp.filter(|s| {
            is_iso_date(&s.date)
                && self
                    .sheet(page)
                    .is_some_and(|sheet| sheet.stages.iter().any(|st| st.id == s.stage))
        });
        let st: BTreeMap<String, String> = stamp
            .map(|s| (s.stage.clone(), s.date.clone()))
            .into_iter()
            .collect();
        let date = stamp.map(|s| s.date.clone());
        if pts.len() < shape.min_points() || (shape == Shape::Point && pts.len() != 1) {
            return None;
        }
        let id = self.data.next_id;
        self.data.next_id += 1;
        self.change("tambah penanda", |data| {
            data.items.push(Marker {
                id,
                page,
                shape,
                pts,
                date,
                st,
                label: None,
                extra,
            });
        });
        Some(id)
    }

    /// Setengah lebar penanda titik baru: median titik yang sudah ada di halaman itu, atau
    /// 0,6% sisi terpendek halaman (2,5 sampai 8).
    pub fn auto_radius(&self, page: usize, size: (f64, f64)) -> f64 {
        let mut radii: Vec<f64> = self
            .data
            .items
            .iter()
            .filter(|m| m.page == page && m.shape == Shape::Point)
            .filter_map(|m| m.extra.get("r").and_then(Value::as_f64))
            .filter(|&r| r > 0.0)
            .collect();
        radii.sort_by(f64::total_cmp);
        radii
            .get(radii.len() / 2)
            .copied()
            .unwrap_or_else(|| (size.0.min(size.1) * 0.006).clamp(2.5, 8.0))
    }

    /// Penanda titik yang sudah menempati tempat ini.
    pub fn point_at(&self, page: usize, at: Point, radius: f64) -> Option<u64> {
        self.data
            .items
            .iter()
            .filter(|m| m.page == page && m.shape == Shape::Point)
            .filter_map(|m| {
                let p = m.pts.first()?;
                let own = m.extra.get("r").and_then(Value::as_f64).unwrap_or(radius);
                let d = (p[0] - at[0]).hypot(p[1] - at[1]);
                (d < radius.max(own)).then_some((d, m.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    /// Atur (atau hapus) pengaturan satu lembar. Penanda lembar itu menyesuaikan: tanggal
    /// lama menjadi tanggal tahap pertama, tanggal tahap yang dibuang hilang.
    pub fn set_sheet(&mut self, page: usize, sheet: Option<Sheet>) -> bool {
        self.change("atur lembar", |data| {
            for m in data.items.iter_mut().filter(|m| m.page == page) {
                let Some(sheet) = &sheet else {
                    // Tanggal terakhir tetap tercatat.
                    m.st.clear();
                    continue;
                };
                if m.st.is_empty()
                    && let (Some(date), Some(first)) = (&m.date, sheet.stages.first())
                {
                    m.st.insert(first.id.clone(), date.clone());
                }
                m.st.retain(|id, _| sheet.stages.iter().any(|s| &s.id == id));
                m.date = sheet
                    .last_stage(&m.st)
                    .and_then(|s| m.st.get(&s.id).cloned());
            }
            match sheet {
                Some(sheet) => {
                    data.sheets.insert(page.to_string(), sheet);
                }
                None => {
                    data.sheets.remove(&page.to_string());
                }
            }
        })
    }

    /// Ukuran (0,5 sampai 4) dan letak legenda per halaman; tampilan saja.
    pub fn place_legend(&mut self, page: usize, at: Option<Point>, scale: Option<f64>) {
        let legend = self
            .data
            .extra
            .entry("legend")
            .or_insert_with(|| Value::Object(Map::new()));
        if !legend.is_object() {
            *legend = Value::Object(Map::new());
        }
        let before = legend.clone();
        if let Some(at) = at {
            if !legend["pos"].is_object() {
                legend["pos"] = Value::Object(Map::new());
            }
            legend["pos"][page.to_string()] = serde_json::json!(at);
        }
        if let Some(scale) = scale {
            legend["scale"] = Value::from(scale.clamp(0.5, 4.0));
        }
        if *legend != before {
            self.revision += 1;
        }
    }

    pub fn legend_scale(&self) -> f64 {
        let legend = self.data.extra.get("legend");
        legend.and_then(|l| l["scale"].as_f64()).unwrap_or(1.0)
    }

    /// Tampil atau sembunyi legenda; ikut tersimpan, bukan langkah urungkan.
    pub fn set_legend(&mut self, on: bool) {
        if self.legend_shown() == on {
            return;
        }
        let legend = self
            .data
            .extra
            .entry("legend")
            .or_insert_with(|| Value::Object(Map::new()));
        if !legend.is_object() {
            *legend = Value::Object(Map::new());
        }
        legend["on"] = Value::from(on);
        self.revision += 1;
    }

    pub fn legend_shown(&self) -> bool {
        self.data
            .extra
            .get("legend")
            .and_then(|l| l["on"].as_bool())
            != Some(false)
    }

    /// Ganti nama; nama kosong kembali ke nama otomatis. Satu langkah urungkan.
    pub fn rename(&mut self, names: &[(u64, String)]) -> Result<bool, String> {
        if names
            .iter()
            .any(|(_, n)| n.trim().chars().count() > MAX_LABEL)
        {
            return Err(format!("Nama maksimal {MAX_LABEL} huruf"));
        }
        Ok(self.change("ganti nama", |data| {
            for (id, name) in names {
                if let Some(m) = data.items.iter_mut().find(|m| m.id == *id) {
                    let name = name.trim();
                    m.label = (!name.is_empty()).then(|| name.to_owned());
                }
            }
        }))
    }

    /// Nama berurutan menurut urutan pembuatan: awalan lalu nomor.
    pub fn name_in_order(
        &mut self,
        ids: &BTreeSet<u64>,
        prefix: &str,
        start: u64,
    ) -> Result<bool, String> {
        let names: Vec<(u64, String)> = ids
            .iter()
            .zip(start..)
            .map(|(&id, n)| (id, format!("{prefix}{n}")))
            .collect();
        self.rename(&names)
    }

    /// Pindahkan satu titik sebuah penanda.
    pub fn move_vertex(&mut self, id: u64, index: usize, to: Point) -> bool {
        if !to.iter().all(|v| v.is_finite()) {
            return false;
        }
        self.change("geser titik", |data| {
            let point = data
                .items
                .iter_mut()
                .find(|m| m.id == id)
                .and_then(|m| m.pts.get_mut(index));
            if let Some(point) = point {
                *point = to;
            }
        })
    }

    /// Geser seluruh penanda terpilih.
    pub fn shift(&mut self, ids: &BTreeSet<u64>, dx: f64, dy: f64) -> bool {
        if !(dx.is_finite() && dy.is_finite()) {
            return false;
        }
        self.change("geser penanda", |data| {
            for m in data.items.iter_mut().filter(|m| ids.contains(&m.id)) {
                for p in &mut m.pts {
                    *p = [p[0] + dx, p[1] + dy];
                }
            }
        })
    }

    pub fn remove(&mut self, ids: &BTreeSet<u64>) -> bool {
        self.change("hapus penanda", |data| {
            data.items.retain(|m| !ids.contains(&m.id));
        })
    }

    /// Isi (`Some`) atau hapus (`None`) tanggal. Pada lembar bertahap, `stage` wajib dan ada.
    /// Penanda di lembar tanpa tahap hanya memakai `date`.
    pub fn set_date(
        &mut self,
        ids: &BTreeSet<u64>,
        date: Option<&str>,
        stage: Option<&str>,
    ) -> Result<bool, String> {
        if date.is_some_and(|d| !is_iso_date(d)) {
            return Err("Tanggal tidak valid".into());
        }
        let missing = self
            .data
            .items
            .iter()
            .filter(|m| ids.contains(&m.id))
            .filter_map(|m| self.sheet(m.page))
            .any(|sheet| !sheet.stages.iter().any(|s| Some(s.id.as_str()) == stage));
        // Menghapus tanpa menyebut tahap berarti menghapus semua tanggal.
        if missing && (date.is_some() || stage.is_some()) {
            return Err("Pilih tahap yang ada di lembar ini".into());
        }
        let label = if date.is_some() {
            "beri tanggal"
        } else {
            "hapus tanggal"
        };
        Ok(self.change(label, |data| {
            let sheets = &data.sheets;
            for m in data.items.iter_mut().filter(|m| ids.contains(&m.id)) {
                let sheet = sheets.get(&m.page.to_string());
                match (sheet, stage, date) {
                    (None, _, date) => {
                        m.st.clear();
                        m.date = date.map(str::to_owned);
                    }
                    (Some(sheet), Some(stage), date) => {
                        match date {
                            Some(date) => {
                                m.st.insert(stage.into(), date.into());
                            }
                            None => {
                                m.st.remove(stage);
                            }
                        }
                        m.date = sheet
                            .last_stage(&m.st)
                            .and_then(|s| m.st.get(&s.id).cloned());
                    }
                    (Some(_), None, _) => {
                        m.st.clear();
                        m.date = None;
                    }
                }
            }
        }))
    }

    /// Ikut tersimpan, tetapi bukan langkah urungkan.
    pub fn set_shown(&mut self, shown: bool) {
        if self.data.show != shown {
            self.data.show = shown;
            self.revision += 1;
        }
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
        self.swap(false)
    }

    pub fn redo(&mut self) -> Option<&'static str> {
        self.swap(true)
    }

    /// Tukar keadaan sekarang dengan yang tersimpan.
    fn swap(&mut self, forward: bool) -> Option<&'static str> {
        let data = &mut self.data;
        let label = self.stack.step(forward, |(snapshot, label)| {
            std::mem::swap(&mut snapshot.items, &mut data.items);
            std::mem::swap(&mut snapshot.sheets, &mut data.sheets);
            *label
        })?;
        self.revision += 1;
        Some(label)
    }

    /// Perlu ditulis ke `.pkp` bila ada isinya.
    pub fn is_empty(&self) -> bool {
        self.data.items.is_empty() && self.data.sheets.is_empty() && self.data.extra.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn staged() -> Progress {
        let data: Data = serde_json::from_value(json!({
            "sheets": { "0": { "work": "Dinding", "stages": [
                { "id": "s1", "name": "Bata", "color": "#111111" },
                { "id": "s2", "name": "Plester", "color": "#222222" },
                { "id": "s3", "name": "Cat", "color": "#333333" }
            ] } }
        }))
        .unwrap();
        Progress::new(data)
    }

    fn plain(p: &mut Progress, page: usize, shape: Shape, pts: &[Point]) -> Option<u64> {
        p.add(page, shape, pts.to_vec(), Map::new(), None)
    }

    fn set(ids: &[u64]) -> BTreeSet<u64> {
        ids.iter().copied().collect()
    }

    #[test]
    fn dates_are_checked_and_parsed() {
        assert!(is_iso_date("2024-02-29") && !is_iso_date("2026-02-29"));
        assert!(
            !is_iso_date("2026-13-01") && !is_iso_date("2026-1-01") && !is_iso_date("+026-01-01")
        );
        assert_eq!(parse_date("20/5/2026").as_deref(), Some("2026-05-20"));
        assert_eq!(parse_date(" 20.05.2026 ").as_deref(), Some("2026-05-20"));
        assert_eq!(parse_date("2026-5-2").as_deref(), Some("2026-05-02"));
        assert_eq!(parse_date("31-02-2026"), None);
        assert_eq!(parse_date("5/2026"), None);
    }

    #[test]
    fn stages_percent_and_summary() {
        let mut p = staged();
        let a = plain(&mut p, 0, Shape::Point, &[[1., 1.]]).unwrap();
        let b = plain(&mut p, 0, Shape::Line, &[[0., 0.], [1., 0.]]).unwrap();
        assert!(plain(&mut p, 0, Shape::Poly, &[[0., 0.], [1., 0.]]).is_none());
        p.set_date(&set(&[a, b]), Some("2026-11-01"), Some("s1"))
            .unwrap();
        p.set_date(&set(&[a]), Some("2026-11-05"), Some("s2"))
            .unwrap();
        assert_eq!(p.marker(a).unwrap().date.as_deref(), Some("2026-11-05"));
        let summary = p.summary(0);
        assert_eq!(summary.stage_counts, [2, 1, 0]);
        // 67% dan 33% dirata-rata menjadi 50%.
        assert_eq!(
            (summary.total, summary.dated, summary.overall),
            (2, 2, Some(50))
        );

        // Menghapus tahap terakhir: tanggal kembali ke tahap sebelumnya.
        p.set_date(&set(&[a]), None, Some("s2")).unwrap();
        assert_eq!(p.marker(a).unwrap().date.as_deref(), Some("2026-11-01"));
        p.set_date(&set(&[a]), None, None).unwrap();
        assert!(p.marker(a).unwrap().date.is_none() && p.marker(a).unwrap().st.is_empty());
        assert_eq!(p.summary(0).pending, 1);

        assert!(p.set_date(&set(&[b]), Some("2026-11-01"), None).is_err());
        assert!(
            p.set_date(&set(&[b]), Some("2026-11-01"), Some("s9"))
                .is_err()
        );
        assert!(p.set_date(&set(&[b]), Some("besok"), Some("s1")).is_err());
    }

    #[test]
    fn unstaged_sheet_and_undo() {
        let mut p = Progress::default();
        let a = plain(&mut p, 3, Shape::Point, &[[1., 1.]]).unwrap();
        p.set_date(&set(&[a]), Some("2026-11-02"), None).unwrap();
        assert_eq!(p.summary(3).overall, None);
        assert_eq!(p.undo(), Some("beri tanggal"));
        assert!(p.marker(a).unwrap().date.is_none());
        assert_eq!(p.redo(), Some("beri tanggal"));
        assert!(p.remove(&set(&[a])) && p.data.items.is_empty());
        p.undo();
        assert_eq!(p.data.items.len(), 1);
        assert!(
            !p.remove(&set(&[99])),
            "tidak ada yang berubah, tidak jadi langkah"
        );
    }

    #[test]
    fn color_groups() {
        // 5 November 2026 hari Kamis; Seninnya tanggal 2.
        assert_eq!(ColorMode::Week.group("2026-11-05"), "2026-11-02");
        assert_eq!(ColorMode::Week.group("2026-11-02"), "2026-11-02");
        assert_eq!(ColorMode::Week.group("2026-11-01"), "2026-10-26");
        assert_eq!(ColorMode::Month.group("2026-11-05"), "2026-11");
        assert_eq!(day_number("1970-01-01"), 0);
        assert_eq!(civil_date(day_number("2024-02-29")), "2024-02-29");
        assert_eq!(
            ColorMode::Week.date_color("2026-11-02"),
            ColorMode::Week.date_color("2026-11-08")
        );
        assert_ne!(
            ColorMode::Day.date_color("2026-11-02"),
            ColorMode::Day.date_color("2026-11-03")
        );
        assert_eq!(ColorMode::Single.date_color("2026-11-02"), SINGLE_COLOR);
    }

    fn row(id: Option<&str>, name: &str) -> StageInput {
        StageInput {
            id: id.map(str::to_owned),
            name: name.into(),
            color: "#AABBCC".into(),
            weight: 1.0,
        }
    }

    #[test]
    fn stage_weights_change_the_percent() {
        let mut rows = [row(None, "Bata"), row(None, "Plester"), row(None, "Cat")];
        let equal = build_sheet("W", &rows).unwrap();
        assert!(!equal.weighted());
        assert!(equal.stages[0].extra.get("weight").is_none());
        rows[0].weight = 50.0;
        rows[1].weight = 30.0;
        rows[2].weight = 20.0;
        let sheet = build_sheet("W", &rows).unwrap();
        assert!(sheet.weighted());
        let mut st = BTreeMap::new();
        assert_eq!(sheet.percent(&st), 0);
        st.insert(sheet.stages[0].id.clone(), "2026-11-02".into());
        assert_eq!(sheet.percent(&st), 50);
        st.insert(sheet.stages[2].id.clone(), "2026-11-03".into());
        assert_eq!(sheet.percent(&st), 70);
        // Rata: sepertiga per tahap.
        assert_eq!(equal.percent(&st), 67);
        rows[2].weight = -1.0;
        assert!(build_sheet("W", &rows).is_err());
        rows[2].weight = 0.0;
        rows[0].weight = 0.0;
        rows[1].weight = 0.0;
        assert!(build_sheet("W", &rows).is_err());
    }

    #[test]
    fn stage_dates_set_clear_and_undo_in_one_step() {
        let mut p = Progress::default();
        let a = plain(&mut p, 0, Shape::Point, &[[1., 1.]]).unwrap();
        let two = build_sheet("W", &[row(None, "Bata"), row(None, "Cat")]).unwrap();
        assert!(p.set_sheet(0, Some(two)));
        let edits = vec![
            (a, "s1".to_owned(), Some("2026-11-04".to_owned())),
            (a, "s2".to_owned(), Some("2026-11-09".to_owned())),
            (a, "zz".to_owned(), Some("2026-11-09".to_owned())),
        ];
        assert_eq!(p.set_stage_dates(&edits), 2);
        assert_eq!(p.marker(a).unwrap().date.as_deref(), Some("2026-11-09"));
        assert_eq!(p.set_stage_dates(&[(a, "s2".into(), None)]), 1);
        assert_eq!(p.marker(a).unwrap().date.as_deref(), Some("2026-11-04"));
        p.undo();
        assert_eq!(p.marker(a).unwrap().date.as_deref(), Some("2026-11-09"));
    }

    #[test]
    fn sheet_setup_migrates_dates() {
        assert!(build_sheet(" ", &[row(None, "a")]).is_err());
        assert!(build_sheet("W", &[row(None, "a"), row(None, "A")]).is_err());
        assert!(build_sheet("W", &[]).is_err());
        let sheet = build_sheet("W", &[row(None, "Bata"), row(Some("s1"), "Cat")]).unwrap();
        // Id lama tidak dipakai ulang untuk tahap baru.
        assert_eq!(
            (sheet.stages[0].id.as_str(), sheet.stages[1].id.as_str()),
            ("s2", "s1")
        );
        assert_eq!(sheet.stages[0].color, "#aabbcc");

        let mut p = Progress::default();
        let a = plain(&mut p, 0, Shape::Point, &[[1., 1.]]).unwrap();
        p.set_date(&set(&[a]), Some("2026-11-02"), None).unwrap();
        let two = build_sheet("W", &[row(None, "Bata"), row(None, "Cat")]).unwrap();
        assert!(p.set_sheet(0, Some(two)));
        assert_eq!(p.marker(a).unwrap().st["s1"], "2026-11-02");
        // Tahap yang dibuang kehilangan tanggalnya.
        p.set_sheet(
            0,
            Some(build_sheet("W", &[row(Some("s2"), "Cat")]).unwrap()),
        );
        assert!(p.marker(a).unwrap().st.is_empty() && p.marker(a).unwrap().date.is_none());
        p.undo();
        assert_eq!(p.marker(a).unwrap().date.as_deref(), Some("2026-11-02"));

        let stamp = Stamp {
            stage: "s2".into(),
            date: "2026-11-09".into(),
        };
        let b = p
            .add(0, Shape::Point, vec![[2., 2.]], Map::new(), Some(&stamp))
            .unwrap();
        assert_eq!(p.marker(b).unwrap().date.as_deref(), Some("2026-11-09"));
        // Lembar lain tidak bertahap: tanpa cap.
        let c = p
            .add(4, Shape::Point, vec![[2., 2.]], Map::new(), Some(&stamp))
            .unwrap();
        assert!(p.marker(c).unwrap().date.is_none());
    }

    #[test]
    fn rename_and_move_are_single_steps() {
        let mut p = Progress::default();
        let a = plain(&mut p, 0, Shape::Line, &[[0., 0.], [10., 0.]]).unwrap();
        let b = plain(&mut p, 0, Shape::Point, &[[5., 5.]]).unwrap();
        assert!(p.name_in_order(&set(&[b, a]), "D-", 7).unwrap());
        assert_eq!(
            (p.marker(a).unwrap().name(), p.marker(b).unwrap().name()),
            ("D-7".into(), "D-8".into())
        );
        p.undo();
        assert!(p.marker(a).unwrap().label.is_none() && p.marker(b).unwrap().label.is_none());

        p.rename(&[(a, "  Dinding utara ".into())]).unwrap();
        assert_eq!(p.marker(a).unwrap().name(), "Dinding utara");
        p.rename(&[(a, "".into())]).unwrap();
        assert_eq!(p.marker(a).unwrap().name(), "Garis 1");
        assert!(p.rename(&[(a, "x".repeat(201))]).is_err());

        assert!(p.move_vertex(a, 1, [20., 3.]));
        assert!(!p.move_vertex(a, 9, [1., 1.]) && !p.move_vertex(a, 0, [f64::NAN, 0.]));
        assert!(p.shift(&set(&[a, b]), 1., 2.));
        assert_eq!(p.marker(a).unwrap().pts, [[1., 2.], [21., 5.]]);
        assert_eq!(p.marker(b).unwrap().pts, [[6., 7.]]);
        assert_eq!(p.undo(), Some("geser penanda"));
        assert_eq!(p.undo(), Some("geser titik"));
        assert_eq!(p.marker(a).unwrap().pts, [[0., 0.], [10., 0.]]);
    }

    #[test]
    fn shapes_and_points() {
        assert_eq!(
            MarkTool::Rect.outline(&[[0., 0.], [4., 2.]]),
            [[0., 0.], [4., 0.], [4., 2.], [0., 2.]]
        );
        let circle = MarkTool::Circle.outline(&[[10., 10.], [13., 10.]]);
        assert_eq!((circle.len(), circle[0]), (64, [13., 10.]));
        assert_eq!(
            simplify(&[[0., 0.], [1., 0.01], [2., 0.], [2., 5.]], 0.1),
            [[0., 0.], [2., 0.], [2., 5.]]
        );

        let mut p = Progress::default();
        assert_eq!(p.auto_radius(0, (595., 842.)), 595. * 0.006);
        assert_eq!(p.auto_radius(0, (2000., 3000.)), 8.0);
        let a = p
            .add(0, Shape::Point, vec![[100., 100.]], point_extra(5.0), None)
            .unwrap();
        assert_eq!(p.auto_radius(0, (595., 842.)), 5.0);
        assert_eq!(p.point_at(0, [103., 100.], 5.0), Some(a));
        assert_eq!(p.point_at(0, [106., 100.], 5.0), None);
        assert_eq!(p.point_at(1, [100., 100.], 5.0), None);
        assert_eq!(p.marker(a).unwrap().extra["style"], "kotak");
    }

    #[test]
    fn unknown_fields_and_null_date_survive() {
        let source = json!({
            "items": [{ "id": 5, "page": 0, "shape": "point", "pts": [[1.0, 2.0]], "date": null, "r": 4.5, "style": "kotak" }],
            "sheets": {}, "show": false, "legend": { "on": true }, "nextId": 2
        });
        let p = Progress::new(serde_json::from_value(source).unwrap());
        let out = serde_json::to_value(&p.data).unwrap();
        assert!(out["items"][0].as_object().unwrap().contains_key("date"));
        assert_eq!(out["items"][0]["style"], "kotak");
        assert_eq!(out["items"][0]["r"], 4.5);
        assert_eq!(out["legend"], json!({ "on": true }));
        assert_eq!(
            (out["show"].as_bool(), out["nextId"].as_u64()),
            (Some(false), Some(6))
        );
    }
}
