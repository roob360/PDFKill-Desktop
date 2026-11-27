//! Peta progres: penanda elemen di denah, tahap pekerjaan per lembar, dan persen selesai.
//!
//! Aturan mengikuti `PDFKill/src/progress/{model,stages,panelmodel}.js`. Bentuk simpan sama
//! dengan bagian `progress` di berkas `.pkp`.

// Dipakai antarmuka pada langkah berikutnya; hapus baris ini saat sudah tersambung.
// `add`, `remove`, `set_date`, dan `parse_date` dipakai alat menandai dan tanggal (langkah 3 dan 4).
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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

impl Sheet {
    /// Tahap terakhir menurut urutan yang sudah selesai.
    pub fn last_stage(&self, st: &BTreeMap<String, String>) -> Option<&Stage> {
        self.stages.iter().rev().find(|s| done(st, &s.id))
    }

    /// Tahap bertanggal dibagi jumlah tahap, dalam persen bulat.
    pub fn percent(&self, st: &BTreeMap<String, String>) -> u32 {
        if self.stages.is_empty() {
            return 0;
        }
        let finished = self.stages.iter().filter(|s| done(st, &s.id)).count();
        (finished as f64 / self.stages.len() as f64 * 100.0).round() as u32
    }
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
    fn change(&mut self, label: &'static str, apply: impl FnOnce(&mut Data)) -> bool {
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

    /// `None` bila jumlah titik tidak sesuai bentuk.
    pub fn add(&mut self, page: usize, shape: Shape, pts: Vec<Point>) -> Option<u64> {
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
                date: None,
                st: BTreeMap::new(),
                label: None,
                extra: Map::new(),
            });
        });
        Some(id)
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
        let a = p.add(0, Shape::Point, vec![[1., 1.]]).unwrap();
        let b = p.add(0, Shape::Line, vec![[0., 0.], [1., 0.]]).unwrap();
        assert!(p.add(0, Shape::Poly, vec![[0., 0.], [1., 0.]]).is_none());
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
        let a = p.add(3, Shape::Point, vec![[1., 1.]]).unwrap();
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
