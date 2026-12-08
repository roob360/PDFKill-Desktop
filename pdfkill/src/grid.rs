//! Deteksi grid struktur: as bergaris panjang (sering putus-putus) berlabel A, B, C dan 1, 2, 3, serta
//! angka dimensi antar as (mis. 8000) memberi skala otomatis dan koordinat lokal.
//! Port dari `..\PDFKill\src\engineering\grid.js`. Murni: ruas vektor dan baris teks masuk, hasil keluar.
//! Hasilnya USULAN yang harus dikonfirmasi pemakai. Pada pindaian garis as putus-titik tidak
//! terbaca, jadi as diambil dari deretan label balon hasil OCR (`detect_scan`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::extract::Char;
use crate::ocr::Line;

fn label_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:[A-Z]{1,2}|\d{1,2}|[A-Z]\d{1,2}|\d{1,2}[A-Z]|[A-Z]\d?\.[A-Z]\d?|[A-Z]\.\d{1,2})$",
        )
        .expect("pola label grid")
    })
}

fn dimension_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{1,3}(?:[.,]\d{3})+$|^\d{3,6}$").expect("pola dimensi"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    /// x untuk as tegak, y untuk as mendatar.
    pub pos: f64,
    /// Rentang sepanjang as.
    pub from: f64,
    pub to: f64,
    pub label: Option<String>,
    pub label_at: Option<[f64; 2]>,
}

#[derive(Debug, Default)]
pub struct Axes {
    pub vertical: Vec<Axis>,
    pub horizontal: Vec<Axis>,
}

#[derive(Debug)]
pub struct Scale {
    /// Milimeter per satuan PDF.
    pub mm_per_pt: f64,
    pub votes: usize,
    pub total: usize,
    /// Simpangan terbesar dari yang terpilih, persen.
    pub spread: f64,
}

#[derive(Debug)]
pub struct Grid {
    pub axes: Axes,
    pub scale: Option<Scale>,
}

