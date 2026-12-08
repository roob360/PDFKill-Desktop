//! Rekap ke Excel untuk Progres dan Takeoff.
//!
//! Lembar progres sama dengan `PDFKill/src/progress/xlsx.js`:
//! Ringkasan, satu lembar per halaman bertahap, Rekap per tanggal, dan Daftar.

use std::collections::BTreeSet;
use std::path::Path;

use crate::progress::{self, ColorMode, Marker, Progress, Shape, is_iso_date};
use crate::takeoff::{Takeoff, distance};
use crate::takeoff_list::{self, View};
use crate::viewer::Viewer;
use crate::xlsx::{self, Cell, Sheet, Style, column};

/// Nomor seri Excel (hari sejak 30 Desember 1899).
fn serial(iso: &str) -> f64 {
    (progress::day_number(iso) + 25_569) as f64
}

fn date_of(m: &Marker) -> Option<&str> {
    m.date.as_deref().filter(|d| is_iso_date(d))
}

/// Panjang menurut hitungan Excel (satuan UTF-16).
fn length(text: &str) -> f64 {
    text.encode_utf16().count() as f64
}

/// Lebar kolom yang memuat teks terpanjang, dibatasi.
fn fit<'a>(texts: impl Iterator<Item = &'a str>, min: f64, max: f64) -> f64 {
    let longest = texts.map(length).fold(0.0, f64::max);
    ((longest * 1.1).ceil() + 2.0).clamp(min, max)
}

fn head(names: &[&str]) -> Vec<Cell> {
    names.iter().map(|&n| Cell::text(n, Style::Head)).collect()
}

/// Nomor urut berumus: tetap urut saat difilter, kosong bila barisnya belum terisi.
fn number(n: usize, row: usize) -> Cell {
    Cell::number(n as f64, Style::No)
        .formula(format!("IF(B{row}=\"\",\"\",SUBTOTAL(103,$B$2:B{row}))"))
}

fn int(v: usize) -> Cell {
    Cell::number(v as f64, Style::Int)
}

fn total(text: &str) -> Cell {
    Cell::text(text, Style::TotText)
}

/// Nama lembar kerja yang sah (maks 31 huruf) dan tidak kembar.
fn sheet_name(page: usize, work: &str, used: &mut BTreeSet<String>) -> String {
    let raw = format!("Hal {} {work}", page + 1).replace(['[', ']', ':', '*', '?', '/', '\\'], " ");
    let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut = |n: usize| clean.chars().take(n).collect::<String>();
    let mut name = cut(31);
    let mut k = 2;
    while used.contains(&name.to_lowercase()) {
        let suffix = format!(" ({k})");
        k += 1;
        name = cut(31 - suffix.len()) + &suffix;
    }
    used.insert(name.to_lowercase());
    name
}

struct Staged {
    page: usize,
    work: String,
    elements: usize,
    pending: usize,
    average: f64,
    done_column: String,
    percent_column: String,
    name: String,
}

