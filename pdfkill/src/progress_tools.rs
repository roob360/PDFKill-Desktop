//! Alat Progres tambahan: pilih banyak, elemen dari titik Hitung Takeoff, pecah garis
//! menjadi dua sisi, dan ukuran penanda.

use eframe::egui;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

use crate::dialog::{self, Kind as Button, Size};
use crate::progress::{Marker, Progress, Shape, point_extra};
use crate::takeoff::{Kind, Point, distance, parse_length};
use crate::viewer::{PanelTab, Viewer};

/// Polyline digeser sejauh `d` ke samping (y ke bawah, normal = (-dy, dx)); sudut runcing
/// dibatasi 2,5 kali `d`. Aturan `PDFKill/src/progress/offset.js`.
pub fn offset(points: &[Point], d: f64) -> Vec<Point> {
    const MITER: f64 = 2.5;
    let mut p: Vec<Point> = Vec::new();
    for &point in points {
        if p.last().is_none_or(|&last| distance(last, point) > 1e-6) {
            p.push(point);
        }
    }
    if p.len() < 2 {
        return Vec::new();
    }
    let normals: Vec<Point> = p
        .windows(2)
        .map(|w| {
            let length = distance(w[0], w[1]);
            [-(w[1][1] - w[0][1]) / length, (w[1][0] - w[0][0]) / length]
        })
        .collect();
    let shift = |at: Point, v: Point| [at[0] + d * v[0], at[1] + d * v[1]];
    (0..p.len())
        .map(|i| {
            if i == 0 {
                return shift(p[i], normals[0]);
            }
            if i == p.len() - 1 {
                return shift(p[i], normals[i - 1]);
            }
            let (a, b) = (normals[i - 1], normals[i]);
            let under = 1.0 + a[0] * b[0] + a[1] * b[1];
            if under < 1e-9 {
                return shift(p[i], b);
            }
            let mut v = [(a[0] + b[0]) / under, (a[1] + b[1]) / under];
            let length = v[0].hypot(v[1]);
            if length > MITER {
                v = [v[0] * MITER / length, v[1] * MITER / length];
            }
            shift(p[i], v)
        })
        .collect()
}

/// Ujung dua garis dianggap bertemu bila berjarak paling banyak ini (satuan PDF, sekitar 3 mm).
const JOIN_GAP: f64 = 8.0;

/// Isian `.pkp` penanda kelompok. Aplikasi lama menyimpannya apa adanya.
const GROUP: &str = "grup";

impl Progress {
    /// `id` beserta teman sekelompoknya di lembar yang sama.
    pub fn members(&self, id: u64) -> Vec<u64> {
        let key = |m: &Marker| Some((m.page, m.extra.get(GROUP)?.as_u64()?));
        let Some(wanted) = self.marker(id).and_then(key) else {
            return vec![id];
        };
        let items = self.data.items.iter();
        items
            .filter(|m| key(m) == Some(wanted))
            .map(|m| m.id)
            .collect()
    }

    /// Satukan `ids` (beserta kelompok lamanya) dalam satu kelompok. Tahap dan hitungan
    /// tetap per elemen.
    pub fn group(&mut self, ids: &[u64]) -> Result<usize, String> {
        let all: BTreeSet<u64> = ids.iter().flat_map(|&id| self.members(id)).collect();
        let pages: BTreeSet<usize> = all
            .iter()
            .filter_map(|&id| Some(self.marker(id)?.page))
            .collect();
        if all.iter().any(|&id| self.marker(id).is_none()) {
            return Err("Ada penanda yang tidak ditemukan".into());
        }
        if all.len() < 2 || pages.len() != 1 {
            return Err("Pilih minimal dua elemen di lembar yang sama".into());
        }
        let key = self.data.next_id;
        self.data.next_id += 1;
        self.change("kelompokkan", |data| {
            for m in data.items.iter_mut().filter(|m| all.contains(&m.id)) {
                m.extra.insert(GROUP.into(), key.into());
            }
        });
        Ok(all.len())
    }