#[derive(Debug, PartialEq)]
pub struct Reference {
    pub label: String,
    pub pt: [f64; 2],
    /// Meter dari asal grid.
    pub east: f64,
    pub north: f64,
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

/// Nilai dimensi (mm) dari teks seperti "8000" atau "8.000"; `None` bila bukan dimensi.
pub fn dim_value(text: &str) -> Option<f64> {
    let t = text.trim();
    if !dimension_pattern().is_match(t) {
        return None;
    }
    let v: f64 = t.replace(['.', ','], "").parse().ok()?;
    (100.0..=200_000.0).contains(&v).then_some(v)
}

/// Satu ruas lurus: (posisi, dari, ke).
type Piece = (f64, f64, f64);

/// Kumpulkan as dari ruas garis. `size` = (lebar, tinggi) halaman.
pub fn find_axes(segs: &[[[f64; 2]; 2]], size: (f64, f64)) -> Axes {
    const MIN_FRACTION: f64 = 0.3;
    const GAP: f64 = 14.0;
    // (pos, dari, ke) per kunci bulat.
    let mut buckets: [BTreeMap<i64, Vec<Piece>>; 2] = Default::default();
    for [p, q] in segs {
        let (dx, dy) = ((q[0] - p[0]).abs(), (q[1] - p[1]).abs());
        let len = dx.hypot(dy);
        if len < 2.0 {
            continue;
        }
        let (k, pos, a, b) = if dx <= 0.02 * len + 0.3 {
            (0, (p[0] + q[0]) / 2.0, p[1].min(q[1]), p[1].max(q[1]))
        } else if dy <= 0.02 * len + 0.3 {
            (1, (p[1] + q[1]) / 2.0, p[0].min(q[0]), p[0].max(q[0]))
        } else {
            continue;
        };
        buckets[k]
            .entry(pos.round() as i64)
            .or_default()
            .push((pos, a, b));
    }
    let mut out = Axes::default();
    for (k, bucket) in buckets.iter().enumerate() {
        let dim = if k == 0 { size.1 } else { size.0 };
        // Kunci berdekatan digabung (selisih <= 1 dari kunci pertama grup; tidak berantai).
        let mut groups: Vec<(i64, Vec<Piece>)> = Vec::new();
        for (key, items) in bucket {
            match groups.last_mut() {
                Some((first, list)) if key - *first <= 1 => list.extend(items),
                _ => groups.push((*key, items.clone())),
            }
        }
        for (_, items) in groups {
            let mut spans: Vec<[f64; 2]> = Vec::new();
            let mut ranges: Vec<[f64; 2]> = items.iter().map(|s| [s.1, s.2]).collect();
            ranges.sort_by(|p, q| p[0].total_cmp(&q[0]));
            for [a, b] in ranges {
                match spans.last_mut() {
                    Some(s) if a - s[1] <= GAP => s[1] = s[1].max(b),
                    _ => spans.push([a, b]),
                }
            }
            let Some(best) = spans
                .iter()
                .copied()
                .reduce(|m, s| if s[1] - s[0] > m[1] - m[0] { s } else { m })
            else {
                continue;
            };
            if best[1] - best[0] >= MIN_FRACTION * dim {
                let pos = median(&items.iter().map(|s| s.0).collect::<Vec<_>>());
                let axis = Axis {
                    pos,
                    from: best[0],
                    to: best[1],
                    label: None,
                    label_at: None,
                };
                if k == 0 {
                    out.vertical.push(axis);
                } else {
                    out.horizontal.push(axis);
                }
            }
        }
    }
    out
}

fn center(l: &Line) -> [f64; 2] {
    [f64::from(l.x0 + l.x1) / 2.0, f64::from(l.y0 + l.y1) / 2.0]
}

/// Pasangkan label ke as: teks pendek di dekat ujung as, sejajar dengan as.
pub fn label_axes(axes: &mut Axes, lines: &[Line]) {
    const REACH: f64 = 80.0;
    let candidates: Vec<&Line> = lines
        .iter()
        .filter(|l| label_pattern().is_match(l.text.trim()))
        .collect();
    let mut used = vec![false; candidates.len()];
    for (k, list) in [&mut axes.vertical, &mut axes.horizontal]
        .into_iter()
        .enumerate()
    {
        for axis in list.iter_mut() {
            let mut best: Option<(usize, f64)> = None;
            for (i, l) in candidates.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let [cx, cy] = center(l);
                let (along, across) = if k == 0 { (cy, cx) } else { (cx, cy) };
                let h = f64::from(l.y1 - l.y0);
                if (across - axis.pos).abs() > 8.0_f64.max(h * 1.2) {
                    continue;
                }
                let beyond = (along - axis.from).abs().min((along - axis.to).abs());
                let inside = along > axis.from && along < axis.to;
                if (inside && beyond > h * 2.0) || beyond > REACH {
                    continue;
                }
                if best.is_none_or(|(_, d)| beyond < d) {
                    best = Some((i, beyond));
                }
            }
            if let Some((i, _)) = best {
                axis.label = Some(candidates[i].text.trim().to_owned());
                axis.label_at = Some(center(candidates[i]));
                used[i] = true;
            }
        }
        list.sort_by(|p, q| p.pos.total_cmp(&q.pos));
    }
}

/// Jenis dan urutan satu label: "7" dan "8" sejenis, "T1.A" dan "T1.B" sejenis.
fn label_order(text: &str) -> (String, u32) {
    let (prefix, tail) = text.rsplit_once('.').unwrap_or(("", text));
    let (mut letters, mut digits) = (0u32, 0u32);
    for c in tail.chars() {
        match c.to_digit(10) {
            Some(d) => digits = digits * 10 + d,
            None => letters = letters * 26 + (u32::from(c) - u32::from('A') + 1),
        }
    }
    let class = if letters == 0 { '#' } else { 'a' };
    (format!("{prefix}{class}"), letters * 100 + digits)
}

/// Deret terpanjang yang naik, menurut urutan yang diberikan. Lompatan paling jauh tiga nomor
/// atau tiga huruf, agar angka tercecer tidak terbaca sebagai deretan as.
fn rising<'a>(row: &[(&'a Line, u32)]) -> Vec<&'a Line> {
    let mut best: Vec<Vec<&Line>> = Vec::with_capacity(row.len());
    for (i, &(line, n)) in row.iter().enumerate() {
        let mut chain = (0..i)
            .filter(|&j| row[j].1 < n && n - row[j].1 <= if n < 100 { 3 } else { 300 })
            .map(|j| &best[j])
            .max_by_key(|c| c.len())
            .cloned()
            .unwrap_or_default();
        chain.push(line);
        best.push(chain);
    }
    best.into_iter().max_by_key(Vec::len).unwrap_or_default()
}