fn staged_sheet(
    page: usize,
    sheet: &progress::Sheet,
    items: &[&Marker],
    name: String,
) -> (Sheet, Staged) {
    let (stages, count) = (sheet.stages.len(), items.len());
    let last = count + 1;
    let last_stage = column(2 + stages);
    let done_column = column(3 + stages);
    let percent_column = column(4 + stages);
    let done = |m: &Marker, id: &str| m.st.get(id).filter(|d| is_iso_date(d)).cloned();

    let mut titles = vec!["No", "Elemen", "Bentuk"];
    let weighted = sheet.weighted();
    let total_weight: f64 = sheet.stages.iter().map(|s| s.weight()).sum();
    let heads: Vec<String> = sheet
        .stages
        .iter()
        .map(|s| {
            if weighted {
                format!("{} ({:.0}%)", s.name, s.weight() / total_weight * 100.0)
            } else {
                s.name.clone()
            }
        })
        .collect();
    titles.extend(heads.iter().map(String::as_str));
    titles.extend(["Tahap selesai", "Progres"]);
    let mut rows = vec![head(&titles)];
    let mut sum = 0.0;
    for (i, m) in items.iter().enumerate() {
        let r = i + 2;
        let finished = sheet
            .stages
            .iter()
            .filter(|s| done(m, &s.id).is_some())
            .count();
        let share = sheet.share(&m.st);
        sum += share;
        let mut row = vec![
            number(i + 1, r),
            Cell::text(m.name(), Style::Text),
            Cell::text(m.shape.name(), Style::Text),
        ];
        row.extend(sheet.stages.iter().map(|s| match done(m, &s.id) {
            Some(date) => Cell::number(serial(&date), Style::Date),
            None => Cell::text("", Style::Date),
        }));
        row.push(int(finished).formula(format!("COUNT(D{r}:{last_stage}{r})")));
        // Bobot tak sama: jumlah bobot sel bertanggal dibagi jumlah bobot, tetap rumus hidup.
        let formula = if weighted {
            let parts: Vec<String> = sheet
                .stages
                .iter()
                .enumerate()
                .map(|(j, s)| format!("IF(ISNUMBER({}{r}),{},0)", column(3 + j), s.weight()))
                .collect();
            format!("({})/{}", parts.join("+"), total_weight)
        } else {
            format!("{done_column}{r}/COLUMNS($D{r}:${last_stage}{r})")
        };
        row.push(Cell::number(share, Style::Pct).formula(formula));
        rows.push(row);
    }

    let average = if count > 0 { sum / count as f64 } else { 0.0 };
    let mut totals = vec![total(""), total("Total"), total("")];
    let mut all_done = 0;
    for (j, stage) in sheet.stages.iter().enumerate() {
        let n = items
            .iter()
            .filter(|m| done(m, &stage.id).is_some())
            .count();
        all_done += n;
        let c = column(3 + j);
        totals
            .push(Cell::number(n as f64, Style::TotInt).formula(format!("COUNT({c}2:{c}{last})")));
    }
    totals.push(
        Cell::number(all_done as f64, Style::TotInt)
            .formula(format!("SUM({done_column}2:{done_column}{last})")),
    );
    totals.push(
        Cell::number(average, Style::TotPct)
            .formula(format!("AVERAGE({percent_column}2:{percent_column}{last})")),
    );
    rows.push(totals);

    // Satu lebar untuk semua kolom tahap.
    let stage_width = sheet
        .stages
        .iter()
        .map(|s| ((length(&s.name) * 0.55).round() + 5.0).clamp(15.0, 23.0))
        .fold(15.0, f64::max);
    let names: Vec<String> = items.iter().map(|m| m.name()).collect();
    let mut widths = vec![6.0, fit(names.iter().map(String::as_str), 16.0, 40.0), 10.0];
    widths.extend(std::iter::repeat_n(stage_width, stages));
    widths.extend([13.0, 12.0]);
    // Nama panjang dibungkus: 15 pt per baris, minimal dua baris.
    let lines = titles
        .iter()
        .zip(&widths)
        .map(|(t, w)| (length(t) * 1.1 / (w - 1.0).max(1.0)).ceil())
        .fold(2.0, f64::max);
    let pending = items
        .iter()
        .filter(|m| !sheet.stages.iter().any(|s| done(m, &s.id).is_some()))
        .count();
    let summary = Staged {
        page,
        work: sheet.work.clone(),
        elements: count,
        pending,
        average,
        done_column,
        percent_column: percent_column.clone(),
        name: name.clone(),
    };
    let built = Sheet {
        name,
        rows,
        widths,
        head_height: 15.0 * lines + 4.0,
        freeze_columns: 2,
        filter: format!("A1:{percent_column}{last}"),
    };
    (built, summary)
}

fn plain(name: &str, rows: Vec<Vec<Cell>>, widths: Vec<f64>, filter: String) -> Sheet {
    Sheet {
        name: name.to_owned(),
        rows,
        widths,
        head_height: 30.0,
        freeze_columns: 0,
        filter,
    }
}

