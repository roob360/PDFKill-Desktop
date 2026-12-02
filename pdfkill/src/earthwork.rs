//! Galian dan timbunan: volume dari luas penampang tiap stasiun, rata-rata dua luas ujung kali
//! jarak. Tabel disimpan di `extra.earthwork` pada takeoff (bagian tak dikenal aplikasi lama,
//! dipertahankan apa adanya). Layar: desain bab 21 "Galian dan timbunan".

use eframe::egui::{self, Align, Layout};
use serde::{Deserialize, Serialize};

use crate::dialog::{self, Size};
use crate::takeoff::Takeoff;
use crate::viewer::Viewer;
use crate::xlsx::{self, Cell, Style};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Station {
    pub name: String,
    /// Jarak dari stasiun sebelumnya (m); stasiun pertama tidak memakainya.
    pub dist: f64,
    /// Luas penampang galian (m²).
    pub cut: f64,
    /// Luas penampang timbunan (m²).
    pub fill: f64,
}

impl Takeoff {
    pub fn earthwork(&self) -> Vec<Station> {
        self.data
            .extra
            .get("earthwork")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    pub fn set_earthwork(&mut self, rows: &[Station]) {
        if rows.is_empty() {
            self.data.extra.remove("earthwork");
        } else if let Ok(value) = serde_json::to_value(rows) {
            self.data.extra.insert("earthwork".into(), value);
        }
        self.revision += 1;
    }
}

/// (volume galian, volume timbunan) dalam m³: jumlah rata-rata dua luas ujung × jarak.
pub fn volumes(rows: &[Station]) -> (f64, f64) {
    rows.windows(2).fold((0.0, 0.0), |(cut, fill), w| {
        (
            cut + (w[0].cut + w[1].cut) / 2.0 * w[1].dist,
            fill + (w[0].fill + w[1].fill) / 2.0 * w[1].dist,
        )
    })
}

/// Angka gaya Indonesia, dua desimal: 1.234,50.
pub fn fmt(n: f64) -> String {
    let text = format!("{:.2}", n.abs());
    let (int, dec) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    format!(
        "{}{grouped},{dec}",
        if n < 0.0 && n.abs() >= 0.005 { "-" } else { "" }
    )
}

fn number(text: &str) -> Option<f64> {
    let t: String = text.trim().chars().filter(|c| !c.is_whitespace()).collect();
    let t = if t.contains(',') {
        t.replace('.', "").replace(',', ".")
    } else {
        t
    };
    t.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)
}

/// Tempel dari Excel: kolom Stasiun, Jarak, Galian, Timbunan dipisah tab. Baris kepala
/// (tanpa angka) dilewati; baris yang tidak terbaca membuat seluruh tempelan ditolak.
pub fn parse_paste(text: &str) -> Result<Vec<Station>, String> {
    let mut out = Vec::new();
    for (n, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() < 4 {
            return Err(format!(
                "Baris {} punya {} kolom; perlu 4: Stasiun, Jarak, Galian, Timbunan",
                n + 1,
                cells.len()
            ));
        }
        let nums: Vec<Option<f64>> = cells[1..4].iter().map(|c| number(c)).collect();
        if out.is_empty() && nums.iter().all(Option::is_none) && !cells[1].trim().is_empty() {
            continue; // kepala tabel
        }
        // "—" atau kosong di Jarak stasiun pertama dianggap 0.
        let dist = nums[0].or_else(|| matches!(cells[1].trim(), "" | "—" | "-").then_some(0.0));
        let (Some(dist), Some(cut), Some(fill)) = (dist, nums[1], nums[2]) else {
            return Err(format!("Baris {}: angka tidak terbaca", n + 1));
        };
        out.push(Station {
            name: cells[0].trim().to_owned(),
            dist,
            cut,
            fill,
        });
    }
    if out.is_empty() {
        return Err("Tidak ada baris yang bisa dibaca".into());
    }
    Ok(out)
}

