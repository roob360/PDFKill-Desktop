//! RAB dasar: harga satuan per item, subtotal per kelompok, bobot, PPN, dan pembulatan.
//! Aturan mengikuti `PDFKill/src/estimating/rab.js`.

use serde_json::Value;

use crate::takeoff::{Item, Takeoff};
use crate::takeoff_list::group_name;
use crate::xlsx::{Cell, Sheet, Style};

pub fn price_of(item: &Item) -> Option<f64> {
    let price = item.extra.get("price").and_then(Value::as_f64);
    price.filter(|p| p.is_finite() && *p >= 0.0)
}

/// "1.200.000", "1200000", "1.250,50", "1250.5" atau "Rp 5.000"; kosong = `None`.
pub fn parse_price(text: &str) -> Result<Option<f64>, String> {
    let lower = text.to_lowercase();
    let mut s: String = lower
        .replace("rp", "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.is_empty() {
        return Ok(None);
    }
    // Pemisah ribuan hanya bila setiap kelompok sesudahnya tepat tiga angka.
    let grouped = |s: &str, mark: char, decimal: char| {
        let whole = s.split(decimal).next().unwrap_or("");
        let mut parts = whole.split(mark);
        let first = parts.next().unwrap_or("");
        let rest: Vec<&str> = parts.collect();
        (1..=3).contains(&first.len()) && !rest.is_empty() && rest.iter().all(|p| p.len() == 3)
    };
    if grouped(&s, '.', ',') {
        s = s.replace('.', "").replace(',', ".");
    } else if grouped(&s, ',', '.') {
        s = s.replace(',', "");
    } else {
        s = s.replace(',', ".");
    }
    match s.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(Some(v)),
        _ => Err(format!("\"{}\" bukan harga yang sah", text.trim())),
    }
}

/// Dibulatkan ke atas ke kelipatan `step`; 0 atau 1 = tidak dibulatkan.
pub fn round_up(value: f64, step: f64) -> f64 {
    if step <= 1.0 {
        return value;
    }
    let ratio = value / step;
    let near = ratio.round();
    let whole = if (ratio - near).abs() < 1e-9 {
        near
    } else {
        ratio.ceil()
    };
    whole * step
}

/// Rupiah penuh dengan titik ribuan.
pub fn rupiah(value: f64) -> String {
    crate::takeoff::format_number(value.round(), 0)
}

pub struct Row {
    pub name: String,
    pub unit: &'static str,
    /// `None` bila ada ukuran tanpa skala dan belum ada yang terhitung.
    pub volume: Option<f64>,
    pub price: Option<f64>,
}

impl Row {
    pub fn amount(&self) -> Option<f64> {
        Some(self.volume? * self.price?)
    }
}

pub struct Rab {
    /// (nama kelompok, barisnya), urut kelompok tersimpan; tanpa kelompok di akhir.
    pub sections: Vec<(String, Vec<Row>)>,
    pub subtotal: f64,
    pub ppn: f64,
    pub total: f64,
    pub rounded: f64,
    pub missing_price: usize,
}

pub fn build(takeoff: &Takeoff, ppn_percent: f64, step: f64) -> Rab {
    let groups = takeoff.data.groups.iter().map(|g| g.name.clone());
    let mut sections: Vec<(String, Vec<Row>)> = groups
        .chain([String::new()])
        .map(|name| (name, Vec::new()))
        .collect();
    let (mut subtotal, mut missing_price) = (0.0, 0);
    for item in &takeoff.data.items {
        let totals = takeoff.totals(item.id);
        if totals.count == 0 {
            continue;
        }
        let row = Row {
            name: item.name.clone(),
            unit: totals.unit.unwrap_or(item.kind.unit()).label(),
            volume: (totals.count > totals.unscaled).then_some(totals.order),
            price: price_of(item),
        };
        missing_price += usize::from(row.price.is_none());
        subtotal += row.amount().unwrap_or(0.0);
        let group = group_name(takeoff, item);
        let at = sections
            .iter()
            .position(|(name, _)| *name == group)
            .unwrap_or(sections.len() - 1);
        sections[at].1.push(row);
    }
    sections.retain(|(_, rows)| !rows.is_empty());
    let ppn = subtotal * ppn_percent / 100.0;
    let total = subtotal + ppn;
    Rab {
        sections,
        subtotal,
        ppn,
        total,
        rounded: round_up(total, step),
        missing_price,
    }
}