/// Progres periode: minggu (Senin sampai `today`) dibanding akhir minggu sebelumnya, per lembar
/// bertahap, dengan tahap yang bertambah.
fn weekly(progress: &Progress, pages: &[usize], today: &str) -> Sheet {
    let monday = ColorMode::Week.group(today);
    let day = |iso: &str| format!("{}/{}", &iso[8..10], &iso[5..7]);
    let before_title = format!("Sebelum {}", day(&monday));
    let after_title = format!("Sampai {}", day(today));
    let mut rows = vec![head(&[
        "No",
        "Halaman",
        "Pekerjaan",
        "Elemen",
        &before_title,
        &after_title,
        "Bertambah",
        "Tahap selesai periode ini",
    ])];
    let mut added_texts = Vec::new();
    for &page in pages {
        let Some(sheet) = progress.sheet(page) else {
            continue;
        };
        let here: Vec<&Marker> = progress
            .data
            .items
            .iter()
            .filter(|m| m.page == page)
            .collect();
        let average = |keep: &dyn Fn(&str) -> bool| {
            let sum: f64 = here
                .iter()
                .map(|m| {
                    let mut st = m.st.clone();
                    st.retain(|_, date| keep(date));
                    sheet.share(&st)
                })
                .sum();
            sum / here.len().max(1) as f64
        };
        let before = average(&|date| date < monday.as_str());
        let after = average(&|date| date <= today);
        let added: Vec<String> = sheet
            .stages
            .iter()
            .filter_map(|stage| {
                let n = here
                    .iter()
                    .filter_map(|m| m.st.get(&stage.id))
                    .filter(|d| d.as_str() >= monday.as_str() && d.as_str() <= today)
                    .count();
                (n > 0).then(|| format!("{} {n}", stage.name))
            })
            .collect();
        added_texts.push(added.join(", "));
        let r = rows.len() + 1;
        rows.push(vec![
            number(r - 1, r),
            Cell::number((page + 1) as f64, Style::No),
            Cell::text(sheet.work.clone(), Style::Text),
            int(here.len()),
            Cell::number(before, Style::Pct),
            Cell::number(after, Style::Pct),
            Cell::number(after - before, Style::Pct).formula(format!("F{r}-E{r}")),
            Cell::text(added.join(", "), Style::Text),
        ]);
    }
    let end = rows.len().max(2);
    let width = fit(added_texts.iter().map(String::as_str), 28.0, 60.0);
    plain(
        "Mingguan",
        rows,
        vec![6.0, 10.0, 24.0, 10.0, 16.0, 16.0, 13.0, width],
        format!("A1:H{end}"),
    )
}

/// (elemen, panjang m, luas m², tanpa skala) per (pekerjaan, urutan tahap, nama tahap).
type Volumes = std::collections::BTreeMap<(String, usize, String), (usize, f64, f64, usize)>;

/// Volume selesai per pekerjaan dan tahap: jumlah elemen, panjang garis (m), luas area (m²).
/// Elemen di halaman tanpa skala dihitung jumlahnya saja dan ditandai. `None` bila belum ada.
fn volume_sheet(progress: &Progress, takeoff: &Takeoff) -> Option<Sheet> {
    let mut totals = Volumes::new();
    for m in &progress.data.items {
        let Some(sheet) = progress.sheet(m.page) else {
            continue;
        };
        let scale = takeoff.scale_of(m.page);
        for (order, stage) in sheet.stages.iter().enumerate() {
            if !m.st.contains_key(&stage.id) {
                continue;
            }
            let row = totals
                .entry((sheet.work.clone(), order, stage.name.clone()))
                .or_default();
            row.0 += 1;
            match (m.shape, scale) {
                (Shape::Point, _) => {}
                (_, None) => row.3 += 1,
                (Shape::Line, Some(s)) => {
                    row.1 += m.pts.windows(2).map(|w| distance(w[0], w[1])).sum::<f64>() * s;
                }
                (Shape::Poly, Some(s)) => {
                    let next = m.pts.iter().cycle().skip(1);
                    let twice: f64 = m
                        .pts
                        .iter()
                        .zip(next)
                        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                        .sum();
                    row.2 += twice.abs() / 2.0 * s * s;
                }
            }
        }
    }
    if totals.is_empty() {
        return None;
    }
    let mut rows = vec![head(&[
        "No",
        "Pekerjaan",
        "Tahap",
        "Elemen",
        "Panjang (m)",
        "Luas (m²)",
        "Tanpa skala",
    ])];
    for ((work, _, stage), (count, length, area, unscaled)) in totals {
        let r = rows.len() + 1;
        rows.push(vec![
            number(r - 1, r),
            Cell::text(work, Style::Text),
            Cell::text(stage, Style::Text),
            int(count),
            Cell::number(length, Style::Dec),
            Cell::number(area, Style::Dec),
            int(unscaled),
        ]);
    }
    let end = rows.len();
    Some(plain(
        "Volume",
        rows,
        vec![6.0, 24.0, 24.0, 10.0, 15.0, 13.0, 15.0],
        format!("A1:G{end}"),
    ))
}

