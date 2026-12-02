//! Tabel progres elemen × tahap: tiap baris satu penanda di halaman ini, tiap kolom satu tahap,
//! isi sel = tanggal. Bisa ditempel dari Excel dan disalin ke Excel. Layar: desain bab 21
//! "Tabel progres: elemen × tahap".

use std::collections::BTreeMap;

use eframe::egui;

use crate::dialog::{self, Size};
use crate::progress::{self, Progress, is_iso_date};
use crate::viewer::Viewer;

pub struct TableForm {
    page: usize,
    /// (id penanda, nama)
    rows: Vec<(u64, String)>,
    /// (id tahap, nama)
    stages: Vec<(String, String)>,
    /// Tanggal asli per sel (ISO atau kosong) dan teks yang sedang diedit.
    original: Vec<Vec<String>>,
    cells: Vec<Vec<String>>,
    year: String,
    message: String,
}

/// "04/11" dari "2026-11-04"; kosong bila bukan tanggal.
fn show(iso: &str) -> String {
    if is_iso_date(iso) {
        format!("{}/{}", &iso[8..10], &iso[5..7])
    } else {
        String::new()
    }
}

/// Teks sel jadi tanggal ISO. "4/11" memakai `year`; kosong, "—", atau "-" = tanpa tanggal.
/// `Err` bila tidak terbaca.
pub fn read_cell(text: &str, year: &str) -> Result<Option<String>, ()> {
    let t = text.trim();
    if t.is_empty() || t == "—" || t == "-" {
        return Ok(None);
    }
    if let Some(iso) = progress::parse_date(t) {
        return Ok(Some(iso));
    }
    let parts: Vec<&str> = t.split(['-', '/', '.']).collect();
    if let [day, month] = parts[..]
        && let Some(iso) = progress::parse_date(&format!("{day}/{month}/{year}"))
    {
        return Ok(Some(iso));
    }
    Err(())
}

impl TableForm {
    /// Tahun yang dipakai untuk "4/11": tahun tanggal terbanyak di tabel, atau tahun ini.
    fn default_year(original: &[Vec<String>], today: &str) -> String {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for d in original.iter().flatten().filter(|d| is_iso_date(d)) {
            *counts.entry(&d[..4]).or_default() += 1;
        }
        counts.into_iter().max_by_key(|(_, n)| *n).map_or_else(
            || today[..4.min(today.len())].to_owned(),
            |(y, _)| y.to_owned(),
        )
    }

    /// Salin tabel untuk Excel: tab sebagai pemisah, tanggal ISO.
    pub fn to_tsv(&self) -> String {
        let mut out = format!(
            "Elemen\t{}\n",
            self.stages
                .iter()
                .map(|s| s.1.as_str())
                .collect::<Vec<_>>()
                .join("\t")
        );
        for (r, (_, name)) in self.rows.iter().enumerate() {
            let cells: Vec<String> = (0..self.stages.len())
                .map(|c| {
                    read_cell(&self.cells[r][c], &self.year)
                        .ok()
                        .flatten()
                        .unwrap_or_default()
                })
                .collect();
            out.push_str(&format!("{name}\t{}\n", cells.join("\t")));
        }
        out
    }

