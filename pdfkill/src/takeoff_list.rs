//! Ringkasan takeoff per halaman, kelompok, dan lokasi; pencarian item; dan CSV.
//! Dipakai panel kanan dan ekspor, jadi angkanya selalu sama.

use std::collections::BTreeMap;

use crate::takeoff::{Item, Measure, Takeoff, Unit, format_number};
use crate::takeoff_more;

/// Cara daftar takeoff ditampilkan di panel.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum View {
    #[default]
    Item,
    Page,
    Group,
    Location,
    /// Daftar ukuran satu per satu (tidak punya ringkasan).
    Measures,
}

pub struct Section {
    pub title: String,
    /// (id item, nama, kuantitas akhir, satuan)
    pub rows: Vec<(u64, String, f64, Unit)>,
}

impl Section {
    /// Jumlah per satuan; satuan berbeda tidak pernah dicampur.
    pub fn totals(&self) -> BTreeMap<Unit, f64> {
        let mut sum = BTreeMap::new();
        for (_, _, amount, unit) in &self.rows {
            *sum.entry(*unit).or_insert(0.0) += amount;
        }
        sum
    }
}

fn rows(takeoff: &Takeoff, keep: impl Fn(&Measure) -> bool) -> Vec<(u64, String, f64, Unit)> {
    takeoff
        .data
        .items
        .iter()
        .filter_map(|item| {
            let t = takeoff.totals_where(item.id, &keep);
            let unit = t.unit.unwrap_or(item.kind.unit());
            // Item tanpa pengukuran di bagian ini tidak membuat baris "0".
            (t.count > t.unscaled).then(|| (item.id, item.name.clone(), t.amount, unit))
        })
        .collect()
}

pub fn group_name(takeoff: &Takeoff, item: &Item) -> String {
    let group = item
        .group_id
        .and_then(|id| takeoff.data.groups.iter().find(|g| g.id == id));
    group.map_or(String::new(), |g| g.name.clone())
}

pub fn sections(takeoff: &Takeoff, view: View) -> Vec<Section> {
    match view {
        View::Item | View::Measures => Vec::new(),
        View::Page => {
            let mut pages: Vec<usize> = takeoff.data.measures.iter().map(|m| m.page).collect();
            pages.sort_unstable();
            pages.dedup();
            pages
                .into_iter()
                .map(|page| Section {
                    title: format!("Halaman {}", page + 1),
                    rows: rows(takeoff, |m| m.page == page),
                })
                .collect()
        }
        View::Group => {
            let groups = takeoff.data.groups.iter();
            let names = groups.map(|g| (Some(g.id), g.name.clone()));
            names
                .chain([(None, "Tanpa kelompok".to_owned())])
                .map(|(id, title)| {
                    let member = |m: &Measure| {
                        let group = takeoff.item(m.item_id).and_then(|i| i.group_id);
                        let known =
                            group.filter(|g| takeoff.data.groups.iter().any(|x| x.id == *g));
                        known == id
                    };
                    Section {
                        title,
                        rows: rows(takeoff, member),
                    }
                })
                .filter(|s| !s.rows.is_empty())
                .collect()
        }
        View::Location => {
            // "Lantai 1" dan "lantai  1" satu lokasi; ejaan pertama yang ditampilkan.
            let key = |text: &str| {
                let words: Vec<&str> = text.split_whitespace().collect();
                words.join(" ").to_lowercase()
            };
            let mut places: Vec<(String, String)> = Vec::new();
            for m in &takeoff.data.measures {
                let name = takeoff.location_of(m);
                if !places.iter().any(|(k, _)| *k == key(name)) {
                    places.push((key(name), name.to_owned()));
                }
            }
            places
                .into_iter()
                .map(|(wanted, name)| Section {
                    title: if name.is_empty() {
                        "Tanpa lokasi".to_owned()
                    } else {
                        name
                    },
                    rows: rows(takeoff, |m| key(takeoff.location_of(m)) == wanted),
                })
                .filter(|s| !s.rows.is_empty())
                .collect()
        }
    }
}

/// Semua kata kueri harus ada di nama, jenis, kelompok, atau lokasi item.
pub fn matches(takeoff: &Takeoff, item: &Item, query: &str) -> bool {
    let location = item.extra.get("location").and_then(|v| v.as_str());
    let text = format!(
        "{} {} {} {}",
        item.name,
        item.kind.label(),
        group_name(takeoff, item),
        location.unwrap_or("")
    )
    .to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| text.contains(word))
}