pub fn progress_sheets(progress: &Progress) -> Vec<Sheet> {
    let items = &progress.data.items;
    let mut dated: Vec<(&str, &Marker)> = items
        .iter()
        .filter_map(|m| date_of(m).map(|d| (d, m)))
        .collect();
    dated.sort_by(|a, b| (a.0, a.1.page, a.1.id).cmp(&(b.0, b.1.page, b.1.id)));
    let dates: BTreeSet<&str> = dated.iter().map(|d| d.0).collect();
    let count = dated.len();

    // Daftar: satu baris per penanda bertanggal.
    let mut rows = vec![head(&["No", "Halaman", "Bentuk", "Label", "Tanggal"])];
    for (i, (date, m)) in dated.iter().enumerate() {
        rows.push(vec![
            number(i + 1, i + 2),
            Cell::number((m.page + 1) as f64, Style::No),
            Cell::text(m.shape.name(), Style::Text),
            Cell::text(m.label.clone().unwrap_or_default(), Style::Text),
            Cell::number(serial(date), Style::Date),
        ]);
    }
    let labels = dated.iter().filter_map(|(_, m)| m.label.as_deref());
    let list = plain(
        "Daftar",
        rows,
        vec![6.0, 10.0, 10.0, fit(labels, 22.0, 40.0), 12.0],
        format!("A1:E{}", (count + 1).max(2)),
    );

    // Rekap per tanggal, dihitung dari Daftar.
    let of = |date: Option<&str>, shape: Shape| {
        dated
            .iter()
            .filter(|(d, m)| date.is_none_or(|date| *d == date) && m.shape == shape)
            .count()
    };
    let mut rows = vec![head(&[
        "No",
        "Tanggal",
        "Titik",
        "Garis",
        "Area",
        "Jumlah",
        "Kumulatif",
    ])];
    let mut running = 0;
    for (i, date) in dates.iter().enumerate() {
        let r = i + 2;
        let parts = [Shape::Point, Shape::Line, Shape::Poly].map(|s| (s, of(Some(date), s)));
        let sum: usize = parts.iter().map(|p| p.1).sum();
        running += sum;
        let mut row = vec![number(i + 1, r), Cell::number(serial(date), Style::Date)];
        row.extend(parts.map(|(shape, n)| {
            int(n).formula(format!(
                "COUNTIFS(Daftar!$E:$E,B{r},Daftar!$C:$C,\"{}\")",
                shape.name()
            ))
        }));
        row.push(int(sum).formula(format!("C{r}+D{r}+E{r}")));
        row.push(int(running).formula(format!("SUM($F$2:F{r})")));
        rows.push(row);
    }
    let last = dates.len() + 1;
    let sum = |n: usize, c: &str| {
        Cell::number(n as f64, Style::TotInt).formula(format!("SUM({c}2:{c}{last})"))
    };
    rows.push(vec![
        total(""),
        total("Total"),
        sum(of(None, Shape::Point), "C"),
        sum(of(None, Shape::Line), "D"),
        sum(of(None, Shape::Poly), "E"),
        sum(count, "F"),
        total(""),
    ]);
    let recap = plain(
        "Rekap",
        rows,
        vec![6.0, 12.0, 10.0, 10.0, 10.0, 10.0, 12.0],
        format!("A1:G{last}"),
    );

    // Satu lembar per halaman bertahap yang ada elemennya.
    let mut used: BTreeSet<String> = ["rekap", "daftar", "ringkasan", "mingguan", "volume"]
        .map(str::to_owned)
        .into();
    let mut pages: Vec<usize> = progress
        .data
        .sheets
        .keys()
        .filter_map(|k| k.parse().ok())
        .collect();
    pages.sort_unstable();
    let mut staged = Vec::new();
    for page in pages {
        let Some(sheet) = progress.sheet(page).filter(|s| !s.stages.is_empty()) else {
            continue;
        };
        let mut here: Vec<&Marker> = items.iter().filter(|m| m.page == page).collect();
        if here.is_empty() {
            continue;
        }
        here.sort_by_key(|m| m.id);
        let name = sheet_name(page, &sheet.work, &mut used);
        staged.push(staged_sheet(page, sheet, &here, name));
    }
    if staged.is_empty() {
        return vec![recap, list];
    }

    // Ringkasan mengacu ke lembar bertahap.
    let mut rows = vec![head(&[
        "No",
        "Halaman",
        "Pekerjaan",
        "Elemen",
        "Belum bertahap",
        "Progres rata-rata",
    ])];
    for (i, (_, s)) in staged.iter().enumerate() {
        let quoted = format!("'{}'", s.name.replace('\'', "''"));
        let end = s.elements + 1;
        rows.push(vec![
            number(i + 1, i + 2),
            Cell::number((s.page + 1) as f64, Style::No),
            Cell::text(s.work.clone(), Style::Text),
            int(s.elements).formula(format!("COUNTA({quoted}!B2:B{end})")),
            int(s.pending).formula(format!(
                "COUNTIF({quoted}!{c}2:{c}{end},0)",
                c = s.done_column
            )),
            Cell::number(s.average, Style::Pct).formula(format!(
                "AVERAGE({quoted}!{c}2:{c}{end})",
                c = s.percent_column
            )),
        ]);
    }
    let end = staged.len() + 1;
    let elements: usize = staged.iter().map(|(_, s)| s.elements).sum();
    let pending: usize = staged.iter().map(|(_, s)| s.pending).sum();
    let weighted = staged
        .iter()
        .map(|(_, s)| s.average * s.elements as f64)
        .sum::<f64>()
        / elements.max(1) as f64;
    rows.push(vec![
        total(""),
        total("Total"),
        total(""),
        Cell::number(elements as f64, Style::TotInt).formula(format!("SUM(D2:D{end})")),
        Cell::number(pending as f64, Style::TotInt).formula(format!("SUM(E2:E{end})")),
        Cell::number(weighted, Style::TotPct).formula(format!(
            "IF(SUM(D2:D{end})=0,0,SUMPRODUCT(D2:D{end},F2:F{end})/SUM(D2:D{end}))"
        )),
    ]);
    let works = staged.iter().map(|(_, s)| s.work.as_str());
    let summary = plain(
        "Ringkasan",
        rows,
        vec![6.0, 10.0, fit(works, 22.0, 40.0), 10.0, 16.0, 18.0],
        format!("A1:F{end}"),
    );

    let staged_pages: Vec<usize> = staged.iter().map(|(_, s)| s.page).collect();
    let today = crate::project::iso_time(std::time::SystemTime::now());
    let mut sheets = vec![summary, weekly(progress, &staged_pages, &today[..10])];
    sheets.extend(staged.into_iter().map(|(sheet, _)| sheet));
    sheets.extend([recap, list]);
    sheets
}