/// Deretan label balon terbaik: sebaris (`k` = 0, as tegak) atau sekolom (`k` = 1, as mendatar),
/// minimal tiga label sejenis yang berurutan dan membentang sedikitnya 30% halaman.
fn label_run<'a>(labels: &[&'a Line], k: usize, extent: f64) -> Vec<&'a Line> {
    let mut best: Vec<&Line> = Vec::new();
    for seed in labels {
        let kind = label_order(seed.text.trim()).0;
        let across = center(seed)[1 - k];
        let reach = f64::from(seed.y1 - seed.y0).max(8.0);
        let mut row: Vec<(&Line, u32)> = labels
            .iter()
            .filter(|l| (center(l)[1 - k] - across).abs() <= reach)
            .filter_map(|&l| {
                let (other, n) = label_order(l.text.trim());
                (other == kind).then_some((l, n))
            })
            .collect();
        row.sort_by(|a, b| center(a.0)[k].total_cmp(&center(b.0)[k]));
        let forward = rising(&row);
        row.reverse();
        let backward = rising(&row);
        for chain in [forward, backward] {
            let at: Vec<f64> = chain.iter().map(|l| center(l)[k]).collect();
            let span = at.iter().copied().fold(f64::MIN, f64::max)
                - at.iter().copied().fold(f64::MAX, f64::min);
            if chain.len() >= 3 && chain.len() > best.len() && span >= 0.3 * extent {
                best = chain;
            }
        }
    }
    best
}

/// As dari label balon saja, untuk pindaian.
pub fn axes_from_labels(lines: &[Line], size: (f64, f64)) -> Axes {
    // Lingkaran balon sering ikut terbaca sebagai kurung, atau sebagai huruf "O".
    let cleaned: Vec<Line> = lines
        .iter()
        .map(|l| Line {
            text: l.text.trim_matches(|c| " ()[]{}|".contains(c)).to_owned(),
            ..l.clone()
        })
        .collect();
    let labels: Vec<&Line> = cleaned
        .iter()
        .filter(|l| l.text != "O" && label_pattern().is_match(&l.text))
        .collect();
    let row = label_run(&labels, 0, size.0);
    let column = label_run(&labels, 1, size.1);
    // As membentang dari balonnya sampai as terjauh arah silang, atau sepanjang halaman.
    let axes = |own: &[&Line], other: &[&Line], k: usize| {
        let full = if k == 0 { size.1 } else { size.0 };
        let mut list: Vec<Axis> = own
            .iter()
            .map(|l| {
                let at = center(l);
                let ends = other.iter().map(|o| center(o)[1 - k]);
                let (from, to) =
                    ends.fold((at[1 - k], at[1 - k]), |(a, b), v| (a.min(v), b.max(v)));
                let alone = other.is_empty();
                Axis {
                    pos: at[k],
                    from: if alone { 0.0 } else { from },
                    to: if alone { full } else { to },
                    label: Some(l.text.trim().to_owned()),
                    label_at: Some(at),
                }
            })
            .collect();
        list.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        list
    };
    Axes {
        vertical: axes(&row, &column, 0),
        horizontal: axes(&column, &row, 1),
    }
}

pub fn detect_scan(lines: &[Line], size: (f64, f64)) -> Grid {
    let axes = axes_from_labels(lines, size);
    // Jarak antar as tidak di bawah 1 m; angka kecil adalah ukuran elemen di dekat as.
    let spans: Vec<Line> = lines
        .iter()
        .filter(|l| dim_value(&l.text).is_some_and(|v| v >= 1000.0))
        .cloned()
        .collect();
    let scale = scale_from_dims(&axes, &spans);
    Grid { axes, scale }
}