fn sheet(rows: &[Station]) -> xlsx::Sheet {
    let head = [
        "Stasiun",
        "Jarak (m)",
        "Galian (m²)",
        "Timbunan (m²)",
        "Volume galian (m³)",
        "Volume timbunan (m³)",
    ];
    let mut cells = vec![
        head.iter()
            .map(|h| Cell::text(*h, Style::Head))
            .collect::<Vec<_>>(),
    ];
    for (i, s) in rows.iter().enumerate() {
        let r = i + 2;
        let mut row = vec![
            Cell::text(s.name.clone(), Style::Text),
            Cell::number(if i == 0 { 0.0 } else { s.dist }, Style::Dec),
            Cell::number(s.cut, Style::Dec),
            Cell::number(s.fill, Style::Dec),
        ];
        let seg = |col: &str, a: f64, b: f64| {
            Cell::number((a + b) / 2.0 * s.dist, Style::Dec)
                .formula(format!("({col}{}+{col}{r})/2*B{r}", r - 1))
        };
        if i == 0 {
            row.push(Cell::number(0.0, Style::Dec));
            row.push(Cell::number(0.0, Style::Dec));
        } else {
            row.push(seg("C", rows[i - 1].cut, s.cut));
            row.push(seg("D", rows[i - 1].fill, s.fill));
        }
        cells.push(row);
    }
    let (cut, fill) = volumes(rows);
    let last = rows.len() + 1;
    cells.push(vec![
        Cell::text("Total", Style::TotText),
        Cell::text("", Style::TotText),
        Cell::text("", Style::TotText),
        Cell::text("", Style::TotText),
        Cell::number(cut, Style::Dec).formula(format!("SUM(E2:E{last})")),
        Cell::number(fill, Style::Dec).formula(format!("SUM(F2:F{last})")),
    ]);
    xlsx::Sheet {
        name: "Galian dan timbunan".into(),
        rows: cells,
        widths: vec![16.0, 12.0, 14.0, 16.0, 20.0, 22.0],
        head_height: 30.0,
        freeze_columns: 1,
        filter: String::new(),
    }
}

