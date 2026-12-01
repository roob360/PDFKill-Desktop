//! Mapping uji (layar desain 55, 56, 78, 79): titik, jalur, atau area uji dengan kode,
//! jenis, bidang, status, tanggal, dan parameter yang diatur sendiri. Hanya mapping, bukan
//! monitoring. Disimpan di bagian `testing` berkas `.pkp`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::history::Stack;
use crate::takeoff::Point;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    Point,
    Line,
    Area,
}

impl Form {
    pub fn label(self) -> &'static str {
        match self {
            Form::Point => "Titik",
            Form::Line => "Jalur",
            Form::Area => "Area",
        }
    }

    pub fn min_points(self) -> usize {
        match self {
            Form::Point => 1,
            Form::Line => 2,
            Form::Area => 3,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spot {
    pub id: u64,
    pub page: usize,
    pub form: Form,
    pub pts: Vec<Point>,
    #[serde(default)]
    pub code: String,
    /// Jenis uji, diketik bebas.
    #[serde(default)]
    pub kind: String,
    /// Bidang.
    #[serde(default)]
    pub field: String,
    /// Nama status; kosong bila status dimatikan.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Status {
    pub name: String,
    pub color: String,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    #[default]
    Text,
    Number,
    Date,
    Choice,
    Check,
}

impl ParamType {
    pub const ALL: [(ParamType, &str); 5] = [
        (ParamType::Text, "Teks"),
        (ParamType::Number, "Angka"),
        (ParamType::Date, "Tanggal"),
        (ParamType::Choice, "Pilihan"),
        (ParamType::Check, "Centang"),
    ];
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ParamType,
    /// Untuk pilihan.
    pub options: Vec<String>,
    /// Tampil di label gambar.
    pub on_label: bool,
    /// Tampil di daftar.
    pub on_list: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub prefix: String,
    pub auto_code: bool,
    pub use_status: bool,
    pub statuses: Vec<Status>,
    /// Daftar bidang yang ditawarkan.
    pub fields: Vec<String>,
    pub params: Vec<Param>,
}

impl Default for Settings {
    fn default() -> Self {
        let status = |name: &str, color: &str| Status {
            name: name.to_owned(),
            color: color.to_owned(),
        };
        Self {
            prefix: "U-".into(),
            auto_code: true,
            use_status: true,
            // Yang pertama dipakai titik baru.
            statuses: vec![status("Open", "#ff3b30"), status("Close", "#2fa84f")],
            fields: ["Struktur", "Arsitektur", "MEP"]
                .map(str::to_owned)
                .to_vec(),
            params: Vec::new(),
        }
    }
}

/// Warna menurut jenis bila status dimatikan.
const KIND_COLORS: [&str; 6] = [
    "#0a84ff", "#bf5af2", "#ff9f0a", "#008080", "#e6194b", "#9a6324",
];

fn yes() -> bool {
    true
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    #[serde(default)]
    pub items: Vec<Spot>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default = "yes")]
    pub show: bool,
    #[serde(default)]
    pub next_id: u64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            settings: Settings::default(),
            show: true,
            next_id: 1,
            extra: Map::new(),
        }
    }
}