/// Skala dari angka dimensi di antara dua as bertetangga; perkiraan yang saling cocok (1,5%) dipilih
/// dengan suara terbanyak.
pub fn scale_from_dims(axes: &Axes, lines: &[Line]) -> Option<Scale> {
    struct Guess {
        key: (usize, usize),
        ratio: f64,
    }
    let numbers: Vec<(&Line, f64)> = lines
        .iter()
        .filter_map(|l| dim_value(&l.text).map(|v| (l, v)))
        .collect();
    let mut guesses: Vec<Guess> = Vec::new();
    for (k, all) in [&axes.vertical, &axes.horizontal].into_iter().enumerate() {
        // Bila ada cukup as berlabel, hanya itu yang dipakai (garis dinding panjang bukan as).
        let labelled: Vec<&Axis> = all.iter().filter(|a| a.label.is_some()).collect();
        let list: Vec<&Axis> = if labelled.len() >= 3 {
            labelled
        } else {
            all.iter().collect()
        };
        for i in 0..list.len().saturating_sub(1) {
            let (a, b) = (list[i], list[i + 1]);
            let d = b.pos - a.pos;
            if d < 8.0 {
                continue;
            }
            for (l, value) in &numbers {
                let [cx, cy] = center(l);
                let (along, across) = if k == 0 { (cx, cy) } else { (cy, cx) };
                if (along - (a.pos + b.pos) / 2.0).abs() > 0.38 * d {
                    continue;
                }
                let lo = a.from.min(b.from);
                let hi = a.to.max(b.to);
                if across < lo - 120.0 || across > hi + 120.0 {
                    continue;
                }
                guesses.push(Guess {
                    key: (k, i),
                    ratio: value / d,
                });
            }
        }
    }
    if guesses.len() < 2 {
        return None;
    }
    let mut best: Vec<&Guess> = Vec::new();
    for g in &guesses {
        let group: Vec<&Guess> = guesses
            .iter()
            .filter(|o| (o.ratio - g.ratio).abs() <= 0.015 * g.ratio)
            .collect();
        if group.len() > best.len() {
            best = group;
        }
    }
    if best.len() < 2 {
        return None;
    }
    // Satu pasangan as bisa mendapat banyak angka: hitung pasangan unik.
    let unique: std::collections::BTreeSet<_> = best.iter().map(|g| g.key).collect();
    if unique.len() < 2 {
        return None;
    }
    let ratios: Vec<f64> = best.iter().map(|g| g.ratio).collect();
    let s = median(&ratios);
    let spread = ratios.iter().map(|r| (r - s).abs() / s).fold(0.0, f64::max) * 100.0;
    Some(Scale {
        mm_per_pt: s,
        votes: unique.len(),
        total: guesses.len(),
        spread,
    })
}

/// Analisis lengkap satu halaman.
pub fn detect(segs: &[[[f64; 2]; 2]], lines: &[Line], size: (f64, f64)) -> Grid {
    let mut axes = find_axes(segs, size);
    label_axes(&mut axes, lines);
    let scale = scale_from_dims(&axes, lines);
    Grid { axes, scale }
}

/// Titik acuan koordinat lokal: asal di perpotongan as tegak paling kiri dan as mendatar paling bawah
/// (N ke atas). Hasilnya empat sudut perpotongan terluar.
pub fn local_refs(grid: &Grid, mm_per_pt: f64) -> Vec<Reference> {
    let pick = |all: &Vec<Axis>| -> Vec<Axis> {
        let labelled: Vec<Axis> = all.iter().filter(|a| a.label.is_some()).cloned().collect();
        if labelled.len() >= 2 {
            labelled
        } else {
            all.clone()
        }
    };
    let (v, h) = (pick(&grid.axes.vertical), pick(&grid.axes.horizontal));
    if v.len() < 2 || h.len() < 2 || mm_per_pt <= 0.0 {
        return Vec::new();
    }
    let (left, right) = (&v[0], &v[v.len() - 1]);
    let (top, bottom) = (&h[0], &h[h.len() - 1]); // y ke bawah: h[0] paling atas
    let s = mm_per_pt / 1000.0;
    let make = |x: &Axis, y: &Axis| Reference {
        label: format!(
            "{}/{}",
            x.label.as_deref().unwrap_or("X"),
            y.label.as_deref().unwrap_or("Y")
        ),
        pt: [x.pos, y.pos],
        east: (x.pos - left.pos) * s,
        north: (bottom.pos - y.pos) * s,
    };
    vec![
        make(left, bottom),
        make(right, bottom),
        make(right, top),
        make(left, top),
    ]
}