fn cell(text: &str) -> String {
    // Teks yang diawali tanda rumus dibaca Excel sebagai rumus; angka negatif tetap angka.
    let formula = text.starts_with(['=', '+', '@', '\t', '\r'])
        || (text.starts_with('-') && text.replace(',', ".").parse::<f64>().is_err());
    let guard = if formula { "'" } else { "" };
    format!("\"{guard}{}\"", text.replace('"', "\"\""))
}

fn line(cells: &[String]) -> String {
    cells.iter().map(|c| cell(c)).collect::<Vec<_>>().join(";")
}

/// Angka metrik tanpa titik ribuan, koma desimal.
fn number(value: f64) -> String {
    format_number(value, 3).replace('.', "")
}

fn optional(value: Option<f64>) -> String {
    value.map_or(String::new(), number)
}

/// CSV untuk Excel regional Indonesia: pemisah ';', koma desimal, diawali BOM.
pub fn csv(takeoff: &Takeoff) -> String {
    let head = |names: &[&str]| line(&names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>());
    let mut out = vec![head(&[
        "No",
        "Kelompok",
        "Item",
        "Tipe",
        "Lokasi",
        "Satuan",
        "Kotor",
        "Deduct",
        "Bersih",
        "Luas dinding (m²)",
        "Volume (m³)",
        "Keliling (m)",
        "Waste (%)",
        "Kuantitas akhir",
        "Satuan akhir",
        "Kuantitas + waste",
        "Jumlah pengukuran",
        "Tanpa skala",
    ])];
    for (i, item) in takeoff.data.items.iter().enumerate() {
        let t = takeoff.totals(item.id);
        let location = item.extra.get("location").and_then(|v| v.as_str());
        out.push(line(&[
            (i + 1).to_string(),
            group_name(takeoff, item),
            item.name.clone(),
            item.kind.label().to_owned(),
            location.unwrap_or("").to_owned(),
            item.kind.unit().label().to_owned(),
            number(t.gross),
            number(t.deduct),
            number(t.value),
            optional(t.wall_area),
            optional(t.volume),
            optional(t.perimeter),
            number(item.waste.unwrap_or(0.0)),
            number(t.amount),
            t.unit.unwrap_or(item.kind.unit()).label().to_owned(),
            number(t.order),
            t.count.to_string(),
            t.unscaled.to_string(),
        ]));
    }
    for (title, view) in [
        ("Rincian per halaman", View::Page),
        ("Rekap per kelompok", View::Group),
        ("Rekap per lokasi", View::Location),
    ] {
        out.push(String::new());
        out.push(head(&[title]));
        out.push(head(&["Bagian", "Item", "Kuantitas", "Satuan"]));
        for section in sections(takeoff, view) {
            for (_, name, amount, unit) in section.rows {
                out.push(line(&[
                    section.title.clone(),
                    name,
                    number(amount),
                    unit.label().to_owned(),
                ]));
            }
        }
    }
    let parts: Vec<_> = takeoff
        .data
        .items
        .iter()
        .flat_map(|item| {
            let amount = takeoff.totals(item.id).amount;
            takeoff_more::components(item)
                .into_iter()
                .map(move |c| (item.name.clone(), c, amount))
        })
        .collect();
    if !parts.is_empty() {
        out.push(String::new());
        out.push(head(&["Komponen"]));
        out.push(head(&[
            "Item",
            "Komponen",
            "Satuan",
            "Koefisien",
            "Kuantitas",
        ]));
        for (item, c, amount) in parts {
            out.push(line(&[
                item,
                c.name,
                c.unit,
                number(c.coef),
                number(amount * c.coef),
            ]));
        }
    }
    format!("\u{feff}{}\r\n", out.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Kind;

    #[test]
    fn sections_search_and_csv() {
        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        t.add_measure(c, 0, vec![[1., 1.]], false);
        t.add_measure(c, 1, vec![[2., 2.]], false);
        let g = t.add_group("Pondasi");
        t.update_item(c, |i| {
            i.name = "=1+1".into();
            i.group_id = Some(g);
            i.extra.insert("location".into(), "Lantai 2".into());
        });

        let pages = sections(&t, View::Page);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].totals()[&Unit::Each], 1.0);
        assert_eq!(sections(&t, View::Group)[0].title, "Pondasi");
        assert_eq!(sections(&t, View::Location)[0].title, "Lantai 2");

        let item = t.item(c).unwrap();
        assert!(matches(&t, item, "pondasi lantai"));
        assert!(!matches(&t, item, "atap"));

        let text = csv(&t);
        assert!(text.contains("\"'=1+1\""));
        assert!(text.starts_with('\u{feff}'));
    }
}
