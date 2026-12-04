//! Data takeoff: item, pengukuran, skala, hitungan, dan riwayat urungkan.
//!
//! Aturan hitung mengikuti `PDFKill/src/engineering/model.js`. Bentuk simpan sama dengan
//! bagian `takeoff` di berkas `.pkp`; isian yang belum dikenal disimpan apa adanya.
//! Koordinat: satuan PDF, asal kiri atas halaman. Skala: meter per satuan PDF.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::history::Stack;

pub type Point = [f64; 2];

pub const M_PER_PAPER_PT: f64 = 0.0254 / 72.0;

const PALETTE: [&str; 8] = [
    "#ff453a", "#0a84ff", "#30d158", "#ff9f0a", "#bf5af2", "#64d2ff", "#ffd60a", "#ff375f",
];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Count,
    Linear,
    Area,
    Segment,
    Circle,
    Arc,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Count => "Hitung",
            Kind::Linear => "Garis",
            Kind::Area => "Luas",
            Kind::Segment => "Ruas",
            Kind::Circle => "Lingkaran",
            Kind::Arc => "Busur",
        }
    }

    pub fn unit(self) -> Unit {
        match self {
            Kind::Count => Unit::Each,
            Kind::Linear | Kind::Segment | Kind::Arc => Unit::Metre,
            Kind::Area | Kind::Circle => Unit::Square,
        }
    }

    pub fn min_points(self) -> usize {
        match self {
            Kind::Count => 1,
            Kind::Linear | Kind::Segment | Kind::Circle => 2,
            Kind::Area | Kind::Arc => 3,
        }
    }

    fn is_line(self) -> bool {
        self.unit() == Unit::Metre
    }

    fn is_area(self) -> bool {
        self.unit() == Unit::Square
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Unit {
    Each,
    Metre,
    Square,
    Cubic,
}

impl Unit {
    pub fn label(self) -> &'static str {
        match self {
            Unit::Each => "ea",
            Unit::Metre => "m",
            Unit::Square => "m²",
            Unit::Cubic => "m³",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: u64,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waste: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplier: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Item {
    fn number(&self, key: &str) -> f64 {
        positive(self.extra.get(key).and_then(Value::as_f64))
    }

    /// Volume dan selimut satu unit (bored pile, kolom) untuk item Hitung.
    fn per_unit(&self) -> Option<(f64, f64)> {
        let length = self.number("unitLen");
        if length == 0.0 {
            return None;
        }
        let d = self.number("unitDia");
        if d > 0.0 {
            return Some((PI / 4.0 * d * d * length, PI * d * length));
        }
        let (b, h) = (self.number("unitB"), self.number("unitH"));
        (b > 0.0 && h > 0.0).then_some((b * h * length, 2.0 * (b + h) * length))
    }

    /// Pengali dari bidang denah ke bidang miring.
    fn pitch_factor(&self) -> f64 {
        let degrees = self.number("pitch");
        if degrees > 0.0 && degrees < 89.0 {
            1.0 / degrees.to_radians().cos()
        } else {
            1.0
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measure {
    pub id: u64,
    pub item_id: u64,
    pub page: usize,
    pub pts: Vec<Point>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deduct: bool,
    /// Tinggi sendiri untuk pengukuran panjang.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Kedalaman sendiri untuk pengukuran luas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DimKind {
    #[default]
    Distance,
    /// [pusat, titik di tepi]
    Radius,
    /// [titik tepi, titik tepi seberang]
    Diameter,
    /// [titik lengan, titik sudut, titik lengan]
    Angle,
}

impl DimKind {
    pub fn label(self) -> &'static str {
        match self {
            DimKind::Distance => "Jarak",
            DimKind::Radius => "Jari-jari",
            DimKind::Diameter => "Diameter",
            DimKind::Angle => "Sudut",
        }
    }

    pub fn points(self) -> usize {
        if self == DimKind::Angle { 3 } else { 2 }
    }
}

/// Jarak, jari-jari, diameter, atau sudut yang disimpan di gambar; tidak ikut total kuantitas.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Dimension {
    pub id: u64,
    pub page: usize,
    pub pts: Vec<Point>,
    /// Aplikasi lama tidak menulis jenis untuk jarak.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<DimKind>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Dimension {
    pub fn kind(&self) -> DimKind {
        self.kind.unwrap_or_default()
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Group {
    pub id: u64,
    pub name: String,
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
    pub items: Vec<Item>,
    #[serde(default)]
    pub measures: Vec<Measure>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<Dimension>,
    /// Halaman (mulai 0) ke meter per satuan PDF.
    #[serde(default)]
    pub scales: BTreeMap<String, f64>,
    #[serde(default = "yes")]
    pub apply_all: bool,
    #[serde(default)]
    pub active_item: Option<u64>,
    #[serde(default)]
    pub next_id: u64,
    /// Region, legenda, koordinat, dan lainnya.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            measures: Vec::new(),
            groups: Vec::new(),
            dimensions: Vec::new(),
            scales: BTreeMap::new(),
            apply_all: true,
            active_item: None,
            next_id: 1,
            extra: Map::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Totals {
    pub gross: f64,
    pub deduct: f64,
    pub value: f64,
    /// Jumlah pengukuran.
    pub count: usize,
    /// Pengukuran pada halaman tanpa skala (tidak ikut dijumlah).
    pub unscaled: usize,
    pub wall_area: Option<f64>,
    pub volume: Option<f64>,
    pub perimeter: Option<f64>,
    pub amount: f64,
    pub unit: Option<Unit>,
    /// `amount` ditambah sisa (waste).
    pub order: f64,
}

/// Satu langkah yang bisa diurungkan.
#[derive(Clone, Debug)]
enum Step {
    AddMeasure(Measure),
    RemoveMeasure(Measure, usize),
    EditMeasure {
        before: Measure,
        after: Measure,
    },
    AddItem(Item),
    EditItem {
        before: Item,
        after: Item,
    },
    RemoveItem {
        item: Item,
        index: usize,
        measures: Vec<Measure>,
    },
    Scales {
        before: BTreeMap<String, f64>,
        after: BTreeMap<String, f64>,
    },
    AddDimension(Dimension),
    RemoveDimension(Dimension, usize),
    AddMeasures(Vec<Measure>),
    EditDimension {
        before: Dimension,
        after: Dimension,
    },
    /// Isi `regions` sebelum dan sesudah.
    Regions {
        before: Option<Value>,
        after: Option<Value>,
    },
    /// Item dipecah per tag: item baru, dan ukuran sebelum dan sesudah pindah item.
    Split {
        items: Vec<Item>,
        before: Vec<Measure>,
        after: Vec<Measure>,
    },
    /// Susunan kelompok beserta keanggotaan item.
    Groups {
        before: (Vec<Group>, Vec<Item>),
        after: (Vec<Group>, Vec<Item>),
    },
}

impl Step {
    fn label(&self) -> &'static str {
        match self {
            Step::AddMeasure(_) => "tambah ukuran",
            Step::RemoveMeasure(..) => "hapus ukuran",
            Step::EditMeasure { .. } => "ubah ukuran",
            Step::AddItem(_) => "tambah item",
            Step::EditItem { .. } => "ubah item",
            Step::RemoveItem { .. } => "hapus item",
            Step::Scales { .. } => "atur skala",
            Step::AddDimension(_) => "tambah dimensi",
            Step::RemoveDimension(..) => "hapus dimensi",
            Step::AddMeasures(_) => "salin ukuran",
            Step::Split { .. } => "pisah per tag",
            Step::Groups { .. } => "ubah kelompok",
            Step::EditDimension { .. } => "ubah dimensi",
            Step::Regions { .. } => "ubah region skala",
        }
    }
}

#[derive(Default)]
pub struct Takeoff {
    pub data: Data,
    stack: Stack<Step>,
    /// Naik setiap ada perubahan data.
    pub revision: u64,
}

impl Takeoff {
    pub fn new(mut data: Data) -> Self {
        let largest = data
            .items
            .iter()
            .map(|i| i.id)
            .chain(data.measures.iter().map(|m| m.id))
            .chain(data.groups.iter().map(|g| g.id))
            .chain(data.dimensions.iter().map(|d| d.id))
            .max()
            .unwrap_or(0);
        data.next_id = data.next_id.max(largest + 1);
        Self {
            data,
            ..Self::default()
        }
    }

    fn id(&mut self) -> u64 {
        let id = self.data.next_id;
        self.data.next_id += 1;
        id
    }

    pub fn item(&self, id: u64) -> Option<&Item> {
        self.data.items.iter().find(|i| i.id == id)
    }

    pub fn active(&self) -> Option<&Item> {
        self.data.active_item.and_then(|id| self.item(id))
    }

    pub fn set_active(&mut self, id: u64) {
        if self.item(id).is_some() {
            self.data.active_item = Some(id);
        }
    }

    pub fn add_item(&mut self, kind: Kind) -> u64 {
        let number = self.data.items.iter().filter(|i| i.kind == kind).count() + 1;
        let item = Item {
            id: self.id(),
            kind,
            name: format!("{} {number}", kind.label()),
            color: PALETTE[self.data.items.len() % PALETTE.len()].into(),
            height: None,
            thickness: None,
            waste: Some(0.0),
            multiplier: Some(1.0),
            group_id: self.active().and_then(|i| i.group_id),
            hidden: false,
            locked: false,
            extra: Map::new(),
        };
        let id = item.id;
        self.data.active_item = Some(id);
        self.push(Step::AddItem(item));
        id
    }

    /// Item aktif bertipe `kind`; kalau tidak ada, yang terakhir bertipe itu; kalau tidak, baru.
    pub fn ensure_item(&mut self, kind: Kind) -> u64 {
        if let Some(item) = self.active().filter(|i| i.kind == kind) {
            return item.id;
        }
        match self.data.items.iter().rev().find(|i| i.kind == kind) {
            Some(item) => {
                let id = item.id;
                self.data.active_item = Some(id);
                id
            }
            None => self.add_item(kind),
        }
    }

    /// Ubah sifat item (satu langkah urungkan).
    pub fn update_item(&mut self, id: u64, change: impl FnOnce(&mut Item)) {
        let Some(before) = self.item(id).cloned() else {
            return;
        };
        let mut after = before.clone();
        change(&mut after);
        if after != before {
            self.push(Step::EditItem { before, after });
        }
    }

    /// Pilihan "terapkan ke semua halaman"; ikut tersimpan tetapi bukan langkah urungkan.
    pub fn set_apply_all(&mut self, all: bool) {
        if self.data.apply_all != all {
            self.data.apply_all = all;
            self.revision += 1;
        }
    }

    pub fn remove_item(&mut self, id: u64) {
        let Some(index) = self.data.items.iter().position(|i| i.id == id) else {
            return;
        };
        let item = self.data.items[index].clone();
        let measures = self
            .data
            .measures
            .iter()
            .filter(|m| m.item_id == id)
            .cloned()
            .collect();
        self.push(Step::RemoveItem {
            item,
            index,
            measures,
        });
    }

    /// `None` bila titik kurang atau item tidak ada.
    pub fn add_measure(
        &mut self,
        item_id: u64,
        page: usize,
        pts: Vec<Point>,
        deduct: bool,
    ) -> Option<u64> {
        let kind = self.item(item_id)?.kind;
        if pts.len() < kind.min_points() {
            return None;
        }
        let id = self.id();
        self.push(Step::AddMeasure(Measure {
            id,
            item_id,
            page,
            pts,
            deduct,
            height: None,
            depth: None,
            extra: Map::new(),
        }));
        Some(id)
    }

    fn locked(&self, measure: &Measure) -> bool {
        self.item(measure.item_id).is_some_and(|i| i.locked)
    }

    pub fn remove_measure(&mut self, id: u64) -> bool {
        let Some(index) = self.data.measures.iter().position(|m| m.id == id) else {
            return false;
        };
        let measure = self.data.measures[index].clone();
        if self.locked(&measure) {
            return false;
        }
        self.push(Step::RemoveMeasure(measure, index));
        true
    }

    /// Pindahkan satu titik (satu langkah urungkan).
    pub fn move_point(&mut self, id: u64, index: usize, to: Point) -> bool {
        let Some(before) = self.data.measures.iter().find(|m| m.id == id).cloned() else {
            return false;
        };
        if self.locked(&before) || before.pts.get(index).is_none_or(|&p| p == to) {
            return false;
        }
        let mut after = before.clone();
        after.pts[index] = to;
        self.push(Step::EditMeasure { before, after });
        true
    }

    /// Hanya garis dan luas yang jumlah titiknya boleh berubah.
    fn polyline(&self, measure: &Measure) -> bool {
        self.item(measure.item_id)
            .is_some_and(|i| matches!(i.kind, Kind::Linear | Kind::Area))
    }

    /// Sisipkan titik di urutan `index` (0 sampai jumlah titik; satu langkah urungkan).
    pub fn insert_point(&mut self, id: u64, index: usize, at: Point) -> bool {
        let Some(before) = self.data.measures.iter().find(|m| m.id == id).cloned() else {
            return false;
        };
        if self.locked(&before) || !self.polyline(&before) || index > before.pts.len() {
            return false;
        }
        let mut after = before.clone();
        after.pts.insert(index, at);
        self.push(Step::EditMeasure { before, after });
        true
    }

    /// Hapus satu titik; jumlah titik tidak boleh di bawah syarat jenisnya.
    pub fn remove_point(&mut self, id: u64, index: usize) -> bool {
        let Some(before) = self.data.measures.iter().find(|m| m.id == id).cloned() else {
            return false;
        };
        let least = self
            .item(before.item_id)
            .map_or(usize::MAX, |i| i.kind.min_points());
        if self.locked(&before)
            || !self.polyline(&before)
            || index >= before.pts.len()
            || before.pts.len() <= least
        {
            return false;
        }
        let mut after = before.clone();
        after.pts.remove(index);
        self.push(Step::EditMeasure { before, after });
        true
    }

    /// Ada titik Hitung (item mana pun) di halaman itu dalam jarak `radius` dari `p`.
    pub fn counted_near(&self, page: usize, p: Point, radius: f64) -> bool {
        self.data.measures.iter().any(|m| {
            m.page == page
                && self.item(m.item_id).is_some_and(|i| i.kind == Kind::Count)
                && m.pts.iter().any(|&q| distance(p, q) <= radius)
        })
    }

    pub fn scale_of(&self, page: usize) -> Option<f64> {
        self.data.scales.get(&page.to_string()).copied()
    }

    /// Skala di titik `p`: region terkecil yang memuatnya, kalau tidak skala halaman.
    pub fn scale_at(&self, page: usize, p: Option<Point>) -> Option<f64> {
        let region = p.and_then(|p| {
            let regions = self.data.extra.get("regions")?.as_array()?;
            regions
                .iter()
                .filter_map(|r| {
                    let scale = r["scale"].as_f64().filter(|&s| s > 0.0)?;
                    if r["page"].as_u64()? != page as u64 {
                        return None;
                    }
                    let corner =
                        |i: usize| Some([r["pts"][i][0].as_f64()?, r["pts"][i][1].as_f64()?]);
                    let (a, b) = (corner(0)?, corner(1)?);
                    let inside = (0..2).all(|k| p[k] >= a[k].min(b[k]) && p[k] <= a[k].max(b[k]));
                    let area = (a[0] - b[0]).abs() * (a[1] - b[1]).abs();
                    inside.then_some((area, scale))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, scale)| scale)
        });
        region.or_else(|| self.scale_of(page))
    }

    /// Atur skala halaman; mengikuti pilihan "terapkan ke semua halaman".
    pub fn set_scale(&mut self, page: usize, m_per_pt: f64, page_count: usize) {
        if !(m_per_pt.is_finite() && m_per_pt > 0.0) {
            return;
        }
        let before = self.data.scales.clone();
        let mut after = before.clone();
        if self.data.apply_all {
            after.extend((0..page_count).map(|p| (p.to_string(), m_per_pt)));
        } else {
            after.insert(page.to_string(), m_per_pt);
        }
        if after != before {
            self.push(Step::Scales { before, after });
        }
    }

    /// `false` bila jumlah titik tidak sesuai jenisnya.
    pub fn add_dimension(&mut self, page: usize, pts: Vec<Point>, kind: DimKind) -> bool {
        if pts.len() != kind.points() {
            return false;
        }
        let id = self.id();
        self.push(Step::AddDimension(Dimension {
            id,
            page,
            pts,
            kind: (kind != DimKind::Distance).then_some(kind),
            extra: Map::new(),
        }));
        true
    }

    pub fn remove_dimension(&mut self, id: u64) -> bool {
        let Some(index) = self.data.dimensions.iter().position(|d| d.id == id) else {
            return false;
        };
        let dimension = self.data.dimensions[index].clone();
        self.push(Step::RemoveDimension(dimension, index));
        true
    }

    /// Panjang dalam meter, atau derajat untuk sudut. `None` bila halaman belum diskala.
    pub fn dimension_value(&self, d: &Dimension) -> Option<f64> {
        if d.pts.len() < d.kind().points() {
            return None;
        }
        if d.kind() == DimKind::Angle {
            return angle_at(d.pts[0], d.pts[1], d.pts[2]);
        }
        let scale = self.scale_at(d.page, d.pts.first().copied())?;
        Some(polyline_length(&d.pts) * scale)
    }

    /// Jarak datar nyata (m) antara dua titik halaman, bila skala halaman diketahui.
    pub fn run_between(&self, page: usize, a: Point, b: Point) -> Option<f64> {
        Some(polyline_length(&[a, b]) * self.scale_at(page, Some(a))?)
    }

    /// Jarak yang diberi elevasi kedua ujungnya: dibaca sebagai kemiringan di gambar.
    /// Disimpan sebagai jarak biasa dengan `z` di bagian tambahan, jadi aplikasi lama tetap
    /// membacanya sebagai jarak.
    pub fn add_slope(&mut self, page: usize, a: Point, b: Point, z: [f64; 2]) -> bool {
        let id = self.id();
        let mut extra = Map::new();
        extra.insert("z".into(), serde_json::json!(z));
        self.push(Step::AddDimension(Dimension {
            id,
            page,
            pts: vec![a, b],
            kind: None,
            extra,
        }));
        true
    }

    pub fn dimension_text(&self, d: &Dimension) -> String {
        let value = self.dimension_value(d);
        if d.kind() == DimKind::Distance
            && let (Some(run), Some(z)) = (
                value,
                d.extra
                    .get("z")
                    .and_then(|v| serde_json::from_value::<[f64; 2]>(v.clone()).ok()),
            )
        {
            let s = crate::slope::slope(run, z[1] - z[0]);
            return format!(
                "{}% · {}°",
                format_number(s.percent, 1),
                format_number(s.degrees, 1)
            );
        }
        match (d.kind(), value) {
            (DimKind::Angle, Some(v)) => format!("{}°", format_number(v, 1)),
            (DimKind::Angle, None) => String::new(),
            (_, None) => "tanpa skala".into(),
            (kind, Some(v)) => {
                let prefix = match kind {
                    DimKind::Radius => "R ",
                    DimKind::Diameter => "Ø ",
                    _ => "",
                };
                format!("{prefix}{}", format_quantity(v, Unit::Metre))
            }
        }
    }

    pub fn dimensions_shown(&self) -> bool {
        self.data.extra.get("showDims").and_then(Value::as_bool) != Some(false)
    }

    /// Ikut tersimpan, tetapi bukan langkah urungkan.
    pub fn show_dimensions(&mut self, shown: bool) {
        if shown != self.dimensions_shown() {
            self.data
                .extra
                .insert("showDims".into(), Value::Bool(shown));
            self.revision += 1;
        }
    }

    /// Nilai satu pengukuran (m, m², buah). `None` bila butuh skala yang belum ada.
    pub fn quantity(&self, m: &Measure) -> Option<f64> {
        let kind = self.item(m.item_id)?.kind;
        if kind == Kind::Count {
            return Some(m.pts.len() as f64);
        }
        if m.pts.len() < kind.min_points() {
            return None;
        }
        let s = self.scale_at(m.page, m.pts.first().copied())?;
        Some(match kind {
            Kind::Circle => PI * distance(m.pts[0], m.pts[1]).powi(2) * s * s,
            Kind::Arc => arc_length(m.pts[0], m.pts[1], m.pts[2]) * s,
            Kind::Area => polygon_area(&m.pts) * s * s,
            _ => polyline_length(&m.pts) * s,
        })
    }

    pub fn totals(&self, item_id: u64) -> Totals {
        self.totals_where(item_id, |_| true)
    }

    /// Total sebagian pengukuran item, mis. satu halaman atau satu lokasi.
    pub fn totals_where(&self, item_id: u64, keep: impl Fn(&Measure) -> bool) -> Totals {
        let mut t = Totals::default();
        let Some(item) = self.item(item_id) else {
            return t;
        };
        let multiplier = match positive(item.multiplier) {
            0.0 => 1.0,
            m => m,
        };
        let (item_height, item_depth) = (positive(item.height), positive(item.thickness));
        let (mut wall, mut own_height) = (0.0, false);
        let (mut volume, mut own_depth) = (0.0, false);
        let measures = self.data.measures.iter();
        for m in measures.filter(|m| m.item_id == item_id && keep(m)) {
            t.count += 1;
            let Some(q) = self.quantity(m) else {
                t.unscaled += 1;
                continue;
            };
            let slope = if item.kind == Kind::Count {
                1.0
            } else {
                item.pitch_factor()
            };
            let q = q * multiplier * slope;
            let signed = if m.deduct { -q } else { q };
            if item.kind == Kind::Circle {
                let s = self.scale_at(m.page, m.pts.first().copied()).unwrap_or(0.0);
                let around = TAU * distance(m.pts[0], m.pts[1]) * s * multiplier;
                *t.perimeter.get_or_insert(0.0) += if m.deduct { -around } else { around };
            }
            if m.deduct {
                t.deduct += q;
            } else {
                t.gross += q;
            }
            if item.kind.is_line() {
                let own = positive(m.height);
                own_height |= own > 0.0;
                wall += signed * if own > 0.0 { own } else { item_height };
            }
            if item.kind.is_area() {
                let own = positive(m.depth);
                own_depth |= own > 0.0;
                volume += signed * if own > 0.0 { own } else { item_depth };
            }
        }
        t.value = t.gross - t.deduct;

        // Kuantitas akhir: volume, kalau tidak luas dinding, kalau tidak nilai dasar.
        t.amount = t.value;
        t.unit = Some(item.kind.unit());
        if item.kind == Kind::Count
            && let Some((unit_volume, surface)) = item.per_unit()
        {
            t.wall_area = Some(t.value * surface);
            t.volume = Some(t.value * unit_volume);
            if item.extra.get("unitBasis").and_then(Value::as_str) == Some("volume") {
                t.amount = t.value * unit_volume;
                t.unit = Some(Unit::Cubic);
            }
        } else {
            if item.kind.is_line() && (item_height > 0.0 || own_height) {
                let wall = if own_height {
                    wall
                } else {
                    t.value * item_height
                };
                t.wall_area = Some(wall);
                if item_depth > 0.0 {
                    t.volume = Some(wall * item_depth);
                }
            } else if item.kind.is_area() && (item_depth > 0.0 || own_depth) {
                t.volume = Some(if own_depth {
                    volume
                } else {
                    t.value * item_depth
                });
            }
            if let Some(v) = t.volume {
                (t.amount, t.unit) = (v, Some(Unit::Cubic));
            } else if let Some(w) = t.wall_area {
                (t.amount, t.unit) = (w, Some(Unit::Square));
            }
        }
        t.order = t.amount * (1.0 + positive(item.waste) / 100.0);
        t
    }

    fn regroup(&mut self, change: impl FnOnce(&mut Vec<Group>, &mut Vec<Item>)) {
        let before = (self.data.groups.clone(), self.data.items.clone());
        let mut after = before.clone();
        change(&mut after.0, &mut after.1);
        if after != before {
            self.push(Step::Groups { before, after });
        }
    }

    /// Nama kosong menjadi "Kelompok n".
    pub fn add_group(&mut self, name: &str) -> u64 {
        let id = self.id();
        let name = match name.trim() {
            "" => format!("Kelompok {}", self.data.groups.len() + 1),
            name => name.to_owned(),
        };
        self.regroup(|groups, _| {
            groups.push(Group {
                id,
                name,
                extra: Map::new(),
            });
        });
        id
    }

    pub fn rename_group(&mut self, id: u64, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.regroup(|groups, _| {
            if let Some(group) = groups.iter_mut().find(|g| g.id == id) {
                name.clone_into(&mut group.name);
            }
        });
    }

    /// Item di dalamnya tidak ikut terhapus; menjadi tanpa kelompok.
    pub fn remove_group(&mut self, id: u64) {
        self.regroup(|groups, items| {
            groups.retain(|g| g.id != id);
            for item in items.iter_mut().filter(|i| i.group_id == Some(id)) {
                item.group_id = None;
            }
        });
    }

    /// Lokasi pengukuran mengalahkan lokasi item; kosong bila tidak diisi.
    pub fn location_of<'a>(&'a self, m: &'a Measure) -> &'a str {
        fn text(extra: &Map<String, Value>) -> Option<&str> {
            let text = extra.get("location").and_then(Value::as_str)?.trim();
            (!text.is_empty()).then_some(text)
        }
        text(&m.extra)
            .or_else(|| self.item(m.item_id).and_then(|i| text(&i.extra)))
            .unwrap_or("")
    }

    /// Jumlah titik Hitung yang berlebih: berjarak paling jauh 3 pt dari titik lain.
    pub fn duplicate_points(&self, item_id: u64) -> usize {
        const TOLERANCE: f64 = 3.0;
        let mut seen: BTreeMap<(usize, i64, i64), Vec<Point>> = BTreeMap::new();
        let mut extra = 0;
        let measures = self.data.measures.iter();
        for m in measures.filter(|m| m.item_id == item_id) {
            for &p in &m.pts {
                let cell = |v: f64| (v / TOLERANCE).floor() as i64;
                let (x, y) = (cell(p[0]), cell(p[1]));
                let hit = (x - 1..=x + 1).any(|a| {
                    (y - 1..=y + 1).any(|b| {
                        seen.get(&(m.page, a, b))
                            .is_some_and(|l| l.iter().any(|&q| distance(p, q) <= TOLERANCE))
                    })
                });
                if hit {
                    extra += 1;
                } else {
                    seen.entry((m.page, x, y)).or_default().push(p);
                }
            }
        }
        extra
    }

    /// Satu penanda hitung per titik (satu langkah urungkan). Hasil: jumlah yang ditambahkan.
    pub fn add_points(&mut self, item_id: u64, page: usize, points: Vec<Point>) -> usize {
        let Some(item) = self.item(item_id) else {
            return 0;
        };
        if item.kind != Kind::Count {
            return 0;
        }
        let list: Vec<Measure> = points
            .into_iter()
            .map(|p| Measure {
                id: self.id(),
                item_id,
                page,
                pts: vec![p],
                deduct: false,
                height: None,
                depth: None,
                extra: Map::new(),
            })
            .collect();
        let count = list.len();
        if count > 0 {
            self.push(Step::AddMeasures(list));
        }
        count
    }

    /// Pecah item menjadi satu item per tag (ukuran tanpa tag dan pengurang tetap di item asal;
    /// sifat item disalin). Satu langkah urungkan. Hasil: jumlah item baru.
    pub fn split_by_tag(&mut self, item_id: u64) -> usize {
        let Some(source) = self.item(item_id).cloned() else {
            return 0;
        };
        let mut groups: std::collections::BTreeMap<String, Vec<Measure>> = Default::default();
        for m in self
            .data
            .measures
            .iter()
            .filter(|m| m.item_id == item_id && !m.deduct)
        {
            if let Some(tag) = m
                .extra
                .get("tag")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                groups.entry(tag.to_owned()).or_default().push(m.clone());
            }
        }
        if groups.is_empty() {
            return 0;
        }
        let (mut items, mut before, mut after) = (Vec::new(), Vec::new(), Vec::new());
        let mut tags: Vec<String> = groups.keys().cloned().collect();
        tags.sort_by(|a, b| crate::tags::natural(a, b));
        for (k, tag) in tags.iter().enumerate() {
            let id = self.id();
            let mut item = source.clone();
            item.id = id;
            item.name = tag.clone();
            item.color = PALETTE[(self.data.items.len() + k) % PALETTE.len()].into();
            items.push(item);
            for m in &groups[tag] {
                before.push(m.clone());
                let mut moved = m.clone();
                moved.item_id = id;
                after.push(moved);
            }
        }
        let count = items.len();
        self.push(Step::Split {
            items,
            before,
            after,
        });
        count
    }

    /// Skala beberapa halaman sekaligus (satu langkah urungkan).
    pub fn set_scales(&mut self, list: &[(usize, f64)]) {
        let before = self.data.scales.clone();
        let mut after = before.clone();
        for &(page, m_per_pt) in list {
            if m_per_pt.is_finite() && m_per_pt > 0.0 {
                after.insert(page.to_string(), m_per_pt);
            }
        }
        if after != before {
            self.push(Step::Scales { before, after });
        }
    }

    /// Salin semua ukuran halaman `from` ke halaman `targets` (satu langkah urungkan).
    /// Item terkunci dilewati. Mengembalikan jumlah salinan.
    pub fn copy_to_pages(&mut self, from: usize, targets: &[usize]) -> usize {
        let source: Vec<Measure> = self
            .data
            .measures
            .iter()
            .filter(|m| m.page == from && !self.locked(m))
            .cloned()
            .collect();
        let mut copies = Vec::new();
        for &page in targets.iter().filter(|&&p| p != from) {
            for m in &source {
                let mut copy = m.clone();
                copy.id = self.id();
                copy.page = page;
                copies.push(copy);
            }
        }
        let count = copies.len();
        if count > 0 {
            self.push(Step::AddMeasures(copies));
        }
        count
    }

    /// Ubah tinggi, kedalaman, atau keterangan satu ukuran (satu langkah urungkan).
    pub fn edit_measure(&mut self, id: u64, change: impl FnOnce(&mut Measure)) -> bool {
        let Some(before) = self.data.measures.iter().find(|m| m.id == id).cloned() else {
            return false;
        };
        if self.locked(&before) {
            return false;
        }
        let mut after = before.clone();
        change(&mut after);
        if after == before {
            return false;
        }
        self.push(Step::EditMeasure { before, after });
        true
    }

    pub fn move_dimension_point(&mut self, id: u64, index: usize, to: Point) -> bool {
        let Some(before) = self.data.dimensions.iter().find(|d| d.id == id).cloned() else {
            return false;
        };
        if before.pts.get(index).is_none_or(|&p| p == to) {
            return false;
        }
        let mut after = before.clone();
        after.pts[index] = to;
        self.push(Step::EditDimension { before, after });
        true
    }

    /// Region berskala sendiri: (id, halaman, sudut, nama, skala).
    pub fn regions(&self) -> Vec<(u64, usize, [Point; 2], String, f64)> {
        let list = self.data.extra.get("regions").and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .filter_map(|r| {
                let corner = |i: usize| Some([r["pts"][i][0].as_f64()?, r["pts"][i][1].as_f64()?]);
                Some((
                    r["id"].as_u64()?,
                    r["page"].as_u64()? as usize,
                    [corner(0)?, corner(1)?],
                    r["name"].as_str().unwrap_or("").to_owned(),
                    r["scale"].as_f64().filter(|&s| s > 0.0)?,
                ))
            })
            .collect()
    }

    fn change_regions(&mut self, change: impl FnOnce(&mut Vec<Value>)) {
        let before = self.data.extra.get("regions").cloned();
        let mut list = before
            .as_ref()
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        change(&mut list);
        let after = Some(Value::Array(list));
        if after != before {
            self.push(Step::Regions { before, after });
        }
    }

    /// `false` bila kotaknya kosong atau skalanya tidak sah.
    pub fn add_region(&mut self, page: usize, pts: [Point; 2], name: &str, scale: f64) -> bool {
        let empty = (pts[0][0] - pts[1][0]).abs() < 1.0 || (pts[0][1] - pts[1][1]).abs() < 1.0;
        if empty || !(scale.is_finite() && scale > 0.0) {
            return false;
        }
        let id = self.id();
        let name = name.trim().to_owned();
        self.change_regions(|list| {
            list.push(serde_json::json!({
                "id": id, "page": page, "pts": pts, "name": name, "scale": scale,
            }));
        });
        true
    }

    pub fn remove_region(&mut self, id: u64) {
        self.change_regions(|list| list.retain(|r| r["id"].as_u64() != Some(id)));
    }

    /// Letak legenda takeoff di halaman ini.
    pub fn legend_at(&self, page: usize) -> Option<Point> {
        let list = self.data.extra.get("legends")?.as_array()?;
        let legend = list
            .iter()
            .find(|l| l["page"].as_u64() == Some(page as u64))?;
        Some([legend["pts"][0][0].as_f64()?, legend["pts"][0][1].as_f64()?])
    }

    /// Pasang, pindahkan, atau (`None`) hapus legenda. Tampilan saja, bukan langkah urungkan.
    pub fn set_legend(&mut self, page: usize, at: Option<Point>) {
        if self.legend_at(page) == at {
            return;
        }
        let id = self.id();
        let list = self
            .data
            .extra
            .entry("legends")
            .or_insert_with(|| Value::Array(Vec::new()));
        if !list.is_array() {
            *list = Value::Array(Vec::new());
        }
        if let Value::Array(list) = list {
            list.retain(|l| l["page"].as_u64() != Some(page as u64));
            if let Some(at) = at {
                list.push(serde_json::json!({ "id": id, "page": page, "pts": [at] }));
            }
        }
        self.revision += 1;
    }

    /// PPN dan pembulatan RAB; ikut tersimpan, bukan langkah urungkan.
    pub fn set_rab(&mut self, ppn: f64, step: f64) {
        let value = serde_json::json!({ "ppnPct": ppn, "roundStep": step });
        if self.data.extra.get("rab") != Some(&value) {
            self.data.extra.insert("rab".into(), value);
            self.revision += 1;
        }
    }

    pub fn labels_shown(&self) -> bool {
        self.data.extra.get("showLabels").and_then(Value::as_bool) != Some(false)
    }

    pub fn show_labels(&mut self, shown: bool) {
        if shown != self.labels_shown() {
            self.data
                .extra
                .insert("showLabels".into(), Value::Bool(shown));
            self.revision += 1;
        }
    }

    pub fn deduct_shown(&self) -> bool {
        self.data.extra.get("showDeduct").and_then(Value::as_bool) != Some(false)
    }

    /// Ikut tersimpan, tetapi bukan langkah urungkan.
    pub fn show_deduct(&mut self, shown: bool) {
        if shown != self.deduct_shown() {
            self.data
                .extra
                .insert("showDeduct".into(), Value::Bool(shown));
            self.revision += 1;
        }
    }

    fn apply(&mut self, step: &Step, forward: bool) {
        let data = &mut self.data;
        match (step, forward) {
            (Step::AddMeasure(m), true) => data.measures.push(m.clone()),
            (Step::AddMeasure(m), false) => data.measures.retain(|x| x.id != m.id),
            (Step::RemoveMeasure(m, _), true) => data.measures.retain(|x| x.id != m.id),
            (Step::RemoveMeasure(m, at), false) => {
                data.measures
                    .insert((*at).min(data.measures.len()), m.clone());
            }
            (Step::EditMeasure { before, after }, _) => {
                let wanted = if forward { after } else { before };
                if let Some(m) = data.measures.iter_mut().find(|m| m.id == wanted.id) {
                    *m = wanted.clone();
                }
            }
            (Step::AddItem(item), true) => {
                data.items.push(item.clone());
                data.active_item = Some(item.id);
            }
            (Step::AddItem(item), false) => data.items.retain(|i| i.id != item.id),
            (Step::EditItem { before, after }, _) => {
                let wanted = if forward { after } else { before };
                if let Some(i) = data.items.iter_mut().find(|i| i.id == wanted.id) {
                    *i = wanted.clone();
                }
            }
            (Step::RemoveItem { item, .. }, true) => {
                data.items.retain(|i| i.id != item.id);
                data.measures.retain(|m| m.item_id != item.id);
            }
            (
                Step::RemoveItem {
                    item,
                    index,
                    measures,
                },
                false,
            ) => {
                data.items
                    .insert((*index).min(data.items.len()), item.clone());
                data.measures.extend(measures.iter().cloned());
                data.active_item = Some(item.id);
            }
            (Step::AddDimension(d), true) => data.dimensions.push(d.clone()),
            (Step::AddDimension(d), false) => data.dimensions.retain(|x| x.id != d.id),
            (Step::RemoveDimension(d, _), true) => data.dimensions.retain(|x| x.id != d.id),
            (Step::RemoveDimension(d, at), false) => {
                data.dimensions
                    .insert((*at).min(data.dimensions.len()), d.clone());
            }
            (
                Step::Split {
                    items,
                    before,
                    after,
                },
                _,
            ) => {
                if forward {
                    data.items.extend(items.iter().cloned());
                } else {
                    data.items.retain(|i| !items.iter().any(|n| n.id == i.id));
                }
                let wanted = if forward { after } else { before };
                for m in wanted {
                    if let Some(slot) = data.measures.iter_mut().find(|x| x.id == m.id) {
                        *slot = m.clone();
                    }
                }
            }
            (Step::AddMeasures(list), true) => data.measures.extend(list.iter().cloned()),
            (Step::AddMeasures(list), false) => {
                data.measures.retain(|x| !list.iter().any(|m| m.id == x.id));
            }
            (Step::EditDimension { before, after }, _) => {
                let wanted = if forward { after } else { before };
                if let Some(d) = data.dimensions.iter_mut().find(|d| d.id == wanted.id) {
                    *d = wanted.clone();
                }
            }
            (Step::Regions { before, after }, _) => {
                match if forward { after } else { before } {
                    Some(value) => data.extra.insert("regions".into(), value.clone()),
                    None => data.extra.remove("regions"),
                };
            }
            (Step::Groups { before, after }, _) => {
                let (groups, items) = if forward { after } else { before };
                data.groups.clone_from(groups);
                data.items.clone_from(items);
            }
            (Step::Scales { before, after }, _) => {
                data.scales = if forward { after } else { before }.clone();
            }
        }
        if data
            .active_item
            .is_some_and(|id| !data.items.iter().any(|i| i.id == id))
        {
            data.active_item = data.items.last().map(|i| i.id);
        }
        self.revision += 1;
    }

    fn push(&mut self, step: Step) {
        self.apply(&step, true);
        self.stack.push(step);
    }

    /// Urungkan; mengembalikan nama langkah.
    pub fn undo(&mut self) -> Option<&'static str> {
        self.replay(false)
    }

    pub fn redo(&mut self) -> Option<&'static str> {
        self.replay(true)
    }

    fn replay(&mut self, forward: bool) -> Option<&'static str> {
        // Tumpukan dipinjam terpisah agar langkahnya bisa diterapkan ke data.
        let mut stack = std::mem::take(&mut self.stack);
        let label = stack.step(forward, |step| {
            self.apply(step, forward);
            step.label()
        });
        self.stack = stack;
        label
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
}

fn positive(v: Option<f64>) -> f64 {
    v.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0)
}

pub fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn polyline_length(pts: &[Point]) -> f64 {
    pts.windows(2).map(|w| distance(w[0], w[1])).sum()
}

/// Luas poligon (shoelace), selalu positif.
pub fn polygon_area(pts: &[Point]) -> f64 {
    let twice: f64 = (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    twice.abs() / 2.0
}

/// Busur a-b-c: pusat, jari-jari, sudut awal, dan sapuan bertanda. `None` bila segaris.
fn arc(a: Point, b: Point, c: Point) -> Option<(Point, f64, f64, f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-9 {
        return None;
    }
    let square = |p: Point| p[0] * p[0] + p[1] * p[1];
    let (a2, b2, c2) = (square(a), square(b), square(c));
    let cx = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let cy = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let radius = (a[0] - cx).hypot(a[1] - cy);
    let counter = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 0.0;
    let from = (a[1] - cy).atan2(a[0] - cx);
    let to = (c[1] - cy).atan2(c[0] - cx);
    let sweep = if counter {
        (to - from).rem_euclid(TAU)
    } else {
        -(from - to).rem_euclid(TAU)
    };
    Some(([cx, cy], radius, from, sweep))
}

/// Panjang busur a-b-c; bila segaris, panjang lintasannya.
pub fn arc_length(a: Point, b: Point, c: Point) -> f64 {
    match arc(a, b, c) {
        Some((_, radius, _, sweep)) => radius * sweep.abs(),
        None => polyline_length(&[a, b, c]),
    }
}

/// Titik-titik sepanjang busur untuk digambar.
pub fn arc_points(a: Point, b: Point, c: Point) -> Vec<Point> {
    let Some((center, radius, from, sweep)) = arc(a, b, c) else {
        return vec![a, b, c];
    };
    let steps = ((sweep.abs() / (PI / 48.0)).ceil() as usize).max(2);
    (0..=steps)
        .map(|i| {
            let angle = from + sweep * i as f64 / steps as f64;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        })
        .collect()
}

/// Sudut di `v` antara arah ke `a` dan ke `b`, derajat 0 sampai 180.
pub fn angle_at(a: Point, v: Point, b: Point) -> Option<f64> {
    let (u, w) = ([a[0] - v[0], a[1] - v[1]], [b[0] - v[0], b[1] - v[1]]);
    let (lu, lw) = (u[0].hypot(u[1]), w[0].hypot(w[1]));
    if lu == 0.0 || lw == 0.0 {
        return None;
    }
    let cos = (u[0] * w[0] + u[1] * w[1]) / (lu * lw);
    Some(cos.clamp(-1.0, 1.0).acos().to_degrees())
}

/// Kunci ke arah mendatar atau tegak terhadap titik sebelumnya.
pub fn ortho(previous: Point, p: Point) -> Point {
    if (p[0] - previous[0]).abs() >= (p[1] - previous[1]).abs() {
        [p[0], previous[1]]
    } else {
        [previous[0], p[1]]
    }
}

/// Kunci ke kelipatan 45 derajat bila arahnya sudah dalam 5 derajat.
pub fn polar(previous: Point, p: Point) -> Point {
    let (dx, dy) = (p[0] - previous[0], p[1] - previous[1]);
    let length = dx.hypot(dy);
    let angle = dy.atan2(dx);
    let step = PI / 4.0;
    let nearest = (angle / step).round() * step;
    if length == 0.0 || (angle - nearest).abs() > 5f64.to_radians() {
        return p;
    }
    [
        previous[0] + length * nearest.cos(),
        previous[1] + length * nearest.sin(),
    ]
}

/// Jarak nyata ("5 m", "250cm", "12,5 ft", "3") dalam meter.
pub fn parse_length(text: &str) -> Result<f64, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let factor = match unit.trim().to_lowercase().as_str() {
        "" | "m" => 1.0,
        "mm" => 0.001,
        "cm" => 0.01,
        "in" => 0.0254,
        "ft" => 0.3048,
        other => {
            return Err(format!(
                "Satuan \"{other}\" tidak dikenal (mm, cm, m, in, ft)"
            ));
        }
    };
    let value: f64 = number
        .replace(',', ".")
        .parse()
        .map_err(|_| "Format tidak dikenal. Contoh: 5 m, 250 cm, 12 ft")?;
    if value > 0.0 {
        Ok(value * factor)
    } else {
        Err("Nilai harus lebih dari 0".into())
    }
}

/// Skala cetak "1:100" atau "100" menjadi meter per satuan PDF.
pub fn parse_ratio(text: &str) -> Result<f64, String> {
    let text = text.trim();
    let number = match text.split_once(':') {
        Some((one, n)) if one.trim() == "1" => n,
        Some(_) => return Err("Tulis seperti 1:100".into()),
        None => text,
    };
    match number.trim().replace(',', ".").parse::<f64>() {
        Ok(n) if n.is_finite() && n > 0.0 => Ok(n * M_PER_PAPER_PT),
        _ => Err("Tulis seperti 1:100".into()),
    }
}

/// Skala cetak setara, dibulatkan ke skala lazim bila selisihnya paling banyak 3%.
pub fn ratio_of(m_per_pt: f64) -> Option<u32> {
    const COMMON: [u32; 24] = [
        1, 2, 5, 10, 20, 25, 50, 75, 100, 125, 150, 200, 250, 300, 400, 500, 750, 1000, 1250, 1500,
        2000, 2500, 5000, 10000,
    ];
    let n = m_per_pt / M_PER_PAPER_PT;
    if !(0.5..=100_000.0).contains(&n) {
        return None;
    }
    let near = COMMON
        .iter()
        .find(|&&c| (n - c as f64).abs() / c as f64 <= 0.03);
    Some(near.copied().unwrap_or(n.round() as u32))
}

/// Angka gaya Indonesia: titik ribuan, koma desimal, paling banyak `digits` desimal.
pub fn format_number(value: f64, digits: u32) -> String {
    let factor = 10f64.powi(digits as i32);
    let scaled = value * factor;
    // Kebal galat desimal biner (1,005 tetap naik).
    let epsilon = 1e-9 * scaled.abs().max(1.0);
    let rounded = (scaled + epsilon.copysign(scaled)).round() / factor;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let text = format!("{:.*}", digits as usize, rounded.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    if rounded < 0.0 {
        out.push('-');
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    let fraction = fraction.trim_end_matches('0');
    if !fraction.is_empty() {
        out.push(',');
        out.push_str(fraction);
    }
    out
}

/// Cara angka ditampilkan. Data tetap metrik.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct NumberFormat {
    pub imperial: bool,
    pub decimals: u32,
    /// -1 ke bawah, 0 ke terdekat, 1 ke atas.
    pub rounding: i8,
}

impl Default for NumberFormat {
    fn default() -> Self {
        Self {
            imperial: false,
            decimals: 2,
            rounding: 0,
        }
    }
}

// Per utas agar tes yang berjalan bersamaan tidak saling memengaruhi; tampilan hanya di satu utas.
thread_local! {
    static NUMBER_FORMAT: Cell<NumberFormat> = Cell::new(NumberFormat::default());
}

pub fn set_number_format(format: NumberFormat) {
    NUMBER_FORMAT.set(format);
}

/// "12,35 m²"; buah tanpa desimal.
pub fn format_quantity(value: f64, unit: Unit) -> String {
    format_with(value, unit, NUMBER_FORMAT.get())
}

fn format_with(value: f64, unit: Unit, format: NumberFormat) -> String {
    if unit == Unit::Each {
        return format!("{} {}", format_number(value, 0), unit.label());
    }
    const FOOT: f64 = 0.3048;
    let (value, label) = match (format.imperial, unit) {
        (true, Unit::Metre) => (value / FOOT, "ft"),
        (true, Unit::Square) => (value / (FOOT * FOOT), "ft²"),
        (true, Unit::Cubic) => (value / (FOOT * FOOT * FOOT), "ft³"),
        _ => (value, unit.label()),
    };
    let factor = 10f64.powi(format.decimals as i32);
    let scaled = value * factor;
    let slack = 1e-9 * scaled.abs().max(1.0);
    let value = match format.rounding {
        1 => (scaled - slack).ceil() / factor,
        -1 => (scaled + slack).floor() / factor,
        _ => value,
    };
    format!("{} {label}", format_number(value, format.decimals))
}

#[cfg(test)]
mod tests {
    // Kasus dari `PDFKill/tests/model.test.js` dan `geometry.test.js`.
    use super::*;
    use serde_json::json;

    const S100: f64 = 100.0 * M_PER_PAPER_PT;

    #[test]
    fn split_by_tag_makes_one_item_per_tag_and_undoes() {
        let mut t = Takeoff::default();
        let item = t.add_item(Kind::Count);
        let ids: Vec<u64> = (0..3)
            .map(|i| t.add_measure(item, 0, vec![[i as f64, 0.]], false).unwrap())
            .collect();
        for (id, tag) in ids.iter().zip(["K2", "K10", "K2"]) {
            t.edit_measure(*id, |m| {
                m.extra.insert("tag".into(), json!(tag));
            });
        }
        assert_eq!(t.split_by_tag(item), 2);
        assert_eq!(t.data.items.len(), 3);
        let names: Vec<_> = t.data.items.iter().map(|i| i.name.clone()).collect();
        assert!(names.contains(&"K2".to_owned()) && names.contains(&"K10".to_owned()));
        let k2 = t.data.items.iter().find(|i| i.name == "K2").unwrap().id;
        assert_eq!(
            t.data.measures.iter().filter(|m| m.item_id == k2).count(),
            2
        );
        assert_eq!(
            t.split_by_tag(item),
            0,
            "tak ada ukuran bertag tersisa di item asal"
        );
        t.undo();
        assert_eq!(t.data.items.len(), 1);
        assert!(t.data.measures.iter().all(|m| m.item_id == item));
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    fn square(side: f64) -> Vec<Point> {
        vec![[0., 0.], [side, 0.], [side, side], [0., side]]
    }

    #[test]
    fn groups_duplicates_copy_and_number_format() {
        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        t.add_measure(c, 0, vec![[10., 10.]], false);
        t.add_measure(c, 0, vec![[11., 10.]], false);
        t.add_measure(c, 0, vec![[40., 40.]], false);
        assert_eq!(t.duplicate_points(c), 1);

        assert_eq!(t.copy_to_pages(0, &[0, 1, 2]), 6);
        assert_eq!(t.totals(c).value, 9.0);
        assert_eq!(t.totals_where(c, |m| m.page == 1).value, 3.0);
        t.undo();
        assert_eq!(t.totals(c).value, 3.0);

        let g = t.add_group("  ");
        assert_eq!(t.data.groups[0].name, "Kelompok 1");
        t.update_item(c, |i| i.group_id = Some(g));
        t.rename_group(g, "Pondasi");
        t.remove_group(g);
        assert_eq!(t.item(c).unwrap().group_id, None);
        t.undo();
        assert_eq!(t.item(c).unwrap().group_id, Some(g));
        assert_eq!(t.data.groups[0].name, "Pondasi");

        let up = NumberFormat {
            imperial: false,
            decimals: 1,
            rounding: 1,
        };
        assert_eq!(format_with(12.31, Unit::Metre, up), "12,4 m");
        assert_eq!(format_with(12.3, Unit::Metre, up), "12,3 m");
        let feet = NumberFormat {
            imperial: true,
            decimals: 2,
            rounding: 0,
        };
        assert_eq!(format_with(0.3048, Unit::Metre, feet), "1 ft");
    }

    #[test]
    fn regions_legend_and_measure_edits() {
        let mut t = Takeoff::default();
        let l = t.add_item(Kind::Linear);
        let m = t
            .add_measure(l, 0, vec![[10., 10.], [20., 10.]], false)
            .unwrap();
        assert!(t.add_region(0, [[0., 0.], [100., 100.]], "Detail", 2.0));
        assert!(!t.add_region(0, [[0., 0.], [0., 100.]], "", 2.0));
        assert_eq!(t.totals(l).value, 20.0);
        assert!(t.edit_measure(m, |m| m.height = Some(3.0)));
        assert_eq!(t.totals(l).wall_area, Some(60.0));
        t.remove_region(t.regions()[0].0);
        assert!(t.regions().is_empty());
        t.undo();
        assert_eq!(t.regions().len(), 1);

        t.set_legend(0, Some([5., 6.]));
        t.set_legend(0, Some([7., 8.]));
        assert_eq!(t.legend_at(0), Some([7., 8.]));
        t.set_legend(0, None);
        assert_eq!(t.legend_at(0), None);

        t.add_dimension(0, vec![[0., 0.], [1., 0.]], DimKind::Distance);
        let d = t.data.dimensions[0].id;
        assert!(t.move_dimension_point(d, 1, [4., 0.]));
        t.undo();
        assert_eq!(t.data.dimensions[0].pts[1], [1., 0.]);
    }

    #[test]
    fn count_needs_no_scale_and_missing_scale_is_not_zero() {
        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        t.add_measure(c, 0, vec![[1., 1.]], false);
        t.add_measure(c, 2, vec![[5., 5.]], false);
        assert_eq!(t.totals(c).value, 2.0);

        let l = t.add_item(Kind::Linear);
        t.add_measure(l, 0, vec![[0., 0.], [10., 0.]], false);
        assert_eq!((t.totals(l).value, t.totals(l).unscaled), (0.0, 1));
        assert!(t.quantity(&t.data.measures[2]).is_none());
        assert!(t.add_measure(l, 0, vec![[0., 0.]], false).is_none());
    }

    #[test]
    fn scale_height_depth_deduct_waste_multiplier() {
        let mut t = Takeoff::default();
        t.set_scale(0, S100, 3);
        let l = t.add_item(Kind::Linear);
        let a = t.add_item(Kind::Area);
        t.add_measure(l, 0, vec![[0., 0.], [200., 0.]], false);
        t.add_measure(a, 1, square(100.0), false);
        near(t.totals(l).value, 200.0 * S100);
        near(t.totals(a).value, 1e4 * S100 * S100);

        t.set_scale(0, 0.01, 3);
        let item = t.data.items.iter_mut().find(|i| i.id == l).unwrap();
        item.height = Some(3.0);
        item.waste = Some(10.0);
        item.multiplier = Some(2.0);
        let total = t.totals(l);
        near(total.wall_area.unwrap(), 2.0 * 3.0 * 2.0);
        assert_eq!(total.unit, Some(Unit::Square));
        near(total.order, 13.2);

        t.add_measure(a, 0, square(100.0), false);
        t.add_measure(a, 0, square(50.0), true);
        t.data
            .items
            .iter_mut()
            .find(|i| i.id == a)
            .unwrap()
            .thickness = Some(0.5);
        let total = t.totals(a);
        near(total.deduct, 0.25);
        near(total.value, 1.0 + 1.0 - 0.25);
        near(total.volume.unwrap(), 1.75 * 0.5);
        assert_eq!(total.unit, Some(Unit::Cubic));
    }

    #[test]
    fn apply_all_and_region_scale() {
        let mut t = Takeoff::default();
        t.set_scale(1, 0.02, 4);
        assert!((0..4).all(|p| t.scale_of(p) == Some(0.02)));
        let mut one = Takeoff::default();
        one.data.apply_all = false;
        one.set_scale(1, 0.02, 4);
        assert_eq!((one.scale_of(1), one.scale_of(0)), (Some(0.02), None));
        one.data.extra.insert(
            "regions".into(),
            json!([{ "page": 1, "scale": 0.5, "pts": [[0, 0], [10, 10]] }]),
        );
        assert_eq!(one.scale_at(1, Some([5., 5.])), Some(0.5));
        assert_eq!(one.scale_at(1, Some([20., 5.])), Some(0.02));
    }

    #[test]
    fn per_unit_count_and_arc_circle() {
        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        let item = &mut t.data.items[0];
        item.extra.insert("unitDia".into(), json!(0.6));
        item.extra.insert("unitLen".into(), json!(14));
        item.extra.insert("unitBasis".into(), json!("volume"));
        t.add_measure(c, 0, vec![[0., 0.]], false);
        near(t.totals(c).amount, PI / 4.0 * 0.36 * 14.0);
        near(arc_length([1., 0.], [0., 1.], [-1., 0.]), PI);
        near(arc_length([0., 0.], [1., 0.], [2., 0.]), 2.0);
    }

    #[test]
    fn undo_redo_covers_items_measures_and_scale() {
        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        let m = t.add_measure(c, 0, vec![[0., 0.]], false).unwrap();
        assert!(t.move_point(m, 0, [3., 3.]));
        assert_eq!(t.undo(), Some("ubah ukuran"));
        assert_eq!(t.data.measures[0].pts, [[0., 0.]]);
        t.remove_measure(m);
        t.undo();
        assert_eq!(t.data.measures.len(), 1);
        t.remove_item(c);
        assert!(t.data.items.is_empty() && t.data.measures.is_empty());
        assert_eq!(t.data.active_item, None);
        assert_eq!(t.undo(), Some("hapus item"));
        assert_eq!((t.data.items.len(), t.data.measures.len()), (1, 1));
        t.update_item(c, |i| i.name = "Baru".into());
        assert_eq!(t.undo(), Some("ubah item"));
        assert_eq!(t.item(c).unwrap().name, "Hitung 1");
        t.set_scale(0, 0.1, 1);
        t.undo();
        assert_eq!(t.scale_of(0), None);
        assert_eq!(t.redo(), Some("atur skala"));
        assert_eq!(t.scale_of(0), Some(0.1));
    }

    #[test]
    fn locked_item_and_ensure_item() {
        let mut t = Takeoff::default();
        let a = t.ensure_item(Kind::Linear);
        assert_eq!(t.ensure_item(Kind::Linear), a);
        let c = t.ensure_item(Kind::Count);
        assert_ne!(a, c);
        assert_eq!(t.ensure_item(Kind::Linear), a);
        let m = t
            .add_measure(a, 0, vec![[0., 0.], [1., 0.]], false)
            .unwrap();
        t.data.items[0].locked = true;
        assert!(!t.remove_measure(m));
    }

    #[test]
    fn unknown_fields_survive() {
        let source = json!({
            "items": [{ "id": 3, "type": "linear", "name": "A", "color": "#000", "price": 5, "assembly": [1] }],
            "measures": [{ "id": 4, "itemId": 3, "page": 0, "pts": [[0.0, 0.0], [1.0, 0.0]], "tag": "K1" }],
            "dimensions": [{ "id": 9, "page": 0, "pts": [[0.0, 0.0], [1.0, 0.0]], "catatan": "x" }],
            "scales": { "0": 0.5 },
            "applyAll": false,
            "activeItem": 3,
            "nextId": 2,
            "coord": { "x": 1 }
        });
        let data: Data = serde_json::from_value(source).unwrap();
        let mut t = Takeoff::new(data);
        assert_eq!(t.data.next_id, 10, "tidak memakai ulang id");
        t.add_item(Kind::Count);
        let out = serde_json::to_value(&t.data).unwrap();
        assert_eq!(out["items"][0]["price"], 5);
        assert_eq!(out["items"][0]["assembly"], json!([1]));
        assert_eq!(out["measures"][0]["tag"], "K1");
        assert_eq!(out["dimensions"][0]["catatan"], "x");
        assert!(out["dimensions"][0].get("kind").is_none());
        assert_eq!(out["coord"], json!({ "x": 1 }));
        assert_eq!(out["applyAll"], false);
        assert_eq!(out["items"][1]["id"], 10);
    }

    #[test]
    fn dimensions_values_text_and_undo() {
        let mut t = Takeoff::default();
        assert!(t.add_dimension(0, vec![[0., 0.], [100., 0.]], DimKind::Distance));
        assert!(!t.add_dimension(0, vec![[0., 0.], [1., 0.]], DimKind::Angle));
        assert_eq!(t.dimension_text(&t.data.dimensions[0]), "tanpa skala");
        t.set_scale(0, 0.01, 1);
        t.add_dimension(0, vec![[0., 0.], [50., 0.]], DimKind::Radius);
        t.add_dimension(0, vec![[0., 0.], [0., 200.]], DimKind::Diameter);
        t.add_dimension(0, vec![[10., 0.], [0., 0.], [10., 10.]], DimKind::Angle);
        let texts: Vec<String> = t
            .data
            .dimensions
            .iter()
            .map(|d| t.dimension_text(d))
            .collect();
        assert_eq!(texts, ["1 m", "R 0,5 m", "Ø 2 m", "45°"]);
        let id = t.data.dimensions[1].id;
        assert!(t.remove_dimension(id));
        assert_eq!(t.undo(), Some("hapus dimensi"));
        assert_eq!(t.data.dimensions[1].id, id);
        assert!(t.dimensions_shown());
        t.show_dimensions(false);
        assert_eq!(serde_json::to_value(&t.data).unwrap()["showDims"], false);
    }

    #[test]
    fn arc_points_lie_on_the_arc() {
        let points = arc_points([1., 0.], [0., 1.], [-1., 0.]);
        near(points[0][0], 1.0);
        near(points[points.len() - 1][0], -1.0);
        assert!(
            points
                .iter()
                .all(|p| (p[0].hypot(p[1]) - 1.0).abs() < 1e-9 && p[1] > -1e-9)
        );
        assert!((polyline_length(&points) - PI).abs() < 0.001);
        assert_eq!(arc_points([0., 0.], [1., 0.], [2., 0.]).len(), 3);
    }

    #[test]
    fn parsing_and_formatting() {
        near(parse_length("5 m").unwrap(), 5.0);
        near(parse_length("250cm").unwrap(), 2.5);
        near(parse_length("12,5 ft").unwrap(), 12.5 * 0.3048);
        near(parse_length("3").unwrap(), 3.0);
        assert!(
            parse_length("0").is_err()
                && parse_length("5 km").is_err()
                && parse_length("x").is_err()
        );
        near(parse_ratio("1 : 100").unwrap(), S100);
        near(parse_ratio("100").unwrap(), S100);
        assert!(parse_ratio("2:100").is_err() && parse_ratio("0").is_err());
        assert_eq!(ratio_of(S100 * 1.02), Some(100));
        assert_eq!(ratio_of(S100 * 1.15), Some(115));
        assert_eq!(
            format_quantity(1234567.005, Unit::Square),
            "1.234.567,01 m²"
        );
        assert_eq!(format_quantity(12.5, Unit::Metre), "12,5 m");
        assert_eq!(format_quantity(8.0, Unit::Each), "8 ea");
        assert_eq!(format_number(-0.001, 2), "0");
    }
}