    /// Bongkar semua kelompok yang memuat salah satu dari `ids`.
    pub fn ungroup(&mut self, ids: &[u64]) -> bool {
        let all: BTreeSet<u64> = ids.iter().flat_map(|&id| self.members(id)).collect();
        self.change("pisahkan kelompok", |data| {
            for m in data.items.iter_mut().filter(|m| all.contains(&m.id)) {
                m.extra.remove(GROUP);
            }
        })
    }

    /// Sisipkan titik di urutan `index`. Hanya garis dan area.
    pub fn insert_point(&mut self, id: u64, index: usize, at: Point) -> bool {
        self.change("tambah titik penanda", |data| {
            if let Some(m) = data.items.iter_mut().find(|m| m.id == id)
                && m.shape != Shape::Point
                && index <= m.pts.len()
            {
                m.pts.insert(index, at);
            }
        })
    }

    /// Hapus satu titik; ditolak bila sisanya kurang dari syarat bentuknya.
    pub fn remove_point(&mut self, id: u64, index: usize) -> bool {
        self.change("hapus titik penanda", |data| {
            if let Some(m) = data.items.iter_mut().find(|m| m.id == id)
                && m.pts.len() > m.shape.min_points()
                && index < m.pts.len()
            {
                m.pts.remove(index);
            }
        })
    }

