//! Baca tag: teks seperti K1, KT1-1A, B-12 di dekat simbol pada denah dikaitkan ke pengukuran.
//! Port dari `..\PDFKill\src\engineering\tags.js`. Murni: baris teks dan titik masuk, pasangan keluar.

use std::collections::{BTreeMap, HashSet};

use regex::Regex;

use crate::ocr::Line;
use crate::takeoff::Point;

/// 1-4 huruf, 0-2 angka, lalu sampai 3 bagian dengan pemisah - . / (K1, KT1-1A, B-12, P1.2).
pub const DEFAULT_PATTERN: &str = r"^[A-Za-z]{1,4}\d{0,2}(?:[-./][A-Za-z0-9]{1,6}){0,3}$";

/// Pola tag: satu untuk menilai teks utuh, satu untuk mencari tag di dalam baris yang kotor
/// (mis. "-BP6.231", "BP6.237O" dengan lingkaran terbaca huruf O, atau dua tag dalam satu baris).
pub struct Pattern {
    whole: Regex,
    inside: Regex,
}

/// Kompilasi pola tanpa membedakan huruf besar kecil; galat berbahasa awam.
pub fn compile(pattern: &str) -> Result<Pattern, String> {
    let source = if pattern.trim().is_empty() {
        DEFAULT_PATTERN
    } else {
        pattern.trim()
    };
    let bad = || r"Pola tag tidak sah (ekspresi reguler). Contoh: ^K\d+[A-Z]?$".to_owned();
    let loose = source.trim_start_matches('^').trim_end_matches('$');
    Ok(Pattern {
        whole: Regex::new(&format!("(?i){source}")).map_err(|_| bad())?,
        inside: Regex::new(&format!("(?i)(?:{loose})")).map_err(|_| bad())?,
    })
}

/// Tag: cocok pola, panjang 2-16, punya huruf dan angka.
pub fn is_tag(text: &str, re: &Pattern) -> bool {
    let t = text.trim();
    (2..=16).contains(&t.chars().count())
        && t.chars().any(char::is_alphabetic)
        && t.chars().any(|c| c.is_ascii_digit())
        && re.whole.is_match(t)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub text: String,
    pub cx: f64,
    pub cy: f64,
}

/// Tag pada baris teks halaman. Baris yang cocok utuh dipakai apa adanya; selain itu dicari tag
/// di dalamnya (koma dianggap titik). Letak tag dalam baris diperkirakan dari urutan hurufnya.
pub fn find(lines: &[Line], re: &Pattern) -> Vec<Tag> {
    let mut out = Vec::new();
    for l in lines {
        let (cy, width) = (f64::from(l.y0 + l.y1) / 2.0, f64::from(l.x1 - l.x0));
        if is_tag(&l.text, re) {
            out.push(Tag {
                text: l.text.trim().to_owned(),
                cx: f64::from(l.x0 + l.x1) / 2.0,
                cy,
            });
            continue;
        }
        let text = l.text.replace(',', ".");
        let total = text.chars().count().max(1) as f64;
        for m in re.inside.find_iter(&text) {
            if !is_tag(m.as_str(), re) {
                continue;
            }
            let start = text[..m.start()].chars().count() as f64;
            let end = start + m.as_str().chars().count() as f64;
            out.push(Tag {
                text: m.as_str().to_owned(),
                cx: f64::from(l.x0) + width * (start + end) / 2.0 / total,
                cy,
            });
        }
    }
    out
}

fn seg_dist(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

fn inside(p: Point, poly: &[Point]) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
        j = i;
    }
    c
}

/// Jarak titik ke bentuk: satu titik, garis tersambung, atau luas tertutup (0 bila di dalam).
pub fn distance(p: Point, pts: &[Point], closed: bool) -> f64 {
    match pts {
        [] => f64::INFINITY,
        [q] => (p[0] - q[0]).hypot(p[1] - q[1]),
        _ => {
            if closed && pts.len() >= 3 && inside(p, pts) {
                return 0.0;
            }
            let n = pts.len();
            let segments = if closed { n } else { n - 1 };
            (0..segments)
                .map(|i| seg_dist(p, pts[i], pts[(i + 1) % n]))
                .fold(f64::INFINITY, f64::min)
        }
    }
}

/// Bentuk yang akan diberi tag.
pub struct Shape<'a> {
    pub id: u64,
    pub pts: &'a [Point],
    pub closed: bool,
}

#[derive(Debug, PartialEq)]
pub struct Assignment {
    pub id: u64,
    pub tag: String,
    pub distance: f64,
}

