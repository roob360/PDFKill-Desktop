//! Lembar: nomor dan judul tiap halaman (tab Lembar). Port dari `PDFKill/src/core/sheetstate.js`
//! dan `pdf/titleblock.js`. Disimpan di bagian `lembar` berkas `.pkp` (aplikasi lama
//! menyimpannya di penyimpanan lokal, jadi bagian ini hanya dikenal versi Rust).

use std::collections::BTreeMap;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::extract::Char;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    #[serde(default)]
    pub no: String,
    #[serde(default)]
    pub title: String,
    /// Hasil tebakan yang belum disunting pengguna.
    #[serde(default)]
    pub auto: bool,
}

/// Berkunci nomor halaman (mulai 0) sebagai teks, agar `remap::apply` ikut menggeser.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Data {
    #[serde(default)]
    pub sheets: BTreeMap<String, Sheet>,
}

impl Data {
    pub fn get(&self, page: usize) -> Option<&Sheet> {
        self.sheets.get(&page.to_string())
    }

    /// Simpan; nomor dan judul kosong = hapus.
    pub fn set(&mut self, page: usize, no: &str, title: &str, auto: bool) {
        let (no, title) = (no.trim(), title.trim());
        if no.is_empty() && title.is_empty() {
            self.sheets.remove(&page.to_string());
        } else {
            self.sheets.insert(
                page.to_string(),
                Sheet {
                    no: no.into(),
                    title: title.into(),
                    auto,
                },
            );
        }
    }

    pub fn label(&self, page: usize) -> String {
        label(page, self.get(page))
    }

    /// Halaman yang cocok dengan `query` (nomor, judul, atau nomor halaman).
    pub fn filter(&self, count: usize, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        (0..count)
            .filter(|&p| {
                q.is_empty()
                    || format!("{} {}", self.label(p), p + 1)
                        .to_lowercase()
                        .contains(&q)
            })
            .collect()
    }
}

