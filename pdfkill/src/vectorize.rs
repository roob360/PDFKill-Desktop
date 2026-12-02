//! Vektorisasi pindaian: gambar keabuan menjadi ruas garis tegak dan mendatar. Port dari
//! `PDFKill/src/pdf/vectorize.js` (tanpa garis miring/Hough). Keluaran dalam piksel; pemanggil
//! membaginya dengan skala render agar menjadi titik halaman.
//!
//! Alur: binarisasi adaptif (rata-rata lokal lewat citra integral), hapus kotak teks, telusuri
//! lari piksel gelap per baris (celah kecil dijembatani), gabung lari yang bertumpuk menjadi pita,
//! pita setipis garis menjadi satu ruas di garis tengahnya, sambung ruas segaris. Dikerjakan
//! mendatar lalu tegak (citra ditranspos).

#[derive(Clone, Copy)]
pub struct Params {
    /// Seberapa gelap piksel dari rata-rata lingkungannya (0,05 peka sampai 0,4 ketat).
    pub sensitivity: f64,
    pub min_len: usize,
    /// Celah terlebar yang dijembatani pada satu garis.
    pub gap: usize,
    /// Pita lebih tebal dari ini dianggap blok atau arsiran.
    pub max_thick: usize,
    pub radius: usize,
    /// Selisih posisi maksimum dua ruas agar dianggap segaris.
    pub join: usize,
}

impl Params {
    /// Parameter menurut skala render (piksel per titik halaman) dan kepekaan.
    pub fn for_scale(scale: f64, sensitivity: f64) -> Self {
        Self {
            sensitivity,
            min_len: ((10.0 * scale).round() as usize).max(20),
            gap: ((2.0 * scale).round() as usize).max(3),
            max_thick: ((3.0 * scale).round() as usize).max(4),
            radius: ((5.0 * scale).round() as usize).max(10),
            join: ((0.8 * scale).round() as usize).max(2),
        }
    }
}

pub struct Found {
    /// `[x1, y1, x2, y2]` piksel.
    pub segs: Vec<[f32; 4]>,
    pub horizontal: usize,
    pub vertical: usize,
}

/// 1 = tinta: piksel lebih gelap dari rata-rata lokal sebesar `sensitivity`.
fn binarize(gray: &[u8], w: usize, h: usize, p: &Params) -> Vec<u8> {
    let stride = w + 1;
    let mut sum = vec![0u64; stride * (h + 1)];
    for y in 0..h {
        let mut row = 0u64;
        for x in 0..w {
            row += u64::from(gray[y * w + x]);
            sum[(y + 1) * stride + x + 1] = sum[y * stride + x + 1] + row;
        }
    }
    let mut bin = vec![0u8; w * h];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(p.radius), (y + p.radius + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(p.radius), (x + p.radius + 1).min(w));
            let n = ((x1 - x0) * (y1 - y0)) as f64;
            let total = sum[y1 * stride + x1] + sum[y0 * stride + x0]
                - sum[y0 * stride + x1]
                - sum[y1 * stride + x0];
            let mean = total as f64 / n;
            let v = f64::from(gray[y * w + x]);
            bin[y * w + x] = u8::from(v < mean * (1.0 - p.sensitivity) && v < 200.0);
        }
    }
    bin
}

fn mask_boxes(bin: &mut [u8], w: usize, h: usize, boxes: &[[f64; 4]]) {
    for b in boxes {
        let (x0, x1) = (
            (b[0] - 1.0).floor().max(0.0) as usize,
            ((b[2] + 1.0).ceil().max(0.0) as usize).min(w),
        );
        let (y0, y1) = (
            (b[1] - 1.0).floor().max(0.0) as usize,
            ((b[3] + 1.0).ceil().max(0.0) as usize).min(h),
        );
        for y in y0..y1 {
            if x0 < x1 {
                bin[y * w + x0..y * w + x1].fill(0);
            }
        }
    }
}

fn transpose(bin: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut t = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            t[x * h + y] = bin[y * w + x];
        }
    }
    t
}

struct Band {
    x0: usize,
    x1: usize,
    y: f64,
}