/// Lembar Excel dengan rumus hidup: jumlah = volume x harga, subtotal, PPN, pembulatan.
pub fn sheet(rab: &Rab, ppn_percent: f64, step: f64) -> Sheet {
    let head = [
        "No",
        "Uraian",
        "Volume",
        "Satuan",
        "Harga satuan",
        "Jumlah",
        "Bobot %",
    ];
    let mut rows: Vec<Vec<Cell>> = vec![head.iter().map(|&h| Cell::text(h, Style::Head)).collect()];
    let blank = || Cell::text("", Style::Text);
    let mut subtotal_cells = Vec::new();
    let mut weighted = Vec::new();
    let mut number = 0;
    for (group, list) in &rab.sections {
        if !group.is_empty() {
            let mut row = vec![blank(), Cell::text(group.clone(), Style::TotText)];
            row.extend((0..5).map(|_| blank()));
            rows.push(row);
        }
        let first = rows.len() + 1;
        for item in list {
            number += 1;
            let r = rows.len() + 1;
            let value = |v: Option<f64>| v.map_or_else(blank, |v| Cell::number(v, Style::Dec));
            let amount = Cell::number(item.amount().unwrap_or(0.0), Style::Dec)
                .formula(format!("IF(OR(C{r}=\"\",E{r}=\"\"),0,C{r}*E{r})"));
            weighted.push((r, item.amount().unwrap_or(0.0)));
            rows.push(vec![
                Cell::number(number as f64, Style::No),
                Cell::text(item.name.clone(), Style::Text),
                value(item.volume),
                Cell::text(item.unit, Style::Text),
                value(item.price),
                amount,
                blank(),
            ]);
        }
        let last = rows.len();
        let sum: f64 = list.iter().filter_map(Row::amount).sum();
        let label = if group.is_empty() {
            "Subtotal".to_owned()
        } else {
            format!("Subtotal {group}")
        };
        subtotal_cells.push(format!("F{}", rows.len() + 1));
        rows.push(vec![
            blank(),
            Cell::text(label, Style::TotText),
            blank(),
            blank(),
            blank(),
            Cell::number(sum, Style::Dec).formula(format!("SUM(F{first}:F{last})")),
            blank(),
        ]);
    }
    let total_row = |label: &str, value: f64, formula: String| {
        vec![
            blank(),
            Cell::text(label, Style::TotText),
            blank(),
            blank(),
            blank(),
            Cell::number(value, Style::Dec).formula(formula),
            blank(),
        ]
    };
    let base = rows.len() + 1;
    let sum = if subtotal_cells.is_empty() {
        "0".to_owned()
    } else {
        subtotal_cells.join("+")
    };
    rows.push(total_row("Jumlah", rab.subtotal, sum));
    rows.push(total_row(
        &format!("PPN {ppn_percent}%"),
        rab.ppn,
        format!("F{base}*{ppn_percent}/100"),
    ));
    rows.push(total_row(
        "Total",
        rab.total,
        format!("F{base}+F{}", base + 1),
    ));
    if step > 1.0 {
        rows.push(total_row(
            "Dibulatkan",
            rab.rounded,
            format!("CEILING(F{},{step})", base + 2),
        ));
    }
    for (r, amount) in weighted {
        let share = if rab.subtotal > 0.0 {
            amount / rab.subtotal
        } else {
            0.0
        };
        rows[r - 1][6] =
            Cell::number(share, Style::Pct).formula(format!("IF($F${base}=0,0,F{r}/$F${base})"));
    }
    let end = rows.len();
    Sheet {
        name: "RAB".to_owned(),
        rows,
        widths: vec![6.0, 36.0, 14.0, 9.0, 18.0, 20.0, 10.0],
        head_height: 30.0,
        freeze_columns: 0,
        filter: format!("A1:G{end}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Kind;

    #[test]
    fn prices_rounding_and_totals() {
        for (text, value) in [
            ("1.200.000", 1_200_000.0),
            ("1200000", 1_200_000.0),
            ("1.250,50", 1250.5),
            ("1250.5", 1250.5),
            ("Rp 5.000", 5000.0),
            ("1,200,000", 1_200_000.0),
        ] {
            assert_eq!(parse_price(text).unwrap(), Some(value), "{text}");
        }
        assert_eq!(parse_price("  ").unwrap(), None);
        assert!(parse_price("-5").is_err() && parse_price("abc").is_err());
        assert_eq!(round_up(1001.0, 1000.0), 2000.0);
        assert_eq!(round_up(2000.0, 1000.0), 2000.0);

        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        t.add_measure(c, 0, vec![[1., 1.]], false);
        t.add_measure(c, 0, vec![[9., 9.]], false);
        t.update_item(c, |i| {
            i.extra.insert("price".into(), 500.0.into());
        });
        let rab = build(&t, 11.0, 1000.0);
        assert_eq!(
            (rab.subtotal, rab.ppn, rab.rounded),
            (1000.0, 110.0, 2000.0)
        );
        let out = sheet(&rab, 11.0, 1000.0);
        assert_eq!(
            out.rows[1][5].f.as_deref(),
            Some("IF(OR(C2=\"\",E2=\"\"),0,C2*E2)")
        );
        assert_eq!(
            out.rows.last().unwrap()[5].f.as_deref(),
            Some("CEILING(F6,1000)")
        );
    }
}
