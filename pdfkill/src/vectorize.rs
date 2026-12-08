//! Vektorisasi pindaian: gambar keabuan menjadi ruas garis tegak dan mendatar. Port dari
//! `PDFKill/src/pdf/vectorize.js` (tanpa garis miring/Hough). Keluaran dalam piksel; pemanggil
//! membaginya dengan skala render agar menjadi titik halaman.
//!
//! Garis yang miring sedikit (pindaian) diikuti miringnya, dan ujung di persimpangan disatukan.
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

/// Pindaian yang miring sampai sekitar 3 derajat masih dikenali sebagai garis.
const MAX_SLOPE: f64 = 0.05;

/// Jumlah-jumlah piksel tinta untuk mencocokkan garis (kuadrat terkecil).
#[derive(Clone, Copy, Default)]
struct Moments {
    n: f64,
    x: f64,
    y: f64,
    xx: f64,
    xy: f64,
}

impl Moments {
    fn run(s: usize, e: usize, y: usize) -> Self {
        let (n, y) = ((e - s + 1) as f64, y as f64);
        let x = (s + e) as f64 / 2.0;
        Self {
            n,
            x: n * x,
            y: n * y,
            xx: n * x * x + n * (n * n - 1.0) / 12.0,
            xy: n * x * y,
        }
    }

    fn add(&mut self, o: Moments) {
        self.n += o.n;
        self.x += o.x;
        self.y += o.y;
        self.xx += o.xx;
        self.xy += o.xy;
    }

    fn slope(&self) -> f64 {
        let var = self.xx - self.x * self.x / self.n;
        if var <= 0.0 {
            return 0.0;
        }
        ((self.xy - self.x * self.y / self.n) / var).clamp(-MAX_SLOPE, MAX_SLOPE)
    }

    /// Garis tengah pada kolom `x`.
    fn at(&self, x: f64) -> f64 {
        self.y / self.n + self.slope() * (x - self.x / self.n)
    }
}

#[derive(Clone, Copy)]
struct Band {
    x0: usize,
    x1: usize,
    m: Moments,
}

struct Open {
    band: Band,
    y0: usize,
    y1: usize,
}