    /// Tempelan dari Excel. Bila kolomnya satu lebih banyak dari tahap, kolom pertama = nama
    /// elemen dan baris dicocokkan lewat nama; selain itu diisi dari sel kiri atas.
    pub fn paste(&mut self, text: &str) -> Result<usize, String> {
        let mut grid: Vec<Vec<&str>> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.split('\t').collect())
            .collect();
        let width = grid.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return Err("Tempelan kosong".into());
        }
        let named = width == self.stages.len() + 1;
        // Tanpa kolom nama: baris pertama yang berisi teks bukan-tanggal adalah kepala tabel.
        if !named && grid[0].iter().any(|c| read_cell(c, &self.year).is_err()) {
            grid.remove(0);
        }
        let mut filled = 0;
        let mut next = 0;
        for line in &grid {
            let (row, values) = if named {
                let wanted = line[0].trim().to_lowercase();
                // Baris kepala ("Elemen") tidak cocok dengan nama mana pun dan dilewati.
                match self
                    .rows
                    .iter()
                    .position(|(_, n)| n.trim().to_lowercase() == wanted)
                {
                    Some(r) => (r, &line[1..]),
                    None => continue,
                }
            } else {
                if next >= self.rows.len() {
                    break;
                }
                next += 1;
                (next - 1, &line[..])
            };
            for (c, value) in values.iter().enumerate().take(self.stages.len()) {
                if read_cell(value, &self.year).is_err() {
                    return Err(format!(
                        "Baris {}: \"{}\" bukan tanggal",
                        row + 1,
                        value.trim()
                    ));
                }
                self.cells[row][c] = (*value).trim().to_owned();
                filled += 1;
            }
        }
        if filled == 0 {
            return Err("Tidak ada sel yang cocok dengan elemen di tabel ini".into());
        }
        Ok(filled)
    }

    /// Perubahan (penanda, tahap, tanggal) dibanding isi awal; `Err` bila ada sel tak terbaca.
    pub fn edits(&self) -> Result<Vec<(u64, String, Option<String>)>, String> {
        let mut out = Vec::new();
        for (r, (id, name)) in self.rows.iter().enumerate() {
            for (c, (stage, stage_name)) in self.stages.iter().enumerate() {
                let new = read_cell(&self.cells[r][c], &self.year)
                    .map_err(|()| format!("{name} · {stage_name}: tanggal tidak terbaca"))?;
                let old = Some(self.original[r][c].clone()).filter(|d| !d.is_empty());
                if new != old {
                    out.push((*id, stage.clone(), new));
                }
            }
        }
        Ok(out)
    }
}

impl Progress {
    /// Isi atau hapus banyak tanggal tahap sekaligus: satu langkah urungkan. Hasil: jumlah sel diubah.
    pub fn set_stage_dates(&mut self, edits: &[(u64, String, Option<String>)]) -> usize {
        let mut changed = 0;
        self.change("tabel progres", |data| {
            let sheets = data.sheets.clone();
            for (id, stage, date) in edits {
                let Some(m) = data.items.iter_mut().find(|m| m.id == *id) else {
                    continue;
                };
                let Some(sheet) = sheets.get(&m.page.to_string()) else {
                    continue;
                };
                if !sheet.stages.iter().any(|s| s.id == *stage) {
                    continue;
                }
                match date {
                    Some(d) if is_iso_date(d) => {
                        m.st.insert(stage.clone(), d.clone());
                    }
                    Some(_) => continue,
                    None => {
                        m.st.remove(stage);
                    }
                }
                m.date = sheet
                    .last_stage(&m.st)
                    .and_then(|s| m.st.get(&s.id).cloned());
                changed += 1;
            }
        });
        changed
    }
}

impl Viewer {
    pub(crate) fn open_progress_table(&mut self) {
        let page = self.page_at(self.center.1);
        let Some(project) = &self.project else {
            return;
        };
        let Some(sheet) = project.progress.sheet(page) else {
            self.toast("Atur tahap lembar ini dulu (Atur lembar)".into(), false);
            return;
        };
        let stages: Vec<(String, String)> = sheet
            .stages
            .iter()
            .map(|s| (s.id.clone(), s.name.clone()))
            .collect();
        let mut rows = Vec::new();
        let mut original = Vec::new();
        for m in project
            .progress
            .data
            .items
            .iter()
            .filter(|m| m.page == page)
        {
            rows.push((m.id, m.name()));
            original.push(
                stages
                    .iter()
                    .map(|(id, _)| m.st.get(id).cloned().unwrap_or_default())
                    .collect::<Vec<_>>(),
            );
        }
        if rows.is_empty() || stages.is_empty() {
            self.toast("Belum ada penanda di halaman ini".into(), false);
            return;
        }
        let year = TableForm::default_year(&original, &crate::progress_dialog::today());
        let cells = original
            .iter()
            .map(|r| r.iter().map(|d| show(d)).collect())
            .collect();
        self.open_app_form(crate::app_extra::AppForm::ProgressTable(Box::new(
            TableForm {
                page,
                rows,
                stages,
                original,
                cells,
                year,
                message: String::new(),
            },
        )));
    }