/// Rekap per item dan daftar tiap ukuran. Kotor dan deduct dijumlah dari daftar ukuran.
pub fn takeoff_sheets(takeoff: &Takeoff) -> Vec<Sheet> {
    let measures = &takeoff.data.measures;
    let mut rows = vec![head(&[
        "No",
        "Item",
        "Halaman",
        "Kuantitas",
        "Deduct",
        "Satuan",
    ])];
    for m in measures {
        let Some(item) = takeoff.item(m.item_id) else {
            continue;
        };
        let quantity = takeoff.quantity(m);
        rows.push(vec![
            number(rows.len(), rows.len() + 1),
            Cell::text(item.name.clone(), Style::Text),
            Cell::number((m.page + 1) as f64, Style::No),
            quantity.map_or_else(
                || Cell::text("tanpa skala", Style::Text),
                |q| Cell::number(q, Style::Dec),
            ),
            Cell::text(if m.deduct { "ya" } else { "" }, Style::Text),
            Cell::text(item.kind.unit().label(), Style::Text),
        ]);
    }
    let end = rows.len().max(2);
    let list = plain(
        "Ukuran",
        rows,
        vec![
            6.0,
            fit(
                takeoff.data.items.iter().map(|i| i.name.as_str()),
                20.0,
                40.0,
            ),
            10.0,
            14.0,
            9.0,
            9.0,
        ],
        format!("A1:F{end}"),
    );

    let mut rows = vec![head(&[
        "No",
        "Item",
        "Tipe",
        "Satuan",
        "Kotor",
        "Deduct",
        "Bersih",
        "Kuantitas akhir",
        "Satuan akhir",
        "Kuantitas + sisa",
        "Jumlah ukuran",
        "Tanpa skala",
    ])];
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0);
    for (i, item) in takeoff.data.items.iter().enumerate() {
        let r = i + 2;
        let t = takeoff.totals(item.id);
        let from_list = |value: f64, deduct: &str| {
            let sum: f64 = measures
                .iter()
                .filter(|m| m.item_id == item.id && m.deduct == (deduct == "ya"))
                .filter_map(|m| takeoff.quantity(m))
                .sum();
            let cell = Cell::number(value, Style::Dec);
            // Rumus hanya dipakai bila memang menghasilkan angka yang sama.
            if same(sum, value) {
                cell.formula(format!(
                    "SUMIFS(Ukuran!$D:$D,Ukuran!$B:$B,B{r},Ukuran!$E:$E,\"{deduct}\")"
                ))
            } else {
                cell
            }
        };
        let net = Cell::number(t.value, Style::Dec);
        let net = if same(t.gross - t.deduct, t.value) {
            net.formula(format!("E{r}-F{r}"))
        } else {
            net
        };
        rows.push(vec![
            number(i + 1, r),
            Cell::text(item.name.clone(), Style::Text),
            Cell::text(item.kind.label(), Style::Text),
            Cell::text(item.kind.unit().label(), Style::Text),
            from_list(t.gross, ""),
            from_list(t.deduct, "ya"),
            net,
            Cell::number(t.amount, Style::Dec),
            Cell::text(t.unit.map_or("", |u| u.label()), Style::Text),
            Cell::number(t.order, Style::Dec),
            int(t.count),
            int(t.unscaled),
        ]);
    }
    let end = rows.len().max(2);
    let recap = plain(
        "Rekap",
        rows,
        vec![
            6.0,
            fit(
                takeoff.data.items.iter().map(|i| i.name.as_str()),
                20.0,
                40.0,
            ),
            12.0,
            9.0,
            12.0,
            12.0,
            12.0,
            16.0,
            13.0,
            16.0,
            14.0,
            12.0,
        ],
        format!("A1:L{end}"),
    );
    let mut sheets = vec![recap, list];
    sheets.extend(
        [
            ("Per halaman", View::Page),
            ("Per kelompok", View::Group),
            ("Per lokasi", View::Location),
        ]
        .into_iter()
        .filter_map(|(name, view)| section_sheet(takeoff, name, view)),
    );
    sheets
}