/// Pita mendatar setipis garis; boleh sedikit miring.
fn horizontal_bands(
    bin: &[u8],
    w: usize,
    h: usize,
    p: &Params,
    keep_going: &mut impl FnMut(f64) -> bool,
) -> Result<Vec<Band>, String> {
    let mut out = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    // Tebal dihitung dari luas tinta, bukan tinggi pita: anak tangga garis miring tetap garis.
    let close = |b: &Open, out: &mut Vec<Band>| {
        let len = (b.band.x1 - b.band.x0 + 1) as f64;
        let thick = p.max_thick as f64;
        if b.band.m.n / len <= thick && ((b.y1 - b.y0) as f64) < thick + MAX_SLOPE * len {
            out.push(b.band);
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
        let mut carried: Vec<Open> = Vec::new();
        for (s, e) in runs {
            let hit = open.iter().enumerate().position(|(j, b)| {
                if used[j] {
                    return false;
                }
                // Dibanding yang lebih panjang: baris arsiran di samping garis tidak ikut tersambung.
                let (x0, x1) = (b.band.x0, b.band.x1);
                let ov = e.min(x1) as i64 - s.max(x0) as i64 + 1;
                ov as f64 >= 0.5 * ((e - s + 1).max(x1 - x0 + 1)) as f64
            });
            let run = Band {
                x0: s,
                x1: e,
                m: Moments::run(s, e, y),
            };
            match hit {
                Some(j) => {
                    used[j] = true;
                    let mut band = open[j].band;
                    band.x0 = band.x0.min(s);
                    band.x1 = band.x1.max(e);
                    band.m.add(run.m);
                    carried.push(Open {
                        band,
                        y0: open[j].y0,
                        y1: y,
                    });
                }
                None => next.push(Open {
                    band: run,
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
        next.extend(carried);
        open = next;
    }
    for b in &open {
        close(b, &mut out);
    }
    Ok(out)
}

/// Sambung pita yang segaris dan berdekatan (selisih y paling jauh `join`, celah x paling jauh `gap`).
fn merge_collinear(mut bands: Vec<Band>, p: &Params) -> Vec<Band> {
    bands.sort_by_key(|b| b.x0);
    let mut lines: Vec<Band> = Vec::new();
    for b in bands {
        let x = b.x0 as f64;
        let found = lines.iter_mut().find(|l| {
            b.x0 as i64 - l.x1 as i64 <= p.gap as i64
                && (l.m.at(x.min(l.x1 as f64)) - b.m.at(x)).abs() <= p.join as f64
        });
        match found {
            Some(l) => {
                l.m.add(b.m);
                l.x1 = l.x1.max(b.x1);
            }
            None => lines.push(b),
        }
    }
    lines
}

/// Ruas `[x1, y1, x2, y2]` di garis tengah; kemiringan di bawah satu piksel diluruskan.
fn segment(l: &Band) -> [f32; 4] {
    let (a, b) = (l.x0 as f64, (l.x1 + 1) as f64);
    let (mut ya, mut yb) = (l.m.at(a), l.m.at(l.x1 as f64));
    if (yb - ya).abs() < 0.75 {
        ya = l.m.y / l.m.n;
        yb = ya;
    }
    [a as f32, ya as f32 + 0.5, b as f32, yb as f32 + 0.5]
}

/// Perpotongan garis yang memuat dua ruas.
fn crossing(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 2]> {
    let (r, s) = ([a[2] - a[0], a[3] - a[1]], [b[2] - b[0], b[3] - b[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    (den.abs() > 1e-3).then(|| {
        let t = ((b[0] - a[0]) * s[1] - (b[1] - a[1]) * s[0]) / den;
        [a[0] + r[0] * t, a[1] + r[1] * t]
    })
}

/// Ujung ruas yang berhenti di dekat garis tegak lurusnya ditarik tepat ke titik potongnya,
/// agar sudut punya satu titik snap dan Ruangan tidak bocor. `axis` 0: `lines` mendatar.
fn join_ends(lines: &mut [[f32; 4]], others: &[[f32; 4]], axis: usize, tol: f32) {
    let cross = 1 - axis;
    let low = |o: &[f32; 4]| o[axis].min(o[axis + 2]);
    let mut sorted: Vec<&[f32; 4]> = others.iter().collect();
    sorted.sort_by(|a, b| low(a).total_cmp(&low(b)));
    let widest = others
        .iter()
        .map(|o| (o[axis + 2] - o[axis]).abs())
        .fold(0.0, f32::max);
    for line in lines {
        let original = *line;
        for end in [0, 2] {
            let p = [original[end], original[end + 1]];
            let from = sorted.partition_point(|o| low(o) < p[axis] - tol - widest);
            let near = sorted[from..]
                .iter()
                .take_while(|o| low(o) <= p[axis] + tol)
                .filter_map(|o| {
                    let q = crossing(original, **o)?;
                    let inside = q[cross] >= o[cross] - tol && q[cross] <= o[cross + 2] + tol;
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    (inside && d <= tol).then_some((d, q))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, q)) = near {
                line[end] = q[0];
                line[end + 1] = q[1];
            }
        }
    }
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
    let keep = |l: &Band| l.x1 - l.x0 + 1 >= p.min_len;
    let horiz: Vec<Band> = merge_collinear(
        horizontal_bands(&bin, w, h, p, &mut |f| keep_going(f * 0.5))?,
        p,
    )
    .into_iter()
    .filter(keep)
    .collect();
    let tb = transpose(&bin, w, h);
    let vert: Vec<Band> = merge_collinear(
        horizontal_bands(&tb, h, w, p, &mut |f| keep_going(0.5 + f * 0.5))?,
        p,
    )
    .into_iter()
    .filter(keep)
    .collect();
    let mut flat: Vec<[f32; 4]> = horiz.iter().map(segment).collect();
    let mut upright: Vec<[f32; 4]> = vert
        .iter()
        .map(segment)
        .map(|[a, b, c, d]| [b, a, d, c])
        .collect();
    let tol = p.max_thick as f32;
    let before = flat.clone();
    join_ends(&mut flat, &upright, 0, tol);
    join_ends(&mut upright, &before, 1, tol);
    let mut segs = flat;
    segs.extend(upright);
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

    /// Pindaian miring sekitar 1,5 derajat: tiap garis tetap satu ruas mengikuti miringnya,
    /// dan sudutnya satu titik.
    #[test]
    fn skewed_lines_survive_and_meet_at_one_corner() {
        let (w, h) = (500usize, 400usize);
        let mut gray = vec![255u8; w * h];
        let slope = 0.026;
        for x in 60..420 {
            let y = (60.0 + slope * (x - 60) as f64).round() as usize;
            gray[y * w + x] = 0;
            gray[(y + 1) * w + x] = 0;
        }
        for y in 60..340 {
            let x = (60.0 - slope * (y - 60) as f64).round() as usize;
            gray[y * w + x] = 0;
            gray[y * w + x + 1] = 0;
        }
        let p = Params::for_scale(3.0, 0.18);
        let found = vectorize(&gray, w, h, &p, &[], |_| true).unwrap();
        assert_eq!(
            (found.horizontal, found.vertical),
            (1, 1),
            "{:?}",
            found.segs
        );
        let [top, left] = [found.segs[0], found.segs[1]];
        assert!(
            (top[3] - top[1] - 360.0 * slope as f32).abs() < 2.0,
            "{top:?}"
        );
        assert_eq!([top[0], top[1]], [left[0], left[1]], "sudut satu titik");
        assert!(
            (top[0] - 61.0).abs() < 2.0 && (top[1] - 61.0).abs() < 2.0,
            "{top:?}"
        );
    }

    /// Garis panjang yang menempel arsiran tidak ikut dibuang bersama arsirannya.
    #[test]
    fn line_along_a_hatched_block_is_kept() {
        let (w, h) = (300usize, 100usize);
        let mut gray = vec![255u8; w * h];
        for x in 20..280 {
            gray[30 * w + x] = 0;
        }
        for y in 31..70 {
            for x in 120..160 {
                if (x + y) % 4 < 2 {
                    gray[y * w + x] = 0;
                }
            }
        }
        let p = Params::for_scale(3.0, 0.18);
        let found = vectorize(&gray, w, h, &p, &[], |_| true).unwrap();
        assert!(
            found
                .segs
                .iter()
                .any(|s| s[2] - s[0] > 250.0 && (s[1] - 30.5).abs() < 1.0),
            "{:?}",
            found.segs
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