/// "A-101  DENAH LANTAI 1", atau "Halaman 3" bila belum bernama.
pub fn label(page: usize, sheet: Option<&Sheet>) -> String {
    let text = sheet
        .map(|s| {
            [s.no.as_str(), s.title.as_str()]
                .iter()
                .filter(|t| !t.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("  ")
        })
        .unwrap_or_default();
    if text.is_empty() {
        format!("Halaman {}", page + 1)
    } else {
        text
    }
}

/// Ganti nama massal: `{n}` = nomor urut mulai `start`, `{p}` = nomor halaman.
pub fn rename_pattern(data: &mut Data, pages: &[usize], pattern: &str, start: i64) {
    for (k, &page) in pages.iter().enumerate() {
        let title = pattern
            .replace("{n}", &(start + k as i64).to_string())
            .replace("{p}", &(page + 1).to_string());
        let no = data.get(page).map(|s| s.no.clone()).unwrap_or_default();
        data.set(page, &no, &title, false);
    }
}

/// Baris teks mendatar satu halaman, satuan titik, y ke bawah.
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn lines(chars: &[Char]) -> Vec<Line> {
    let mut letters: Vec<&Char> = chars
        .iter()
        .filter(|c| (c.end.y - c.origin.y).abs() < c.size * 0.2 && c.end.x >= c.origin.x)
        .collect();
    letters.sort_by(|a, b| {
        a.origin
            .y
            .total_cmp(&b.origin.y)
            .then(a.origin.x.total_cmp(&b.origin.x))
    });
    let mut rows: Vec<Vec<&Char>> = Vec::new();
    for c in letters {
        match rows.last_mut() {
            Some(row) if (c.origin.y - row[0].origin.y).abs() <= c.size * 0.5 => row.push(c),
            _ => rows.push(vec![c]),
        }
    }
    let mut out = Vec::new();
    for mut row in rows {
        row.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
        let size = row.iter().map(|c| c.size).fold(0.0, f64::max);
        let mut text = String::new();
        let mut last_end = row[0].origin.x;
        for c in &row {
            if c.origin.x - last_end > size * 0.3 && !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&c.text);
            last_end = last_end.max(c.end.x);
        }
        let (x, y) = (row[0].origin.x, row[0].origin.y - size * 0.85);
        if !text.trim().is_empty() {
            out.push(Line {
                text: text.trim().to_owned(),
                x,
                y,
                w: last_end - x,
                h: size,
            });
        }
    }
    out
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

struct Patterns {
    title_label: Regex,
    no_label: Regex,
    stop: Regex,
    tb_keyword: Regex,
    sheet_no: Regex,
    letter: Regex,
    not_title: Regex,
}

fn patterns() -> Patterns {
    let re = |s: &str| Regex::new(s).expect("pola tetap");
    Patterns {
        title_label: re(
            r"^(JUDUL\s*GAMBAR|NAMA\s*GAMBAR|NAMA\s*LEMBAR|JUDUL\s*LEMBAR|DRAWING\s*TITLE|SHEET\s*TITLE|DRAWING\s*NAME|TITLE|JUDUL)\b\s*[:.\-]*\s*(.*)$",
        ),
        no_label: re(
            r"^(NO\.?\s*GAMBAR|NOMOR\s*GAMBAR|NO\.?\s*LEMBAR|NOMOR\s*LEMBAR|KODE\s*GAMBAR|DRAWING\s*NO\.?|DWG\.?\s*NO\.?|SHEET\s*NO\.?|SHEET\s*NUMBER)\b\s*[:.\-]*\s*(.*)$",
        ),
        stop: re(
            r"^(NO\b|NOMOR|KODE|SKALA|SCALE|TANGGAL|DATE|JUMLAH|REV\b|REVISI|DIGAMBAR|DIPERIKSA|DISETUJUI|CHECKED|DRAWN|APPROVED|PROYEK|PROJECT|PEMILIK|OWNER|KONTRAKTOR|KONSULTAN|LEMBAR|SHEET|KETERANGAN|CATATAN|NOTES?|TTD|PARAF|NAMA\s*PAKET|PEMBERI|MANAJEMEN)",
        ),
        tb_keyword: re(
            r"JUDUL\s*GAMBAR|NAMA\s*GAMBAR|DRAWING\s*TITLE|SHEET\s*TITLE|NO\.?\s*GAMBAR|DIGAMBAR|DRAWN\s*BY|TITLE\s*BLOCK",
        ),
        sheet_no: re(r"\b([A-Z]{1,3}[-. ]?\d{1,4}(?:\.\d{1,2})?[A-Z]?)\b"),
        letter: re(
            r"\b(PERIHAL|LAMPIRAN|YTH|DENGAN\s+HORMAT|HORMAT\s+KAMI|SURAT|SIFAT|TEMBUSAN|SINCERELY|DEAR|REGARDS|SUBJECT|ENCLOSURE|ATTN)\b",
        ),
        not_title: re(
            r"^(KEYPLAN|KEY PLAN|DILATASI|LEGENDA|KETERANGAN|CATATAN|NOTES?|SKALA|SCALE|UTARA|NORTH|REVISI|TANGGAL|HALAMAN|PAGE)\b",
        ),
    }
}

/// Bersihkan kandidat judul; `None` bila tidak meyakinkan.
pub fn clean_title(raw: &str) -> Option<String> {
    let replaced: String = raw
        .chars()
        .map(|c| if "|_~^<>{}\\".contains(c) { ' ' } else { c })
        .collect();
    let joined = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut t = joined
        .trim_matches(|c: char| c.is_whitespace() || "-–:.,;".contains(c))
        .to_owned();
    if t.chars().count() > 90 {
        t = t.chars().take(90).collect::<String>();
        if let Some(i) = t.rfind(' ') {
            t.truncate(i);
        }
    }
    let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).count();
    let total = t.chars().filter(|c| !c.is_whitespace()).count();
    if t.chars().count() < 4
        || letters(&t) < 4
        || (letters(&t) as f64) / (total.max(1) as f64) < 0.6
    {
        return None;
    }
    let words: Vec<&str> = t.split(' ').collect();
    if words.iter().filter(|w| w.chars().count() == 1).count() * 2 > words.len() {
        return None;
    }
    if words.len() == 1 && letters(&t) < 5 {
        return None;
    }
    if words.iter().map(|w| letters(w)).max().unwrap_or(0) < 4 {
        return None;
    }
    Some(t)
}

fn overlap_x(a: &Line, b: &Line) -> f64 {
    (a.x + a.w).min(b.x + b.w) - a.x.max(b.x)
}

/// Judul dari baris di kanan atau di bawah label "JUDUL GAMBAR".
fn title_from_label(lines: &[Line], p: &Patterns) -> Option<String> {
    for l in lines {
        let n = norm(&l.text);
        let Some(m) = p.title_label.captures(&n) else {
            continue;
        };
        let mut parts: Vec<String> = Vec::new();
        let rest = m.get(2).map_or("", |m| m.as_str());
        let inline = clean_title(rest);
        if inline.is_some() {
            parts.push(rest.to_owned());
        } else if let Some(right) = lines
            .iter()
            .filter(|o| {
                !std::ptr::eq(*o, l)
                    && ((o.y + o.h / 2.0) - (l.y + l.h / 2.0)).abs() < l.h * 0.7
                    && o.x >= l.x + l.w - 1.0
            })
            .min_by(|a, b| a.x.total_cmp(&b.x))
            && !p.stop.is_match(&norm(&right.text))
        {
            parts.push(right.text.clone());
        }
        if parts.is_empty() || inline.is_some() {
            let mut below: Vec<&Line> = lines
                .iter()
                .filter(|o| {
                    o.y > l.y + l.h * 0.5
                        && o.y - (l.y + l.h) < l.h * 12.0
                        && (o.x - l.x).abs() <= (l.h * 4.0).max(l.w * 0.6)
                })
                .collect();
            below.sort_by(|a, b| a.y.total_cmp(&b.y));
            let mut prev = l;
            for o in below {
                let t = norm(&o.text);
                if p.stop.is_match(&t) || p.title_label.is_match(&t) || p.no_label.is_match(&t) {
                    break;
                }
                if o.y - (prev.y + prev.h) > prev.h.max(o.h) * 1.8 {
                    break;
                }
                parts.push(o.text.clone());
                prev = o;
                if parts.len() >= 3 {
                    break;
                }
            }
        }
        if let Some(t) = clean_title(&parts.join(" ")) {
            return Some(t);
        }
    }
    None
}