struct Open {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

/// Pita mendatar: garis tengah (y di pusat piksel) tiap pita setipis garis.
fn horizontal_bands(
    bin: &[u8],
    w: usize,
    h: usize,
    p: &Params,
    keep_going: &mut impl FnMut(f64) -> bool,
) -> Result<Vec<Band>, String> {
    let mut out = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let close = |b: &Open, out: &mut Vec<Band>| {
        if b.y1 - b.y0 < p.max_thick {
            out.push(Band {
                x0: b.x0,
                x1: b.x1,
                y: (b.y0 + b.y1) as f64 / 2.0 + 0.5,
            });
        }
    };
    for y in 0..h {
        if y % 128 == 0 && !keep_going(y as f64 / h as f64) {
            return Err("Vektorisasi dibatalkan".into());
        }
        let base = y * w;
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut x = 0;
        while x < w {
            if bin[base + x] == 0 {
                x += 1;
                continue;
            }
            let (s, mut e) = (x, x);
            x += 1;
            while x < w {
                if bin[base + x] != 0 {
                    e = x;
                    x += 1;
                    continue;
                }
                let mut k = x;
                while k < w && bin[base + k] == 0 && k - x < p.gap {
                    k += 1;
                }
                if k < w && bin[base + k] != 0 {
                    x = k;
                    continue;
                }
                break;
            }
            if e - s + 1 >= p.min_len {
                runs.push((s, e));
            }
        }
        let mut next: Vec<Open> = Vec::new();
        let mut used = vec![false; open.len()];
        let mut carried: Vec<(usize, Open)> = Vec::new();
        for (s, e) in runs {
            let hit = open.iter().enumerate().position(|(j, b)| {
                if used[j] {
                    return false;
                }
                let ov = e.min(b.x1) as i64 - s.max(b.x0) as i64 + 1;
                ov as f64 >= 0.5 * ((e - s + 1).min(b.x1 - b.x0 + 1)) as f64
            });
            match hit {
                Some(j) => {
                    used[j] = true;
                    let b = &open[j];
                    carried.push((
                        j,
                        Open {
                            x0: b.x0.min(s),
                            x1: b.x1.max(e),
                            y0: b.y0,
                            y1: y,
                        },
                    ));
                }
                None => next.push(Open {
                    x0: s,
                    x1: e,
                    y0: y,
                    y1: y,
                }),
            }
        }
        for (j, b) in open.iter().enumerate() {
            if !used[j] {
                close(b, &mut out);
            }
        }
        next.extend(carried.into_iter().map(|(_, b)| b));
        open = next;
    }
    for b in &open {
        close(b, &mut out);
    }
    Ok(out)
}

struct Line {
    x0: usize,
    x1: usize,
    y: f64,
    last_y: f64,
    len: f64,
}

/// Sambung pita yang segaris dan berdekatan (selisih y paling jauh `join`, celah x paling jauh `gap`).
fn merge_collinear(mut bands: Vec<Band>, p: &Params) -> Vec<Line> {
    bands.sort_by_key(|b| b.x0);
    let mut lines: Vec<Line> = Vec::new();
    for b in bands {
        let len_b = (b.x1 - b.x0 + 1) as f64;
        let found = lines.iter_mut().find(|l| {
            (l.last_y - b.y).abs() <= p.join as f64 && b.x0 as i64 - l.x1 as i64 <= p.gap as i64
        });
        match found {
            Some(m) => {
                m.y = (m.y * m.len + b.y * len_b) / (m.len + len_b);
                m.len += len_b;
                m.last_y = b.y;
                m.x1 = m.x1.max(b.x1);
            }
            None => lines.push(Line {
                x0: b.x0,
                x1: b.x1,
                y: b.y,
                last_y: b.y,
                len: len_b,
            }),
        }
    }
    lines
}

/// Vektorkan gambar keabuan; `boxes` (piksel) dikecualikan, mis. kotak teks.
pub fn vectorize(
    gray: &[u8],
    w: usize,
    h: usize,
    p: &Params,
    boxes: &[[f64; 4]],
    mut keep_going: impl FnMut(f64) -> bool,
) -> Result<Found, String> {
    if w * h > 16_000_000 {
        return Err("Gambar terlalu besar untuk divektorkan".into());
    }
    let mut bin = binarize(gray, w, h, p);
    mask_boxes(&mut bin, w, h, boxes);
    let keep = |l: &Line| l.x1 - l.x0 + 1 >= p.min_len;
    let horiz: Vec<Line> = merge_collinear(
        horizontal_bands(&bin, w, h, p, &mut |f| keep_going(f * 0.5))?,
        p,
    )
    .into_iter()
    .filter(keep)
    .collect();
    let tb = transpose(&bin, w, h);
    let vert: Vec<Line> = merge_collinear(
        horizontal_bands(&tb, h, w, p, &mut |f| keep_going(0.5 + f * 0.5))?,
        p,
    )
    .into_iter()
    .filter(keep)
    .collect();
    let mut segs = Vec::with_capacity(horiz.len() + vert.len());
    for l in &horiz {
        segs.push([l.x0 as f32, l.y as f32, (l.x1 + 1) as f32, l.y as f32]);
    }
    for l in &vert {
        segs.push([l.y as f32, l.x0 as f32, l.y as f32, (l.x1 + 1) as f32]);
    }
    Ok(Found {
        segs,
        horizontal: horiz.len(),
        vertical: vert.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Persegi panjang hitam bergaris tipis di kertas putih: empat ruas ditemukan.
    #[test]
    fn finds_the_sides_of_a_drawn_rectangle() {
        let (w, h) = (300usize, 200usize);
        let mut gray = vec![255u8; w * h];
        for x in 50..250 {
            for t in 0..2 {
                gray[(40 + t) * w + x] = 0;
                gray[(160 + t) * w + x] = 0;
            }
        }
        for y in 40..162 {
            for t in 0..2 {
                gray[y * w + 50 + t] = 0;
                gray[y * w + 248 + t] = 0;
            }
        }
        let p = Params::for_scale(1.0, 0.18);
        let found = vectorize(&gray, w, h, &p, &[], |_| true).unwrap();
        assert_eq!(
            (found.horizontal, found.vertical),
            (2, 2),
            "{:?}",
            found.segs
        );
        let top = found
            .segs
            .iter()
            .find(|s| (s[1] - 41.0).abs() < 2.0 && s[1] == s[3])
            .expect("sisi atas");
        assert!(
            (top[0] - 50.0).abs() <= 2.0 && (top[2] - 250.0).abs() <= 2.0,
            "{top:?}"
        );
    }

    #[test]
    fn masked_boxes_are_ignored_and_blank_paper_is_empty() {
        let (w, h) = (200usize, 100usize);
        let mut gray = vec![255u8; w * h];
        for x in 20..180 {
            gray[50 * w + x] = 0;
        }
        let p = Params::for_scale(1.0, 0.18);
        assert_eq!(
            vectorize(&gray, w, h, &p, &[], |_| true)
                .unwrap()
                .segs
                .len(),
            1
        );
        let masked = vectorize(&gray, w, h, &p, &[[0.0, 45.0, 200.0, 55.0]], |_| true).unwrap();
        assert!(masked.segs.is_empty());
        assert!(
            vectorize(&vec![255u8; w * h], w, h, &p, &[], |_| true)
                .unwrap()
                .segs
                .is_empty()
        );
    }
}