impl Viewer {
    pub(crate) fn earthwork_form(&mut self, ctx: &egui::Context, message: &mut String) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let mut rows = project.takeoff.earthwork();
        let mut changed = false;
        // Tempel dari Excel: Ctrl V saat dialog terbuka.
        let pasted: Option<String> = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) if text.contains('\t') => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted {
            match parse_paste(&text) {
                Ok(list) => {
                    message.clear();
                    rows = list;
                    changed = true;
                }
                Err(error) => *message = error,
            }
        }
        let (cut, fill) = volumes(&rows);
        let (mut add, mut paste, mut close, mut export) = (false, false, false, false);
        let mut remove = None;
        let response = dialog::show(
            ctx,
            "galian-timbunan",
            Size::Table,
            "Galian dan timbunan",
            |ui| {
                dialog::text(
                    ui,
                    "Isi luas penampang tiap stasiun. Volume = rata-rata dua luas × jarak.",
                );
                // Kolom: nama, jarak, galian, timbunan (rata kanan), hapus.
                const W: [f32; 5] = [140.0, 100.0, 120.0, 130.0, 28.0];
                let cell = |ui: &mut egui::Ui,
                            n: usize,
                            right: bool,
                            add: &mut dyn FnMut(&mut egui::Ui)| {
                    let layout = if right {
                        Layout::right_to_left(Align::Center)
                    } else {
                        Layout::left_to_right(Align::Center)
                    };
                    ui.allocate_ui_with_layout(
                        egui::vec2(W[n], crate::theme::tokens::CONTROL_MD),
                        layout,
                        |ui| {
                            ui.set_min_size(egui::vec2(W[n], crate::theme::tokens::CONTROL_MD));
                            add(ui);
                        },
                    );
                };
                let band = crate::theme::color(crate::theme::palette(ctx).surface_2);
                egui::Frame::new()
                    .fill(band)
                    .corner_radius(crate::theme::tokens::RADIUS_CONTROL)
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for (n, h) in
                                ["Stasiun", "Jarak (m)", "Galian (m²)", "Timbunan (m²)", ""]
                                    .iter()
                                    .enumerate()
                            {
                                cell(ui, n, n > 0, &mut |ui| {
                                    ui.label(
                                        egui::RichText::new(*h)
                                            .small()
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                });
                            }
                        });
                    });
                if rows.is_empty() {
                    dialog::caption(
                        ui,
                        "Belum ada stasiun. Tekan + Stasiun atau tempel tabel dari Excel.",
                    );
                }
                for (i, s) in rows.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.add_space(8.0);
                        cell(ui, 0, false, &mut |ui| {
                            changed |= ui
                                .add(egui::TextEdit::singleline(&mut s.name).desired_width(W[0]))
                                .changed();
                        });
                        cell(ui, 1, true, &mut |ui| {
                            if i == 0 {
                                ui.label("—");
                            } else {
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut s.dist)
                                            .range(0.0..=1.0e6)
                                            .speed(0.5)
                                            .fixed_decimals(2),
                                    )
                                    .changed();
                            }
                        });
                        cell(ui, 2, true, &mut |ui| {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut s.cut)
                                        .range(0.0..=1.0e6)
                                        .speed(0.1)
                                        .fixed_decimals(2),
                                )
                                .changed();
                        });
                        cell(ui, 3, true, &mut |ui| {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut s.fill)
                                        .range(0.0..=1.0e6)
                                        .speed(0.1)
                                        .fixed_decimals(2),
                                )
                                .changed();
                        });
                        cell(ui, 4, true, &mut |ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text("Hapus stasiun")
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        });
                    });
                }
                ui.add_space(crate::theme::tokens::SPACE_2);
                dialog::caption(ui, &format!("Volume galian {} m³", fmt(cut)));
                dialog::caption(ui, &format!("Volume timbunan {} m³", fmt(fill)));
                let net = cut - fill;
                dialog::caption(
                    ui,
                    &if net.abs() < 0.005 {
                        "Selisih: seimbang".to_owned()
                    } else if net > 0.0 {
                        format!("Selisih: sisa galian {} m³", fmt(net))
                    } else {
                        format!(
                            "Selisih: kurang galian {} m³ (timbunan lebih besar)",
                            fmt(-net)
                        )
                    },
                );
                if !message.is_empty() {
                    dialog::error(ui, message);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    let (a, p) = dialog::pair_plain(
                        ui,
                        ("+ Stasiun", true),
                        ("Tempel dari Excel (Ctrl V)", true),
                    );
                    add = a;
                    paste = p;
                    let (c, e) = dialog::actions(ui, "Tutup", ("Ekspor Excel", rows.len() >= 2));
                    close = c;
                    export = e;
                });
            },
        );
        if add {
            let n = rows.len();
            rows.push(Station {
                name: format!("STA {}", n),
                dist: if n == 0 { 0.0 } else { 25.0 },
                ..Station::default()
            });
            changed = true;
        }
        if let Some(i) = remove {
            rows.remove(i);
            changed = true;
        }
        if paste {
            *message = "Salin tabel di Excel (4 kolom: Stasiun, Jarak, Galian, Timbunan), lalu tekan Ctrl V di sini".into();
        }
        if changed && let Some(project) = &mut self.project {
            project.takeoff.set_earthwork(&rows);
        }
        if export
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name("galian-timbunan.xlsx")
                .add_filter("Excel", &["xlsx"])
                .save_file()
        {
            let note = match std::fs::write(&path, xlsx::build(&[sheet(&rows)])) {
                Ok(()) => "Galian dan timbunan diekspor".to_owned(),
                Err(e) => format!("Tidak bisa menulis: {e}"),
            };
            self.toast(note, false);
        }
        !(close || response.should_close())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Station> {
        [
            ("STA 0+000", 0.0, 12.4, 0.0),
            ("STA 0+025", 25.0, 9.8, 1.2),
            ("STA 0+050", 25.0, 4.1, 6.5),
            ("STA 0+075", 25.0, 0.0, 11.3),
        ]
        .iter()
        .map(|&(n, d, c, f)| Station {
            name: n.into(),
            dist: d,
            cut: c,
            fill: f,
        })
        .collect()
    }

    #[test]
    fn volumes_match_the_design_example() {
        let (cut, fill) = volumes(&rows());
        assert!((cut - 502.5).abs() < 1e-9 && (fill - 333.75).abs() < 1e-9);
        assert_eq!(fmt(cut - fill), "168,75");
        assert_eq!(fmt(1234.5), "1.234,50");
    }

    #[test]
    fn paste_from_excel_reads_comma_decimals_and_skips_the_header() {
        let text = "Stasiun\tJarak\tGalian\tTimbunan\nSTA 0+000\t—\t12,40\t0,00\nSTA 0+025\t25,00\t9,80\t1,20\n";
        let got = parse_paste(text).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!((got[1].dist, got[1].cut, got[1].fill), (25.0, 9.8, 1.2));
        assert!(parse_paste("a\tb\n").is_err());
        assert!(parse_paste("A\t1\tx\t2\n").is_err());
    }

    #[test]
    fn sheet_has_live_volume_formulas() {
        let s = sheet(&rows());
        assert_eq!(s.rows.len(), 6);
        assert_eq!(s.rows[2][4].f.as_deref(), Some("(C2+C3)/2*B3"));
        assert_eq!(s.rows[5][4].f.as_deref(), Some("SUM(E2:E5)"));
    }
}