#[derive(Default)]
pub struct Mapping {
    pub data: Data,
    /// Naik setiap ada perubahan data.
    pub revision: u64,
    stack: Stack<(Vec<Spot>, &'static str)>,
}

impl Mapping {
    pub fn new(mut data: Data) -> Self {
        let largest = data.items.iter().map(|s| s.id).max().unwrap_or(0);
        data.next_id = data.next_id.max(largest + 1);
        Self {
            data,
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.data.items.is_empty() && self.data.settings == Settings::default()
    }

    pub fn spot(&self, id: u64) -> Option<&Spot> {
        self.data.items.iter().find(|s| s.id == id)
    }

    fn change(&mut self, label: &'static str, apply: impl FnOnce(&mut Vec<Spot>)) -> bool {
        let before = self.data.items.clone();
        apply(&mut self.data.items);
        if before == self.data.items {
            return false;
        }
        self.stack.push((before, label));
        self.revision += 1;
        true
    }

    /// Nomor sesudah yang terbesar untuk awalan itu, agar kode tidak kembar sesudah dihapus.
    pub fn next_code(&self) -> String {
        let settings = &self.data.settings;
        if !settings.auto_code {
            return String::new();
        }
        let largest = self
            .data
            .items
            .iter()
            .filter_map(|s| s.code.strip_prefix(&settings.prefix)?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        format!("{}{:02}", settings.prefix, largest + 1)
    }

    /// `None` bila jumlah titik tidak sesuai bentuk.
    pub fn add(
        &mut self,
        page: usize,
        form: Form,
        pts: Vec<Point>,
        kind: &str,
        field: &str,
        date: &str,
    ) -> Option<u64> {
        let enough = pts.len() >= form.min_points() && (form != Form::Point || pts.len() == 1);
        if !enough || pts.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        let settings = &self.data.settings;
        let status = settings
            .statuses
            .first()
            .filter(|_| settings.use_status)
            .map_or(String::new(), |s| s.name.clone());
        let spot = Spot {
            id: self.data.next_id,
            page,
            form,
            pts,
            code: self.next_code(),
            kind: kind.trim().to_owned(),
            field: field.trim().to_owned(),
            status,
            date: date.to_owned(),
            values: BTreeMap::new(),
            extra: Map::new(),
        };
        let id = spot.id;
        self.data.next_id += 1;
        self.change("tambah titik uji", |items| items.push(spot));
        Some(id)
    }

    pub fn update(&mut self, id: u64, apply: impl FnOnce(&mut Spot)) -> bool {
        self.change("ubah titik uji", |items| {
            if let Some(spot) = items.iter_mut().find(|s| s.id == id) {
                apply(spot);
            }
        })
    }

    pub fn remove(&mut self, id: u64) -> bool {
        self.change("hapus titik uji", |items| items.retain(|s| s.id != id))
    }

    /// Pengaturan tersimpan di proyek; bukan langkah urungkan.
    pub fn set_settings(&mut self, settings: Settings) {
        if settings != self.data.settings {
            self.data.settings = settings;
            self.revision += 1;
        }
    }

    pub fn set_show(&mut self, show: bool) {
        if show != self.data.show {
            self.data.show = show;
            self.revision += 1;
        }
    }

    /// Warna menurut status; tanpa status, menurut jenis.
    pub fn color(&self, spot: &Spot) -> String {
        let settings = &self.data.settings;
        if settings.use_status
            && let Some(status) = settings.statuses.iter().find(|s| s.name == spot.status)
        {
            return status.color.clone();
        }
        let mut kinds: Vec<&str> = self.data.items.iter().map(|s| s.kind.as_str()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let at = kinds.iter().position(|k| *k == spot.kind).unwrap_or(0);
        KIND_COLORS[at % KIND_COLORS.len()].to_owned()
    }

    /// Status pertama digambar putus-putus (belum selesai).
    pub fn dashed(&self, spot: &Spot) -> bool {
        let settings = &self.data.settings;
        settings.use_status
            && settings
                .statuses
                .first()
                .is_some_and(|s| s.name == spot.status)
    }

    /// Tulisan di gambar: kode (kalau tidak ada, jenis), status, dan parameter terpilih.
    pub fn label(&self, spot: &Spot) -> String {
        let head = if spot.code.is_empty() {
            &spot.kind
        } else {
            &spot.code
        };
        let mut parts = vec![head.clone()];
        if self.data.settings.use_status {
            parts.push(spot.status.clone());
        }
        for param in self.data.settings.params.iter().filter(|p| p.on_label) {
            if let Some(value) = spot.values.get(&param.name) {
                parts.push(value.clone());
            }
        }
        parts.retain(|p| !p.is_empty());
        parts.join(" · ")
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
    fn codes_status_labels_and_undo() {
        let mut m = Mapping::default();
        assert!(m.is_empty());
        assert!(m.add(0, Form::Line, vec![[0., 0.]], "", "", "").is_none());
        let first = m
            .add(
                0,
                Form::Point,
                vec![[1., 1.]],
                "Slump",
                "Struktur",
                "2026-12-01",
            )
            .unwrap();
        let second = m
            .add(0, Form::Point, vec![[9., 9.]], "Slump", "", "")
            .unwrap();
        assert_eq!(m.spot(first).unwrap().code, "U-01");
        assert_eq!(m.spot(second).unwrap().code, "U-02");
        m.remove(first);
        assert_eq!(m.next_code(), "U-03");

        let spot = m.spot(second).unwrap().clone();
        assert_eq!(m.label(&spot), "U-02 · Open");
        assert_eq!(
            (m.color(&spot).as_str(), m.dashed(&spot)),
            ("#ff3b30", true)
        );
        m.update(second, |s| s.status = "Close".into());
        let spot = m.spot(second).unwrap().clone();
        assert_eq!(
            (m.color(&spot).as_str(), m.dashed(&spot)),
            ("#2fa84f", false)
        );

        let mut settings = m.data.settings.clone();
        settings.use_status = false;
        settings.auto_code = false;
        m.set_settings(settings);
        let third = m
            .add(1, Form::Point, vec![[2., 2.]], "Hammer", "", "")
            .unwrap();
        let spot = m.spot(third).unwrap().clone();
        assert_eq!(m.label(&spot), "Hammer");
        assert!(!m.dashed(&spot));

        m.undo();
        assert!(m.spot(third).is_none());
        assert_eq!(m.redo(), Some("tambah titik uji"));
        assert!(m.spot(third).is_some());
    }
}