/// Kata dari huruf halaman PDF: huruf sebaris digabung, celah lebar memisahkan kata.
pub fn words(chars: &[Char]) -> Vec<Line> {
    let mut sorted: Vec<&Char> = chars.iter().collect();
    sorted.sort_by(|a, b| {
        a.origin
            .y
            .total_cmp(&b.origin.y)
            .then(a.origin.x.total_cmp(&b.origin.x))
    });
    let mut out: Vec<Line> = Vec::new();
    let mut last: Option<(f64, f64)> = None; // (garis dasar, akhir x)
    for c in sorted {
        if c.text.trim().is_empty() {
            last = None;
            continue;
        }
        let (left, right) = (c.origin.x.min(c.end.x), c.origin.x.max(c.end.x));
        let joins = last.is_some_and(|(base, end)| {
            (c.origin.y - base).abs() <= c.size * 0.3
                && left - end <= c.size * 0.35
                && left >= end - c.size
        });
        let top = (c.origin.y - c.size * 0.85) as f32;
        let bottom = (c.origin.y + c.size * 0.25) as f32;
        match out.last_mut() {
            Some(w) if joins => {
                w.text.push_str(&c.text);
                w.x1 = right as f32;
                w.y0 = w.y0.min(top);
                w.y1 = w.y1.max(bottom);
            }
            _ => out.push(Line {
                text: c.text.clone(),
                conf: 1.0,
                x0: left as f32,
                y0: top,
                x1: right as f32,
                y1: bottom,
            }),
        }
        last = Some((c.origin.y, right));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, cx: f32, cy: f32) -> Line {
        Line {
            text: text.into(),
            conf: 1.0,
            x0: cx - 8.0,
            y0: cy - 5.0,
            x1: cx + 8.0,
            y1: cy + 5.0,
        }
    }

    /// Tiga as tegak (A, B, C) tiap 100 pt, dua as mendatar (1, 2) tiap 80 pt; dimensi 5000 mm per bentang.
    fn sample() -> (Vec<[[f64; 2]; 2]>, Vec<Line>) {
        let mut segs = Vec::new();
        for x in [100.0, 200.0, 300.0] {
            segs.push([[x, 50.0], [x, 450.0]]);
        }
        for y in [100.0, 180.0] {
            segs.push([[50.0, y], [450.0, y]]);
        }
        let lines = vec![
            line("A", 100.0, 30.0),
            line("B", 200.0, 30.0),
            line("C", 300.0, 30.0),
            line("1", 30.0, 100.0),
            line("2", 30.0, 180.0),
            line("5000", 150.0, 70.0),
            line("5000", 250.0, 70.0),
        ];
        (segs, lines)
    }

    #[test]
    fn dimensions_are_read_from_plain_and_dotted_numbers() {
        assert_eq!(dim_value("8000"), Some(8000.0));
        assert_eq!(dim_value("8.000"), Some(8000.0));
        assert_eq!(dim_value("24.000"), Some(24000.0));
        assert_eq!(dim_value("12"), None);
        assert_eq!(dim_value("K1"), None);
    }

    #[test]
    fn axes_are_labelled_and_give_the_scale() {
        let (segs, lines) = sample();
        let grid = detect(&segs, &lines, (500.0, 500.0));
        let names: Vec<_> = grid
            .axes
            .vertical
            .iter()
            .filter_map(|a| a.label.clone())
            .collect();
        assert_eq!(names, ["A", "B", "C"]);
        assert_eq!(grid.axes.horizontal.len(), 2);
        let scale = grid.scale.expect("skala dari dimensi 5000 mm per 100 pt");
        assert!((scale.mm_per_pt - 50.0).abs() < 1e-9, "{}", scale.mm_per_pt);
        assert_eq!(scale.votes, 2);
    }

    #[test]
    fn local_references_start_at_the_lower_left_crossing() {
        let (segs, lines) = sample();
        let grid = detect(&segs, &lines, (500.0, 500.0));
        let refs = local_refs(&grid, 50.0);
        assert_eq!(refs.len(), 4);
        assert_eq!(refs[0].label, "A/2");
        assert_eq!((refs[0].east, refs[0].north), (0.0, 0.0));
        // Sudut kanan atas: C dan 1; 200 pt kali 50 mm = 10 m ke timur, 80 pt = 4 m ke utara.
        assert_eq!(refs[2].label, "C/1");
        assert!((refs[2].east - 10.0).abs() < 1e-9 && (refs[2].north - 4.0).abs() < 1e-9);
    }

    /// Pindaian: tanpa garis, as dari balon; angka tercecer dan label "O" tidak ikut.
    #[test]
    fn scanned_grid_comes_from_the_bubble_labels() {
        let mut lines = vec![
            line("1", 100.0, 460.0),
            line("2", 180.0, 461.0),
            line("3", 260.0, 460.0),
            line("5", 420.0, 459.0),
            line("T1.C", 30.0, 100.0),
            line("(T1.B)", 30.0, 200.0),
            line("T1.A", 30.0, 300.0),
            line("O", 340.0, 460.0),
            line("5", 200.0, 150.0),
            line("5", 300.0, 150.0),
            line("8", 400.0, 150.0),
            // Sekolom, naik, tetapi melompat jauh: bukan as.
            line("5", 480.0, 100.0),
            line("10", 480.0, 200.0),
            line("30", 480.0, 300.0),
            line("90", 480.0, 400.0),
            line("375", 140.0, 440.0),
            line("375", 220.0, 440.0),
        ];
        // 80 pt = 4000 mm.
        lines.push(line("4000", 140.0, 430.0));
        lines.push(line("4000", 220.0, 430.0));
        let grid = detect_scan(&lines, (500.0, 500.0));
        let names = |axes: &[Axis]| -> Vec<String> {
            axes.iter().filter_map(|a| a.label.clone()).collect()
        };
        assert_eq!(names(&grid.axes.vertical), ["1", "2", "3", "5"]);
        assert_eq!(names(&grid.axes.horizontal), ["T1.C", "T1.B", "T1.A"]);
        assert!((grid.scale.expect("skala").mm_per_pt - 50.0).abs() < 1e-9);
    }

    #[test]
    fn dashed_axes_are_merged_and_short_lines_ignored() {
        // As putus-putus: ruas 40 pt dengan celah 10 pt menjadi satu as sepanjang 400 pt.
        let mut segs: Vec<[[f64; 2]; 2]> = (0..8)
            .map(|i| {
                let y = 50.0 + f64::from(i) * 50.0;
                [[100.0, y], [100.0, y + 40.0]]
            })
            .collect();
        segs.push([[300.0, 100.0], [300.0, 120.0]]); // terlalu pendek
        let axes = find_axes(&segs, (500.0, 500.0));
        assert_eq!(axes.vertical.len(), 1);
        assert_eq!(axes.vertical[0].pos, 100.0);
    }
}