/// Kaitkan tiap bentuk ke tag terdekat, satu-satu: pasangan berjarak terkecil dipilih lebih dulu.
/// Hasil: pasangan, dan jumlah tag yang tak terpakai.
pub fn assign(shapes: &[Shape], tags: &[Tag], max_dist: f64) -> (Vec<Assignment>, usize) {
    let mut pairs = Vec::new();
    for s in shapes {
        for (k, t) in tags.iter().enumerate() {
            let d = distance([t.cx, t.cy], s.pts, s.closed);
            if d <= max_dist {
                pairs.push((d, s.id, k));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut done, mut used) = (HashSet::new(), HashSet::new());
    let mut out = Vec::new();
    for (d, id, k) in pairs {
        if done.contains(&id) || used.contains(&k) {
            continue;
        }
        done.insert(id);
        used.insert(k);
        out.push(Assignment {
            id,
            tag: tags[k].text.clone(),
            distance: d,
        });
    }
    (out, tags.len() - used.len())
}

/// Jumlah bentuk per tag, urut abjad alami (K2 sebelum K10).
pub fn count(assigned: &[Assignment]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for a in assigned {
        *counts.entry(a.tag.clone()).or_default() += 1;
    }
    let mut list: Vec<_> = counts.into_iter().collect();
    list.sort_by(|a, b| natural(&a.0, &b.0));
    list
}

pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let chunks = |s: &str| {
        let mut out: Vec<(bool, String)> = Vec::new();
        for c in s.chars() {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((d, text)) if *d == digit => text.push(c),
                _ => out.push((digit, c.to_string())),
            }
        }
        out
    };
    let (x, y) = (chunks(a), chunks(b));
    for (p, q) in x.iter().zip(&y) {
        let order = if p.0 && q.0 {
            let (m, n) = (
                p.1.parse::<u64>().unwrap_or(0),
                q.1.parse::<u64>().unwrap_or(0),
            );
            m.cmp(&n)
        } else {
            p.1.to_lowercase().cmp(&q.1.to_lowercase())
        };
        if order.is_ne() {
            return order;
        }
    }
    x.len().cmp(&y.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f32, y: f32) -> Line {
        Line {
            text: text.into(),
            conf: 0.9,
            x0: x - 10.0,
            y0: y - 5.0,
            x1: x + 10.0,
            y1: y + 5.0,
        }
    }

    #[test]
    fn default_pattern_accepts_element_tags_only() {
        let re = compile("").unwrap();
        for ok in ["K1", "KT1-1A", "B-12", "P1.2", "kt1-3a"] {
            assert!(is_tag(ok, &re), "{ok}");
        }
        for bad in [
            "DENAH",
            "12",
            "K",
            "SKALA 1:100",
            "KOLOM-STRUKTUR-LANTAI-DUA1",
        ] {
            assert!(!is_tag(bad, &re), "{bad}");
        }
        assert!(compile("[").is_err());
    }

    #[test]
    fn tags_are_found_inside_noisy_lines() {
        let re = compile(r"^BP6\.\d+$").unwrap();
        let lines = [
            line("-BP6.231", 50.0, 10.0),
            line("BP6.237O", 90.0, 10.0),
            line("BP6,281", 130.0, 10.0),
            line("BP6.38g BP6.391", 200.0, 10.0),
            line("SKALA 1:100", 300.0, 10.0),
        ];
        let texts: Vec<_> = find(&lines, &re).into_iter().map(|t| t.text).collect();
        // "BP6.38g" terbaca sebagian ("BP6.38"): ditandai tag, nomornya diperiksa pemakai.
        assert_eq!(
            texts,
            ["BP6.231", "BP6.237", "BP6.281", "BP6.38", "BP6.391"]
        );
    }

    #[test]
    fn each_tag_goes_to_the_nearest_shape_once() {
        let re = compile("").unwrap();
        let tags = find(
            &[
                line("K1", 10.0, 10.0),
                line("K2", 100.0, 10.0),
                line("TEKS", 50.0, 50.0),
            ],
            &re,
        );
        assert_eq!(tags.len(), 2);
        let (a, b) = ([[12.0, 12.0]], [[98.0, 14.0]]);
        let shapes = [
            Shape {
                id: 1,
                pts: &a,
                closed: false,
            },
            Shape {
                id: 2,
                pts: &b,
                closed: false,
            },
        ];
        let (out, unused) = assign(&shapes, &tags, 60.0);
        assert_eq!(unused, 0);
        assert_eq!(out.iter().find(|x| x.id == 1).unwrap().tag, "K1");
        assert_eq!(out.iter().find(|x| x.id == 2).unwrap().tag, "K2");
        // Terlalu jauh: tidak dikaitkan.
        let (none, unused) = assign(&shapes, &tags, 1.0);
        assert!(none.is_empty() && unused == 2);
    }

    #[test]
    fn area_containing_the_tag_has_zero_distance() {
        let square = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        assert_eq!(distance([50.0, 50.0], &square, true), 0.0);
        assert!((distance([150.0, 50.0], &square, true) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn counts_sort_naturally() {
        let mk = |tag: &str| Assignment {
            id: 0,
            tag: tag.into(),
            distance: 0.0,
        };
        let out = count(&[mk("K10"), mk("K2"), mk("K2"), mk("B1")]);
        assert_eq!(
            out,
            vec![("B1".into(), 1), ("K2".into(), 2), ("K10".into(), 1)]
        );
    }
}