    pub(crate) fn progress_table_form(
        &mut self,
        ctx: &egui::Context,
        form: &mut TableForm,
    ) -> bool {
        let pasted: Option<String> = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) if text.contains('\t') => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted {
            match form.paste(&text) {
                Ok(n) => form.message = format!("{n} sel ditempel; tekan Simpan untuk menerapkan"),
                Err(e) => form.message = e,
            }
        }
        let (mut copy, mut paste, mut close, mut save) = (false, false, false, false);
        let response = dialog::show(
            ctx,
            "tabel-progres",
            Size::Table,
            "Tabel progres: elemen × tahap",
            |ui| {
                dialog::text(
                    ui,
                    "Klik sel untuk mengisi tanggal (4/11 atau 04-11-2026). Bisa ditempel dari Excel.",
                );
                egui::ScrollArea::both().max_height(300.0).show(ui, |ui| {
                    egui::Grid::new("tabel-progres-sel")
                        .num_columns(form.stages.len() + 1)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Elemen").small().strong());
                            for (_, name) in &form.stages {
                                ui.label(egui::RichText::new(name).small().strong());
                            }
                            ui.end_row();
                            for (r, (_, name)) in form.rows.iter().enumerate() {
                                ui.label(name);
                                for c in 0..form.stages.len() {
                                    let bad = read_cell(&form.cells[r][c], &form.year).is_err();
                                    let mut edit =
                                        egui::TextEdit::singleline(&mut form.cells[r][c])
                                            .desired_width(64.0)
                                            .hint_text("—");
                                    if bad {
                                        edit = edit.text_color(ui.visuals().error_fg_color);
                                    }
                                    ui.add(edit);
                                }
                                ui.end_row();
                            }
                        });
                });
                if !form.message.is_empty() {
                    dialog::caption(ui, &form.message);
                }
                let (c, p) = dialog::pair_plain(
                    ui,
                    ("Salin ke Excel", true),
                    ("Tempel dari Excel (Ctrl V)", true),
                );
                copy = c;
                paste = p;
                let (x, s) = dialog::actions(ui, "Tutup", ("Simpan", true));
                close = x;
                save = s;
            },
        );
        if copy {
            ctx.copy_text(form.to_tsv());
            form.message = "Tabel disalin; tempel di Excel".into();
        }
        if paste {
            form.message =
                "Salin sel di Excel (kolom pertama boleh nama elemen), lalu tekan Ctrl V di sini"
                    .into();
        }
        if save {
            match form.edits() {
                Ok(edits) => {
                    let page = form.page;
                    let changed = self
                        .project
                        .as_mut()
                        .map_or(0, |p| p.progress.set_stage_dates(&edits));
                    self.toast(
                        format!("{changed} tanggal diubah di halaman {}", page + 1),
                        false,
                    );
                    return false;
                }
                Err(e) => form.message = e,
            }
        }
        !(close || response.should_close())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> TableForm {
        let original = vec![
            vec!["2026-11-04".to_owned(), String::new()],
            vec![String::new(), String::new()],
        ];
        let cells = original
            .iter()
            .map(|r| r.iter().map(|d| show(d)).collect())
            .collect();
        TableForm {
            page: 0,
            rows: vec![(1, "D-01".into()), (2, "D-02".into())],
            stages: vec![
                ("a".into(), "Pasang bata".into()),
                ("b".into(), "Plester".into()),
            ],
            original,
            cells,
            year: "2026".into(),
            message: String::new(),
        }
    }

    #[test]
    fn cells_read_short_and_full_dates() {
        assert_eq!(read_cell("4/11", "2026"), Ok(Some("2026-11-04".into())));
        assert_eq!(
            read_cell("04-11-2025", "2026"),
            Ok(Some("2025-11-04".into()))
        );
        assert_eq!(read_cell("—", "2026"), Ok(None));
        assert!(read_cell("31/2", "2026").is_err());
    }

    #[test]
    fn paste_by_name_and_by_position_and_edit_diff() {
        let mut f = form();
        assert_eq!(
            f.paste("Elemen\tPasang bata\tPlester\nD-02\t5/11\t12/11\n")
                .unwrap(),
            2
        );
        assert_eq!(f.cells[1], ["5/11", "12/11"]);
        assert!(f.paste("x\ty\n").is_err());
        let mut g = form();
        assert_eq!(g.paste("Pasang bata\tPlester\n6/11\t13/11\n").unwrap(), 2); // kepala dilewati, isi dari kiri atas
        assert_eq!(g.cells[0], ["6/11", "13/11"]);
        let edits = f.edits().unwrap();
        assert_eq!(edits.len(), 2, "hanya sel yang berubah: {edits:?}");
        f.cells[0][0].clear();
        assert!(f.edits().unwrap().contains(&(1, "a".into(), None)));
        assert!(
            f.to_tsv()
                .starts_with("Elemen\tPasang bata\tPlester\nD-01\t")
        );
    }
}