#[cfg(test)]
mod real {
    /// Gambar vektor nyata: `PDFKILL_GRID_PDF=<berkas>`. Mencetak ringkasan; tidak gagal.
    #[test]
    #[ignore]
    fn detect_on_a_real_page() {
        let path = std::env::var("PDFKILL_GRID_PDF").expect("set PDFKILL_GRID_PDF");
        let data = std::sync::Arc::new(std::fs::read(path).unwrap());
        let pdf = hayro::hayro_syntax::Pdf::new(data).unwrap();
        let pages = pdf.pages();
        let page = &pages[0];
        let started = std::time::Instant::now();
        let content = crate::extract::page_content(
            page,
            &hayro::hayro_interpret::InterpreterCache::new(),
            &hayro::hayro_interpret::InterpreterSettings::default(),
        );
        let segs: Vec<[[f64; 2]; 2]> = content
            .segs
            .iter()
            .map(|[a, b]| [[a.x, a.y], [b.x, b.y]])
            .collect();
        let (w, h) = page.render_dimensions();
        let lines = super::words(&content.chars);
        let grid = super::detect(&segs, &lines, (f64::from(w), f64::from(h)));
        let name = |list: &[super::Axis]| {
            list.iter()
                .map(|a| a.label.clone().unwrap_or_else(|| "?".into()))
                .collect::<Vec<_>>()
                .join(",")
        };
        eprintln!(
            "ruas {} kata {} halaman {w:.0}x{h:.0} dalam {:?}",
            segs.len(),
            lines.len(),
            started.elapsed()
        );
        eprintln!(
            "as tegak {}: {}",
            grid.axes.vertical.len(),
            name(&grid.axes.vertical)
        );
        eprintln!(
            "as mendatar {}: {}",
            grid.axes.horizontal.len(),
            name(&grid.axes.horizontal)
        );
        eprintln!("skala {:?}", grid.scale);
    }
}
