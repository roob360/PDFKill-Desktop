//! Laporan takeoff sebagai PDF A4 baru: rekap item, rincian per bagian, dan RAB bila ada
//! harga. Hanya Helvetica bawaan, jadi tidak ada fon yang ditanam.

use std::fmt::Write as _;

use lopdf::{Document, Object, Stream, dictionary};

use crate::rab;
use crate::takeoff::{Takeoff, format_quantity};
use crate::takeoff_list::{self, View};

const WIDTH: f64 = 595.0;
const HEIGHT: f64 = 842.0;
const EDGE: f64 = 40.0;
const LINE: f64 = 16.0;

pub struct Table {
    pub title: String,
    /// (judul kolom, lebar pt, rata kanan)
    pub columns: Vec<(&'static str, f64, bool)>,
    pub rows: Vec<Vec<String>>,
}

/// Teks sebagai string heksadesimal WinAnsi; huruf di luar jangkauan menjadi "?".
fn hex(text: &str, room: f64, size: f64) -> String {
    let fits = (room / (size * 0.55)).max(1.0) as usize;
    let mut cut: Vec<char> = text.chars().collect();
    if cut.len() > fits {
        cut.truncate(fits.saturating_sub(2));
        cut.extend(['.', '.']);
    }
    cut.iter()
        .map(|&c| match u32::from(c) {
            code @ (0x20..=0x7e | 0xa0..=0xff) => format!("{code:02X}"),
            _ => "3F".to_owned(),
        })
        .collect()
}

/// Lebar angka dan tanda baca Helvetica, untuk meratakan kanan.
fn width(text: &str, size: f64) -> f64 {
    text.chars()
        .map(|c| match c {
            '0'..='9' => 0.556,
            '.' | ',' | ' ' => 0.278,
            _ => 0.55,
        })
        .sum::<f64>()
        * size
}

struct Writer {
    pages: Vec<String>,
    y: f64,
}

impl Writer {
    fn page(&mut self) {
        self.pages.push(String::new());
        self.y = HEIGHT - EDGE;
    }

    /// Pastikan masih ada tempat setinggi `need`; `true` bila pindah halaman.
    fn room(&mut self, need: f64) -> bool {
        let full = self.y - need < EDGE;
        if full {
            self.page();
        }
        full
    }

    fn text(&mut self, x: f64, text: &str, size: f64, bold: bool, room: f64) {
        let font = if bold { "FB" } else { "F" };
        let y = self.y;
        if let Some(page) = self.pages.last_mut() {
            let _ = writeln!(
                page,
                "BT /{font} {size} Tf {x:.2} {y:.2} Td <{}> Tj ET",
                hex(text, room, size)
            );
        }
    }

    fn rule(&mut self) {
        let y = self.y - 4.0;
        if let Some(page) = self.pages.last_mut() {
            let _ = writeln!(
                page,
                "0.6 G 0.5 w {EDGE} {y:.2} m {} {y:.2} l S 0 G",
                WIDTH - EDGE
            );
        }
    }

    fn row(&mut self, table: &Table, cells: &[String], bold: bool) {
        let mut x = EDGE;
        for ((_, wide, right), cell) in table.columns.iter().zip(cells) {
            let at = if *right {
                (x + wide - 6.0 - width(cell, 9.0)).max(x)
            } else {
                x
            };
            self.text(at, cell, 9.0, bold, *wide);
            x += wide;
        }
        self.y -= LINE;
    }

    fn table(&mut self, table: &Table) {
        let head: Vec<String> = table.columns.iter().map(|c| c.0.to_owned()).collect();
        self.room(LINE * 4.0);
        self.text(EDGE, &table.title, 12.0, true, WIDTH - 2.0 * EDGE);
        self.y -= LINE * 1.4;
        self.row(table, &head, true);
        self.y += LINE;
        self.rule();
        self.y -= LINE + 2.0;
        for cells in &table.rows {
            if self.room(LINE) {
                self.row(table, &head, true);
            }
            self.row(table, cells, false);
        }
        self.y -= LINE;
    }
}

pub fn render(title: &str, subtitle: &str, tables: &[Table]) -> Result<Vec<u8>, String> {
    let mut writer = Writer {
        pages: Vec::new(),
        y: 0.0,
    };
    writer.page();
    writer.text(EDGE, title, 16.0, true, WIDTH - 2.0 * EDGE);
    writer.y -= LINE * 1.2;
    writer.text(EDGE, subtitle, 9.0, false, WIDTH - 2.0 * EDGE);
    writer.y -= LINE * 2.0;
    for table in tables {
        writer.table(table);
    }

    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let font = |name: &str| {
        dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name,
            "Encoding" => "WinAnsiEncoding",
        }
    };
    let regular = doc.add_object(font("Helvetica"));
    let bold = doc.add_object(font("Helvetica-Bold"));
    let resources = doc.add_object(dictionary! {
        "Font" => dictionary! { "F" => regular, "FB" => bold },
    });
    let count = writer.pages.len();
    let kids: Vec<Object> = writer
        .pages
        .into_iter()
        .enumerate()
        .map(|(i, mut content)| {
            let label = format!("{} / {count}", i + 1);
            let _ = writeln!(
                content,
                "BT /F 8 Tf {} 22 Td <{}> Tj ET",
                WIDTH - EDGE - width(&label, 8.0),
                hex(&label, 80.0, 8.0)
            );
            let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
            doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages, "Contents" => content,
                "Resources" => resources,
                "MediaBox" => vec![0.into(), 0.into(), (WIDTH as i64).into(), (HEIGHT as i64).into()],
            })
            .into()
        })
        .collect();
    doc.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count as i64 }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Tabel laporan dari takeoff. `ppn` dan `step` untuk RAB.