/// Judul dari teks terbesar di wilayah tertentu, disambung dengan baris rapat di bawahnya.
fn title_from_big_text(
    lines: &[Line],
    p: &Patterns,
    region: impl Fn(&Line) -> bool,
) -> Option<String> {
    let numeric = Regex::new(r"^[\d\s.,:/x×-]+$").expect("pola tetap");
    let scale = Regex::new(r"^1\s*[:/]\s*\d+").expect("pola tetap");
    let cand: Vec<&Line> = lines
        .iter()
        .filter(|l| {
            let t = norm(&l.text);
            region(l)
                && !p.not_title.is_match(&t)
                && !p.stop.is_match(&t)
                && !p.title_label.is_match(&t)
                && !p.no_label.is_match(&t)
                && clean_title(&l.text).is_some()
                && !numeric.is_match(&t)
                && !scale.is_match(&t)
        })
        .collect();
    let best = cand.iter().copied().max_by(|a, b| a.h.total_cmp(&b.h))?;
    if best.h < 6.0 {
        return None;
    }
    let mut block = vec![best];
    loop {
        let bottom = block[block.len() - 1];
        let next = cand.iter().copied().find(|o| {
            !block.iter().any(|b| std::ptr::eq(*b, *o))
                && (o.h - best.h).abs() <= best.h.max(o.h) * 0.25
                && overlap_x(best, o) > -best.h
                && o.y - (bottom.y + bottom.h) >= -best.h * 0.3
                && o.y - (bottom.y + bottom.h) <= best.h
                && (o.x - bottom.x).abs() <= best.h * 4.0
        });
        match next {
            Some(o) => block.push(o),
            None => break,
        }
    }
    clean_title(
        &block
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// Judul dokumen biasa: baris terbesar di bagian atas, cukup menonjol dibanding isi.
fn title_from_heading(lines: &[Line], size: (f64, f64)) -> Option<String> {
    let mut heights: Vec<f64> = lines.iter().map(|l| l.h).collect();
    heights.sort_by(f64::total_cmp);
    let body = heights.get(heights.len() / 2).copied().unwrap_or(0.0);
    let best = lines
        .iter()
        .filter(|l| l.y < size.1 * 0.4 && clean_title(&l.text).is_some())
        .max_by(|a, b| a.h.total_cmp(&b.h).then(b.y.total_cmp(&a.y)))?;
    if best.h < body * 1.25 || best.h < 8.0 {
        return None;
    }
    clean_title(&best.text)
}

fn number_from_label(lines: &[Line], p: &Patterns) -> Option<String> {
    for l in lines {
        let n = norm(&l.text);
        let Some(m) = p.no_label.captures(&n) else {
            continue;
        };
        let mut v = m.get(2).map_or("", |m| m.as_str()).to_owned();
        if v.is_empty() {
            let mut cand: Vec<&Line> = lines
                .iter()
                .filter(|o| {
                    !std::ptr::eq(*o, l)
                        && ((((o.y + o.h / 2.0) - (l.y + l.h / 2.0)).abs() < l.h * 0.7
                            && o.x >= l.x + l.w - 1.0)
                            || (o.y > l.y + l.h * 0.5
                                && o.y - (l.y + l.h) < l.h * 4.0
                                && (o.x - l.x).abs() <= l.h * 6.0))
                })
                .collect();
            cand.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
            v = cand.first().map(|c| c.text.clone()).unwrap_or_default();
        }
        let v = v.split_whitespace().next().unwrap_or("").to_uppercase();
        if !v.is_empty() && v.chars().count() <= 24 && v.chars().any(|c| c.is_ascii_digit()) {
            return Some(v);
        }
    }
    None
}

#[derive(PartialEq)]
enum Kind {
    Drawing,
    Letter,
    Document,
}

fn classify(lines: &[Line], size: (f64, f64), p: &Patterns) -> Kind {
    let texts: Vec<String> = lines.iter().map(|l| norm(&l.text)).collect();
    let hint = lines.iter().any(|l| {
        let t = norm(&l.text);
        l.x >= size.0 * 0.6
            && l.y >= size.1 * 0.55
            && ((p.sheet_no.is_match(&t) && l.text.trim().chars().count() <= 14)
                || ["SKALA", "SCALE", "TANGGAL", "DATE", "NO"]
                    .iter()
                    .any(|k| t.starts_with(k)))
    });
    if texts.iter().any(|t| p.tb_keyword.is_match(t))
        || size.0.max(size.1) >= 1000.0
        || (size.0 > size.1 && hint)
    {
        return Kind::Drawing;
    }
    let take = 12.max((texts.len() as f64 * 0.45).ceil() as usize);
    let head = texts
        .iter()
        .take(take)
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let hits: std::collections::BTreeSet<&str> =
        p.letter.find_iter(&head).map(|m| m.as_str()).collect();
    let strong = ["YTH", "PERIHAL", "HORMAT"]
        .iter()
        .any(|w| head.contains(w));
    if hits.len() >= 2 || (!hits.is_empty() && strong) {
        return Kind::Letter;
    }
    Kind::Document
}

/// Tebak (nomor, judul) satu halaman dari teksnya; yang tidak meyakinkan dibiarkan kosong.
pub fn guess(lines: &[Line], size: (f64, f64)) -> (Option<String>, Option<String>) {
    let p = patterns();
    match classify(lines, size, &p) {
        Kind::Letter => (None, None),
        Kind::Document => (None, title_from_heading(lines, size)),
        Kind::Drawing => {
            let in_block = |l: &Line| {
                (l.x >= size.0 * 0.6 && l.y >= size.1 * 0.55)
                    || (l.y >= size.1 * 0.7 && l.x >= size.0 * 0.15)
            };
            let title = title_from_label(lines, &p)
                .or_else(|| title_from_big_text(lines, &p, in_block))
                .or_else(|| {
                    title_from_big_text(lines, &p, |l| l.x >= size.0 * 0.6 || l.y >= size.1 * 0.55)
                });
            let mut number = number_from_label(lines, &p);
            if number.is_none() {
                let mut boxed: Vec<&Line> = lines
                    .iter()
                    .filter(|l| {
                        l.x >= size.0 * 0.6
                            && l.y >= size.1 * 0.55
                            && l.text.trim().chars().count() > 1
                    })
                    .collect();
                boxed.sort_by(|a, b| b.y.total_cmp(&a.y).then(b.x.total_cmp(&a.x)));
                for l in boxed {
                    if let Some(m) = p.sheet_no.captures(&l.text.to_uppercase())
                        && l.text.trim().chars().count() <= 14
                    {
                        number = Some(m[1].split_whitespace().collect());
                        break;
                    }
                }
            }
            (number, title)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f64, y: f64, h: f64) -> Line {
        Line {
            text: text.into(),
            x,
            y,
            w: text.len() as f64 * h * 0.5,
            h,
        }
    }

    #[test]
    fn title_block_gives_number_and_title() {
        let size = (841.0, 594.0);
        let lines = [
            line("JUDUL GAMBAR", 650.0, 480.0, 6.0),
            line("DENAH LANTAI 1", 650.0, 495.0, 12.0),
            line("NO. GAMBAR", 650.0, 530.0, 6.0),
            line("A-101", 650.0, 542.0, 12.0),
            line("DIGAMBAR", 760.0, 570.0, 6.0),
        ];
        let (no, title) = guess(&lines, size);
        assert_eq!(no.as_deref(), Some("A-101"));
        assert_eq!(title.as_deref(), Some("DENAH LANTAI 1"));
    }

    #[test]
    fn letters_get_no_title_and_labels_fall_back_to_page_number() {
        let size = (595.0, 842.0);
        let lines = [
            line("Perihal : Permohonan", 50.0, 100.0, 11.0),
            line("Yth. Bapak Direktur", 50.0, 130.0, 11.0),
        ];
        assert_eq!(guess(&lines, size), (None, None));
        assert_eq!(label(2, None), "Halaman 3");
        let s = Sheet {
            no: "A-1".into(),
            title: "DENAH".into(),
            auto: false,
        };
        assert_eq!(label(0, Some(&s)), "A-1  DENAH");
    }

    #[test]
    fn mass_rename_and_filter() {
        let mut data = Data::default();
        rename_pattern(&mut data, &[0, 2], "Lantai {n}", 1);
        assert_eq!(data.get(2).unwrap().title, "Lantai 2");
        assert_eq!(data.filter(3, "lantai 2"), vec![2]);
        assert_eq!(data.filter(3, "").len(), 3);
    }
}