/// Rincian per bagian; `None` bila tidak ada pembagian yang berarti.
fn section_sheet(takeoff: &Takeoff, name: &str, view: View) -> Option<Sheet> {
    let sections = takeoff_list::sections(takeoff, view);
    let meaningful = match view {
        View::Group => !takeoff.data.groups.is_empty(),
        View::Location => takeoff
            .data
            .measures
            .iter()
            .any(|m| !takeoff.location_of(m).is_empty()),
        _ => true,
    };
    if sections.is_empty() || !meaningful {
        return None;
    }
    let mut rows = vec![head(&["Bagian", "Item", "Kuantitas", "Satuan"])];
    for section in sections {
        for (_, item, amount, unit) in &section.rows {
            rows.push(vec![
                Cell::text(section.title.clone(), Style::Text),
                Cell::text(item.clone(), Style::Text),
                Cell::number(*amount, Style::Dec),
                Cell::text(unit.label(), Style::Text),
            ]);
        }
    }
    let end = rows.len();
    Some(plain(
        name,
        rows,
        vec![24.0, 34.0, 16.0, 10.0],
        format!("A1:D{end}"),
    ))
}

thread_local! {
    static PATTERN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Pola nama berkas ekspor; kosong = bawaan.
pub fn set_name_pattern(pattern: &str) {
    PATTERN.with_borrow_mut(|p| pattern.clone_into(p));
}

/// Judul dokumen: tanpa akhiran buatan aplikasi, lalu bagian setelah " - " terakhir.
fn title_of(stem: &str) -> &str {
    const ADDED: [&str; 9] = [
        "diratakan",
        "disisipi",
        "progres",
        "takeoff",
        "titik",
        "mapping-uji",
        "mapping uji",
        "rab",
        "markup",
    ];
    let mut title = stem.trim();
    loop {
        let mut cut = title.trim_end_matches([' ', '-', '_']);
        // Tanggal ISO di ujung.
        if let Some((rest, date)) = cut.split_at_checked(cut.len().saturating_sub(10))
            && date.len() == 10
            && date.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            })
        {
            cut = rest;
        }
        for word in ADDED {
            let start = cut.len().saturating_sub(word.len());
            if cut
                .get(start..)
                .is_some_and(|end| end.eq_ignore_ascii_case(word))
                && cut[..start].ends_with([' ', '-', '_'])
            {
                cut = &cut[..start];
                break;
            }
        }
        let cut = cut.trim_end_matches([' ', '-', '_']);
        if cut.len() == title.len() || cut.is_empty() {
            break;
        }
        title = cut;
    }
    title
        .rsplit_once(" - ")
        .map_or(title, |(_, last)| last.trim())
}