    /// Potong garis di titiknya yang terdekat dari `at`; kedua potongan mewarisi tahap,
    /// tanggal, dan tebal. `None` bila bukan garis atau potongannya di ujung.
    pub fn cut(&mut self, id: u64, at: Point) -> Option<[u64; 2]> {
        let m = self.marker(id).filter(|m| m.shape == Shape::Line)?.clone();
        let (index, on) = m
            .pts
            .windows(2)
            .enumerate()
            .map(|(i, w)| {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                let length = d[0] * d[0] + d[1] * d[1];
                let t = if length > 0.0 {
                    (((at[0] - w[0][0]) * d[0] + (at[1] - w[0][1]) * d[1]) / length).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (i, [w[0][0] + t * d[0], w[0][1] + t * d[1]])
            })
            .min_by(|a, b| distance(a.1, at).total_cmp(&distance(b.1, at)))?;
        if distance(on, m.pts[0]) < 0.5 || distance(on, m.pts[m.pts.len() - 1]) < 0.5 {
            return None;
        }
        let mut head = m.pts[..=index].to_vec();
        if distance(head[index], on) > 1e-6 {
            head.push(on);
        }
        let mut tail = vec![on];
        tail.extend(
            m.pts[index + 1..]
                .iter()
                .copied()
                .filter(|&p| distance(p, on) > 1e-6),
        );
        let ids = [self.data.next_id, self.data.next_id + 1];
        self.data.next_id += 2;
        let pieces: Vec<Marker> = [head, tail]
            .into_iter()
            .zip(ids)
            .enumerate()
            .map(|(n, (pts, new))| {
                let mut piece = m.clone();
                piece.id = new;
                piece.pts = pts;
                piece.label = m
                    .label
                    .as_ref()
                    .filter(|l| !l.is_empty())
                    .map(|l| format!("{l} {}", n + 1));
                piece
            })
            .collect();
        self.change("potong garis", |data| {
            if let Some(place) = data.items.iter().position(|x| x.id == id) {
                data.items.splice(place..=place, pieces);
            }
        });
        Some(ids)
    }

    /// Sambung garis-garis `ids` ujung ke ujung menjadi satu (memakai id, nama, dan tebal
    /// garis pertama). Ditolak bila beda lembar, tahap, atau ujungnya tidak bertemu, agar
    /// tidak ada data hilang atau panjang tambahan yang tidak digambar.
    pub fn join(&mut self, ids: &[u64]) -> Result<u64, String> {
        let mut lines: Vec<Marker> = self
            .data
            .items
            .iter()
            .filter(|m| ids.contains(&m.id) && m.shape == Shape::Line && m.pts.len() > 1)
            .cloned()
            .collect();
        if lines.len() < 2 {
            return Err("Pilih dua garis atau lebih".into());
        }
        let first = lines.remove(0);
        if lines.iter().any(|m| m.page != first.page) {
            return Err("Garisnya harus di lembar yang sama".into());
        }
        if lines
            .iter()
            .any(|m| m.st != first.st || m.date != first.date)
        {
            return Err("Tahap atau tanggalnya berbeda; samakan dulu".into());
        }
        let gone: Vec<u64> = lines.iter().map(|m| m.id).collect();
        let mut chain = first.pts.clone();
        while !lines.is_empty() {
            let (head, tail) = (chain[0], chain[chain.len() - 1]);
            // (jarak, garis ke berapa, di ujung belakang rantai, dibalik)
            let (gap, i, at_tail, flip) = lines
                .iter()
                .enumerate()
                .flat_map(|(i, m)| {
                    let (a, b) = (m.pts[0], m.pts[m.pts.len() - 1]);
                    [
                        (distance(tail, a), i, true, false),
                        (distance(tail, b), i, true, true),
                        (distance(head, b), i, false, false),
                        (distance(head, a), i, false, true),
                    ]
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("masih ada garis");
            if gap > JOIN_GAP {
                return Err("Ujung garisnya belum bertemu".into());
            }
            let mut next = lines.remove(i).pts;
            if flip {
                next.reverse();
            }
            if at_tail {
                chain.extend(next.into_iter().skip(usize::from(gap < 0.5)));
            } else {
                if gap < 0.5 {
                    next.pop();
                }
                next.append(&mut chain);
                chain = next;
            }
        }
        let id = first.id;
        self.change("gabung garis", |data| {
            data.items.retain(|m| !gone.contains(&m.id));
            if let Some(m) = data.items.iter_mut().find(|m| m.id == id) {
                m.pts = chain;
            }
        });
        Ok(id)
    }

    /// Salin elemen `ids` ke halaman `targets` tanpa tanggal (lantai tipikal). Halaman tujuan
    /// yang belum bertahap ikut mendapat tahap lembar asal. Satu langkah urungkan.
    pub fn copy_marks(&mut self, ids: &[u64], targets: &[usize]) -> usize {
        let source: Vec<Marker> = self
            .data
            .items
            .iter()
            .filter(|m| ids.contains(&m.id))
            .cloned()
            .collect();
        let mut next = self.data.next_id;
        let mut made = Vec::new();
        let mut sheets = Vec::new();
        for &page in targets {
            for m in source.iter().filter(|m| m.page != page) {
                let mut copy = m.clone();
                (copy.id, copy.page, copy.date) = (next, page, None);
                copy.st.clear();
                next += 1;
                made.push(copy);
                if self.sheet(page).is_none()
                    && let Some(sheet) = self.sheet(m.page)
                {
                    sheets.push((page.to_string(), sheet.clone()));
                }
            }
        }
        let count = made.len();
        self.data.next_id = next;
        self.change("salin ke lembar", |data| {
            data.items.extend(made);
            for (page, sheet) in sheets {
                data.sheets.entry(page).or_insert(sheet);
            }
        });
        count
    }

    /// Elemen titik di tiap tempat yang belum ditempati (satu langkah urungkan).
    pub fn add_points(&mut self, page: usize, at: &[Point], radius: f64) -> Vec<u64> {
        let mut fresh: Vec<Point> = Vec::new();
        for &p in at {
            let taken = self.point_at(page, p, radius).is_some()
                || fresh.iter().any(|&q| distance(p, q) < radius);
            if !taken {
                fresh.push(p);
            }
        }
        let ids: Vec<u64> = (0..fresh.len() as u64)
            .map(|i| self.data.next_id + i)
            .collect();
        if ids.is_empty() {
            return ids;
        }
        self.data.next_id += ids.len() as u64;
        self.change("tambah penanda", |data| {
            for (&id, &p) in ids.iter().zip(&fresh) {
                data.items.push(Marker {
                    id,
                    page,
                    shape: Shape::Point,
                    pts: vec![p],
                    date: None,
                    st: Default::default(),
                    label: None,
                    extra: point_extra(radius),
                });
            }
        });
        ids
    }

    /// Ganti tiap garis terpilih dengan dua sisi berjarak `gap` (satuan PDF) yang mewarisi
    /// tanggal dan tebalnya. Mengembalikan id garis baru.
    pub fn split_sides(&mut self, ids: &[u64], gap: f64) -> Vec<u64> {
        if !(gap.is_finite() && gap > 0.0) {
            return Vec::new();
        }
        let mut made = Vec::new();
        let mut replaced = Vec::new();
        let mut next = self.data.next_id;
        for m in &self.data.items {
            if !ids.contains(&m.id) || m.shape != Shape::Line {
                continue;
            }
            let sides: Vec<Vec<Point>> = [1.0, -1.0]
                .iter()
                .map(|sign| offset(&m.pts, sign * gap / 2.0))
                .collect();
            if sides.iter().any(|s| s.len() < 2) {
                continue;
            }
            for (suffix, pts) in ["A", "B"].iter().zip(sides) {
                let mut side = m.clone();
                side.id = next;
                side.pts = pts;
                side.label = Some(format!("{} {suffix}", m.name()));
                next += 1;
                made.push(side);
            }
            replaced.push(m.id);
        }
        let new: Vec<u64> = made.iter().map(|m| m.id).collect();
        if new.is_empty() {
            return new;
        }
        self.data.next_id = next;
        self.change("pecah dua sisi", |data| {
            data.items.retain(|m| !replaced.contains(&m.id));
            data.items.extend(made);
        });
        new
    }

    /// Setengah lebar titik (`r`) dan tebal garis (`w`) dalam satuan PDF; `None` tidak diubah.
    pub fn set_size(&mut self, ids: &[u64], radius: Option<f64>, width: Option<f64>) -> bool {
        let valid = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0 && *v <= 200.0);
        let (radius, width) = (valid(radius), valid(width));
        self.change("ubah ukuran penanda", |data| {
            for m in data.items.iter_mut().filter(|m| ids.contains(&m.id)) {
                let (key, value) = match m.shape {
                    Shape::Point => ("r", radius),
                    Shape::Line => ("w", width),
                    Shape::Poly => continue,
                };
                if let Some(value) = value {
                    let extra: &mut Map<String, Value> = &mut m.extra;
                    extra.insert(key.into(), value.into());
                }
            }
        })
    }
}

pub enum ProgressForm {
    Copy {
        pages: String,
        error: String,
    },
    Split {
        gap: String,
        error: String,
    },
    Size {
        radius: String,
        width: String,
        error: String,
    },
}

impl Viewer {
    fn selected_marks(&self) -> Vec<u64> {
        self.marks.selected.iter().copied().collect()
    }

    /// Pilih penanda di halaman ini atau semua lembar; `pending` = hanya yang belum bertanggal.
    pub(crate) fn select_marks(&mut self, all_sheets: bool, pending: bool) {
        let page = self.page_at(self.center.1);
        let Some(project) = &self.project else {
            return;
        };
        let chosen = project
            .progress
            .data
            .items
            .iter()
            .filter(|m| all_sheets || m.page == page)
            .filter(|m| !pending || m.date.is_none())
            .map(|m| m.id)
            .collect();
        self.show_tab(PanelTab::Progress);
        self.marks.selected = chosen;
        let count = self.marks.selected.len();
        self.toast(format!("{count} penanda dipilih"), false);
    }

    /// Buat elemen titik dari titik Hitung Takeoff di halaman `page`.
    pub(crate) fn marks_from_count(&mut self, page: usize) -> usize {
        let Some(&(w, h)) = self.sizes.get(page) else {
            return 0;
        };
        let Some(project) = &mut self.project else {
            return 0;
        };
        let takeoff = &project.takeoff;
        let points: Vec<Point> = takeoff
            .data
            .measures
            .iter()
            .filter(|m| m.page == page && !m.deduct)
            .filter(|m| {
                let item = takeoff.item(m.item_id);
                item.is_some_and(|i| i.kind == Kind::Count && !i.hidden)
            })
            .flat_map(|m| m.pts.iter().copied())
            .collect();
        let radius = project.progress.auto_radius(page, (w as f64, h as f64));
        let ids = project.progress.add_points(page, &points, radius);
        if !ids.is_empty() {
            project.progress.set_shown(true);
        }
        let count = ids.len();
        self.marks.selected = ids.into_iter().collect();
        count
    }

    pub(crate) fn take_count_points(&mut self) {
        let page = self.page_at(self.center.1);
        self.show_tab(PanelTab::Progress);
        match self.marks_from_count(page) {
            0 => self.toast("Tidak ada titik Hitung baru di halaman ini".into(), false),
            count => self.toast(format!("{count} elemen dibuat dari titik Hitung"), true),
        }
    }

    /// Pecah garis terpilih; `metres` = jarak nyata antara kedua sisi.
    pub(crate) fn split_marks(&mut self, ids: &[u64], metres: f64) -> Result<usize, String> {
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        let page = project
            .progress
            .data
            .items
            .iter()
            .find(|m| ids.contains(&m.id) && m.shape == Shape::Line)
            .map(|m| m.page)
            .ok_or("Pilih penanda garis dulu")?;
        let scale = project
            .takeoff
            .scale_of(page)
            .ok_or("Atur skala halaman ini dulu")?;
        let made = project.progress.split_sides(ids, metres / scale);
        let count = made.len();
        self.marks.selected = made.into_iter().collect();
        Ok(count)
    }

    pub(crate) fn cut_mark(&mut self, id: u64, at: Point) -> Result<[u64; 2], String> {
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        let made = project
            .progress
            .cut(id, at)
            .ok_or("Potong di tengah garis, bukan di ujung atau pada bentuk lain")?;
        self.marks.selected = made.into_iter().collect();
        Ok(made)
    }

    pub(crate) fn group_marks(&mut self, ids: &[u64]) -> Result<usize, String> {
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        project.progress.group(ids)
    }

    pub(crate) fn ungroup_marks(&mut self, ids: &[u64]) -> Result<(), String> {
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        match project.progress.ungroup(ids) {
            true => Ok(()),
            false => Err("Elemen itu tidak dalam kelompok".into()),
        }
    }

    /// Ctrl+G dan Ctrl+Shift+G, juga baris menu klik kanan.
    pub(crate) fn group_selected(&mut self, split: bool) {
        let ids: Vec<u64> = self.marks.selected.iter().copied().collect();
        let result = match split {
            false => self.group_marks(&ids).map(|_| "Elemen dikelompokkan"),
            true => self.ungroup_marks(&ids).map(|()| "Kelompok dipisahkan"),
        };
        match result {
            Ok(done) => self.toast(done.into(), true),
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn join_marks(&mut self, ids: &[u64]) -> Result<u64, String> {
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        let id = project.progress.join(ids)?;
        self.marks.selected = [id].into_iter().collect();
        Ok(id)
    }

    /// Salin elemen ke halaman `pages`, mis. "2-4, 7".
    pub(crate) fn copy_marks_to(&mut self, ids: &[u64], pages: &str) -> Result<usize, String> {
        let targets: Vec<usize> = crate::pages::parse_pages(pages, self.sizes.len())?
            .into_iter()
            .map(|n| n as usize - 1)
            .collect();
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        match project.progress.copy_marks(ids, &targets) {
            0 => Err("Tidak ada yang disalin; pilih elemen dan halaman lain".into()),
            count => Ok(count),
        }
    }

    pub(crate) fn open_copy_marks(&mut self) {
        self.progress_form = Some(ProgressForm::Copy {
            pages: String::new(),
            error: String::new(),
        });
    }

    pub(crate) fn open_split(&mut self) {
        self.progress_form = Some(ProgressForm::Split {
            gap: "0,15 m".into(),
            error: String::new(),
        });
    }

    pub(crate) fn open_mark_size(&mut self) {
        self.progress_form = Some(ProgressForm::Size {
            radius: String::new(),
            width: String::new(),
            error: String::new(),
        });
    }

    pub(crate) fn progress_tool_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.progress_form.take() else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        let title = match form {
            ProgressForm::Copy { .. } => "Salin ke lembar",
            ProgressForm::Split { .. } => "Pecah jadi dua sisi",
            ProgressForm::Size { .. } => "Ukuran penanda",
        };
        let selected = self.marks.selected.len();
        let response = dialog::show(ctx, "alat-progres", Size::Small, title, |ui| {
            dialog::text(ui, &format!("{selected} penanda terpilih."));
            let error = match &mut form {
                ProgressForm::Copy { pages, error } => {
                    dialog::text(ui, "Halaman tujuan; tanggal tidak ikut disalin.");
                    let field = dialog::wide_field(ui, pages, "mis. 2-4, 7");
                    dialog::autofocus(ui, &field);
                    error
                }
                ProgressForm::Split { gap, error } => {
                    dialog::text(ui, "Jarak antar sisi");
                    let field = dialog::wide_field(ui, gap, "mis. 15 cm");
                    dialog::autofocus(ui, &field);
                    error
                }
                ProgressForm::Size {
                    radius,
                    width,
                    error,
                } => {
                    dialog::text(ui, "Setengah lebar titik (kosong = tetap)");
                    dialog::wide_field(ui, radius, "mis. 4");
                    dialog::text(ui, "Tebal garis (kosong = tetap)");
                    dialog::wide_field(ui, width, "mis. 3");
                    error
                }
            };
            apply |= dialog::enter(ui);
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Terapkan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            return;
        }
        if apply {
            let ids = self.selected_marks();
            let result = match &form {
                ProgressForm::Copy { pages, .. } => self.copy_marks_to(&ids, pages).map(|count| {
                    self.toast(format!("{count} elemen disalin"), true);
                }),
                ProgressForm::Split { gap, .. } => {
                    parse_length(gap).and_then(|m| match self.split_marks(&ids, m)? {
                        0 => Err("Tidak ada garis yang bisa dipecah".into()),
                        _ => Ok(()),
                    })
                }
                ProgressForm::Size { radius, width, .. } => {
                    let number = |text: &str| text.trim().replace(',', ".").parse::<f64>().ok();
                    let (radius, width) = (number(radius), number(width));
                    let changed = self
                        .project
                        .as_mut()
                        .is_some_and(|p| p.progress.set_size(&ids, radius, width));
                    changed
                        .then_some(())
                        .ok_or_else(|| "Tidak ada yang berubah; pilih titik atau garis".to_owned())
                }
            };
            match result {
                Ok(()) => return,
                Err(message) => match &mut form {
                    ProgressForm::Copy { error, .. }
                    | ProgressForm::Split { error, .. }
                    | ProgressForm::Size { error, .. } => {
                        *error = message;
                    }
                },
            }
        }
        self.progress_form = Some(form);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_split_and_size() {
        let mut p = Progress::default();
        let ids = p.add_points(0, &[[10., 10.], [11., 10.], [50., 50.]], 5.0);
        assert_eq!(ids.len(), 2);
        assert!(p.add_points(0, &[[10., 10.]], 5.0).is_empty());

        let line = p
            .add(0, Shape::Line, vec![[0., 0.], [10., 0.]], Map::new(), None)
            .unwrap();
        let sides = p.split_sides(&[line, ids[0]], 4.0);
        assert_eq!(sides.len(), 2);
        assert!(p.marker(line).is_none());
        assert_eq!(p.marker(sides[0]).unwrap().pts, [[0., 2.], [10., 2.]]);
        assert_eq!(p.marker(sides[1]).unwrap().pts, [[0., -2.], [10., -2.]]);

        assert!(p.set_size(&[ids[0], sides[0]], Some(7.0), Some(3.0)));
        assert_eq!(p.marker(ids[0]).unwrap().extra["r"], 7.0);
        assert_eq!(p.marker(sides[0]).unwrap().extra["w"], 3.0);
        p.undo();
        p.undo();
        assert!(p.marker(line).is_some());
    }

    #[test]
    fn cut_then_join_gives_back_the_line() {
        let mut p = Progress::default();
        let line = p
            .add(
                0,
                Shape::Line,
                vec![[0., 0.], [10., 0.], [10., 20.]],
                Default::default(),
                None,
            )
            .unwrap();
        assert!(p.cut(line, [0., 0.]).is_none(), "di ujung");
        let [a, b] = p.cut(line, [4., 1.]).unwrap();
        assert_eq!(p.marker(a).unwrap().pts, [[0., 0.], [4., 0.]]);
        assert_eq!(p.marker(b).unwrap().pts, [[4., 0.], [10., 0.], [10., 20.]]);
        assert_eq!(p.join(&[b, a]).unwrap(), a);
        assert_eq!(
            p.marker(a).unwrap().pts,
            [[0., 0.], [4., 0.], [10., 0.], [10., 20.]]
        );
        let far = p
            .add(
                0,
                Shape::Line,
                vec![[100., 0.], [110., 0.]],
                Default::default(),
                None,
            )
            .unwrap();
        assert!(p.join(&[a, far]).unwrap_err().contains("belum bertemu"));
        assert!(p.marker(far).is_some());
    }

    #[test]
    fn copies_to_other_sheets_without_dates() {
        let mut p = Progress::default();
        let id = p
            .add(
                0,
                Shape::Line,
                vec![[0., 0.], [10., 0.]],
                Default::default(),
                None,
            )
            .unwrap();
        p.set_date(&[id].into_iter().collect(), Some("2026-12-01"), None)
            .unwrap();
        assert_eq!(p.copy_marks(&[id], &[0, 1, 2]), 2);
        let copy = p.data.items.iter().find(|m| m.page == 2).unwrap();
        assert!(copy.date.is_none() && copy.st.is_empty() && copy.id != id);
    }
}

#[cfg(test)]
mod vertex_tests {
    use crate::progress::{Progress, Shape};

    #[test]
    fn points_can_be_added_and_removed() {
        let mut p = Progress::default();
        let square = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        let id = p
            .add(0, Shape::Poly, square, Default::default(), None)
            .unwrap();
        assert!(p.insert_point(id, 3, [0.0, 10.0]));
        assert_eq!(p.marker(id).unwrap().pts.len(), 4);
        assert!(p.remove_point(id, 0));
        // Area tidak boleh kurang dari tiga titik.
        assert!(!p.remove_point(id, 0));
        assert!(!p.insert_point(id, 9, [0.0, 0.0]));
        p.undo();
        assert_eq!(p.marker(id).unwrap().pts.len(), 4);
    }
}

#[cfg(test)]
mod group_tests {
    use crate::progress::{Progress, Shape};

    #[test]
    fn groups_stay_on_one_sheet() {
        let mut p = Progress::default();
        let mut add = |page| {
            p.add(
                page,
                Shape::Point,
                vec![[1.0, 1.0]],
                Default::default(),
                None,
            )
            .unwrap()
        };
        let (a, b, c, other) = (add(0), add(0), add(0), add(1));
        assert!(p.group(&[a]).is_err());
        assert!(p.group(&[a, other]).is_err());
        assert_eq!(p.group(&[a, b]), Ok(2));
        // Menambah anggota membawa seluruh kelompok lama.
        assert_eq!(p.group(&[b, c]), Ok(3));
        assert_eq!(p.members(a), [a, b, c]);
        assert!(p.ungroup(&[c]));
        assert_eq!(p.members(a), [a]);
        assert!(!p.ungroup(&[a]));
    }
}