pub fn takeoff_tables(takeoff: &Takeoff, ppn: f64, step: f64) -> Vec<Table> {
    let mut tables = vec![Table {
        title: "Rekap item".to_owned(),
        columns: vec![
            ("No", 30.0, false),
            ("Item", 215.0, false),
            ("Tipe", 70.0, false),
            ("Kuantitas", 100.0, true),
            ("Dengan sisa", 100.0, true),
        ],
        rows: takeoff
            .data
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let t = takeoff.totals(item.id);
                let unit = t.unit.unwrap_or(item.kind.unit());
                vec![
                    (i + 1).to_string(),
                    item.name.clone(),
                    item.kind.label().to_owned(),
                    format_quantity(t.amount, unit),
                    format_quantity(t.order, unit),
                ]
            })
            .collect(),
    }];
    for (title, view) in [
        ("Rincian per halaman", View::Page),
        ("Rekap per kelompok", View::Group),
        ("Rekap per lokasi", View::Location),
    ] {
        let rows: Vec<Vec<String>> = takeoff_list::sections(takeoff, view)
            .into_iter()
            .flat_map(|section| {
                section
                    .rows
                    .into_iter()
                    .map(move |(_, name, amount, unit)| {
                        vec![section.title.clone(), name, format_quantity(amount, unit)]
                    })
            })
            .collect();
        if !rows.is_empty() {
            tables.push(Table {
                title: title.to_owned(),
                columns: vec![
                    ("Bagian", 170.0, false),
                    ("Item", 245.0, false),
                    ("Kuantitas", 100.0, true),
                ],
                rows,
            });
        }
    }
    let rab = rab::build(takeoff, ppn, step);
    if rab.subtotal > 0.0 {
        let money = |v: Option<f64>| v.map_or(String::new(), rab::rupiah);
        let mut rows = Vec::new();
        for (group, list) in &rab.sections {
            if !group.is_empty() {
                rows.push(vec![group.clone()]);
            }
            for row in list {
                rows.push(vec![
                    row.name.clone(),
                    row.volume
                        .map_or(String::new(), |v| crate::takeoff::format_number(v, 2)),
                    row.unit.to_owned(),
                    money(row.price),
                    money(row.amount()),
                ]);
            }
        }
        let mut total = |label: String, value: f64| {
            rows.push(vec![
                label,
                String::new(),
                String::new(),
                String::new(),
                rab::rupiah(value),
            ]);
        };
        total("Jumlah".into(), rab.subtotal);
        total(format!("PPN {ppn}%"), rab.ppn);
        total("Total".into(), rab.total);
        if step > 1.0 {
            total("Dibulatkan".into(), rab.rounded);
        }
        tables.push(Table {
            title: "Rencana anggaran biaya (Rp)".to_owned(),
            columns: vec![
                ("Uraian", 200.0, false),
                ("Volume", 80.0, true),
                ("Satuan", 45.0, false),
                ("Harga", 90.0, true),
                ("Jumlah", 100.0, true),
            ],
            rows,
        });
    }
    tables
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Kind;

    #[test]
    fn long_reports_break_into_pages() {
        let mut t = Takeoff::default();
        for _ in 0..80 {
            let id = t.add_item(Kind::Count);
            t.add_measure(id, 0, vec![[1., 1.]], false);
        }
        let tables = takeoff_tables(&t, 11.0, 0.0);
        let bytes = render("Laporan", "uji", &tables).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        assert!(doc.get_pages().len() >= 3);
    }
}