/// Nama bawaan berkas ekspor: "<judul> - <Jenis> <tanggal>".
pub fn export_name(document: &str, kind: &str, extension: &str) -> String {
    let stem = Path::new(document)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let today = crate::project::iso_time(std::time::SystemTime::now());
    let today = &today[..10];
    let pattern = PATTERN.with_borrow(Clone::clone);
    if !pattern.is_empty() {
        let name = pattern
            .replace("{nama}", &stem)
            .replace("{jenis}", kind)
            .replace("{tanggal}", today);
        // Tanda yang dilarang Windows di nama berkas.
        let clean = name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "-");
        return format!("{clean}.{extension}");
    }
    let mut label = kind.replace('-', " ");
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let label = if label == "Rab" { "RAB".into() } else { label };
    format!("{} - {label} {today}.{extension}", title_of(&stem))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Report {
    Takeoff,
    Progress,
}

impl Viewer {
    /// Susun rekap dan tulis ke `path`. Dipakai tombol dan perintah.
    pub(crate) fn export_report(&mut self, report: Report, path: &Path) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let sheets = match report {
            Report::Takeoff if project.takeoff.data.items.is_empty() => {
                return Err("Belum ada item takeoff".into());
            }
            Report::Takeoff => takeoff_sheets(&project.takeoff),
            Report::Progress if project.progress.data.items.is_empty() => {
                return Err("Belum ada penanda progres".into());
            }
            Report::Progress => {
                let mut sheets = progress_sheets(&project.progress);
                sheets.extend(volume_sheet(&project.progress, &project.takeoff));
                sheets
            }
        };
        std::fs::write(path, xlsx::build(&sheets))
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka di Excel): {e}"))
    }

    /// Tanya tempat simpan lalu ekspor.
    pub(crate) fn ask_export(&mut self, report: Report) {
        let suffix = match report {
            Report::Takeoff => "takeoff",
            Report::Progress => "progres",
        };
        let Some(path) = self.save_picker(suffix, "xlsx") else {
            return;
        };
        match self.export_report(report, &path) {
            Ok(()) => self.toast_file("Rekap Excel dibuat".into(), &path),
            Err(error) => self.toast(error, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_names_do_not_repeat() {
        set_name_pattern("{jenis}: {nama}");
        assert_eq!(export_name("denah.pkp", "rab", "xlsx"), "rab- denah.xlsx");
        set_name_pattern("");
        let today = crate::project::iso_time(std::time::SystemTime::now());
        let today = &today[..10];
        let long = "Gambar - Proyek - Denah Boredpile Gedung MK-diratakan-2026-12-01.pkp";
        assert_eq!(
            export_name(long, "progres", "xlsx"),
            format!("Denah Boredpile Gedung MK - Progres {today}.xlsx")
        );
        // Hasil ekspor dibuka lagi: akhiran tidak menumpuk.
        let again = export_name("denah - Progres 2026-12-07.pdf", "takeoff", "csv");
        assert_eq!(again, format!("denah - Takeoff {today}.csv"));
        assert_eq!(title_of("progres"), "progres");
    }

    #[test]
    fn weekly_sheet_counts_only_this_week() {
        let mut p = Progress::default();
        let stage = |name: &str| crate::progress::StageInput {
            id: None,
            name: name.into(),
            color: "#e6194b".into(),
            weight: 1.0,
        };
        let sheet = progress::build_sheet("Dinding", &[stage("Bata"), stage("Plester")]).unwrap();
        p.set_sheet(0, Some(sheet));
        let ids: Vec<String> = p
            .sheet(0)
            .unwrap()
            .stages
            .iter()
            .map(|s| s.id.clone())
            .collect();
        let a = p
            .add(0, Shape::Point, vec![[1.0, 1.0]], Default::default(), None)
            .unwrap();
        p.set_date(
            &[a].into_iter().collect(),
            Some("2026-12-01"),
            Some(&ids[0]),
        )
        .unwrap();
        p.set_date(
            &[a].into_iter().collect(),
            Some("2026-12-08"),
            Some(&ids[1]),
        )
        .unwrap();
        let sheet = weekly(&p, &[0], "2026-12-09");
        let row = &sheet.rows[1];
        assert_eq!(row[4].v, xlsx::Value::Number(0.5));
        assert_eq!(row[5].v, xlsx::Value::Number(1.0));
        assert_eq!(row[7].v, xlsx::Value::Text("Plester 1".into()));
    }

    #[test]
    fn volume_needs_a_scale_for_length() {
        let mut p = Progress::default();
        let stage = crate::progress::StageInput {
            id: None,
            name: "Bata".into(),
            color: "#e6194b".into(),
            weight: 1.0,
        };
        p.set_sheet(0, Some(progress::build_sheet("Dinding", &[stage]).unwrap()));
        let id = p
            .add(
                0,
                Shape::Line,
                vec![[0.0, 0.0], [100.0, 0.0]],
                Default::default(),
                None,
            )
            .unwrap();
        assert!(
            volume_sheet(&p, &Takeoff::default()).is_none(),
            "belum bertanggal"
        );
        let stage = p.sheet(0).unwrap().stages[0].id.clone();
        p.set_date(
            &[id].into_iter().collect(),
            Some("2026-12-01"),
            Some(&stage),
        )
        .unwrap();
        let sheet = volume_sheet(&p, &Takeoff::default()).unwrap();
        assert_eq!(sheet.rows[1][4].v, xlsx::Value::Number(0.0));
        assert_eq!(sheet.rows[1][6].v, xlsx::Value::Number(1.0));
    }

    #[test]
    fn serial_and_sheet_names() {
        assert_eq!(serial("1970-01-01"), 25_569.0);
        assert_eq!(serial("2026-11-05"), 46_331.0);
        let mut used = BTreeSet::new();
        assert_eq!(sheet_name(0, "A/B: [c]", &mut used), "Hal 1 A B c");
        assert_eq!(sheet_name(0, "A B c", &mut used), "Hal 1 A B c (2)");
        assert_eq!(sheet_name(1, &"x".repeat(60), &mut used).len(), 31);
    }
}
