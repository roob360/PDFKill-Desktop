//! Cari bentuk yang sama dengan contoh (template matching, korelasi silang ternormalisasi) pada
//! citra keabuan. Port dari `PDFKill/src/pdf/template.js`. Tahan perubahan terang gelap; tidak
//! tahan skala berbeda dan putaran selain kelipatan 90 derajat.

#[derive(Clone)]
pub struct Img {
    pub gray: Vec<u8>,
    pub w: usize,
    pub h: usize,
}

impl Img {
    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Img {
        let (x1, y1) = (x1.min(self.w), y1.min(self.h));
        let (cw, ch) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut gray = Vec::with_capacity(cw * ch);
        for y in 0..ch {
            gray.extend_from_slice(&self.gray[(y0 + y) * self.w + x0..(y0 + y) * self.w + x1]);
        }
        Img { gray, w: cw, h: ch }
    }

    fn downscale(&self, f: usize) -> Img {
        if f <= 1 {
            return self.clone();
        }
        let (nw, nh) = (self.w / f, self.h / f);
        let mut gray = vec![0u8; nw * nh];
        for y in 0..nh {
            for x in 0..nw {
                let mut s = 0u32;
                for dy in 0..f {
                    let row = (y * f + dy) * self.w + x * f;
                    s += self.gray[row..row + f]
                        .iter()
                        .map(|&v| u32::from(v))
                        .sum::<u32>();
                }
                gray[y * nw + x] = (f64::from(s) / (f * f) as f64).round() as u8;
            }
        }
        Img { gray, w: nw, h: nh }
    }

    fn rotate90(&self) -> Img {
        let mut gray = vec![0u8; self.w * self.h];
        for y in 0..self.h {
            for x in 0..self.w {
                gray[x * self.h + (self.h - 1 - y)] = self.gray[y * self.w + x];
            }
        }
        Img {
            gray,
            w: self.h,
            h: self.w,
        }
    }
}

struct Prepared {
    w: usize,
    h: usize,
    n: f64,
    mean: f64,
    zero: Vec<f32>,
    norm: f64,
    std: f64,
}

fn prepare(t: &Img) -> Prepared {
    let n = t.w * t.h;
    let mean = t.gray.iter().map(|&v| f64::from(v)).sum::<f64>() / n as f64;
    let zero: Vec<f32> = t
        .gray
        .iter()
        .map(|&v| (f64::from(v) - mean) as f32)
        .collect();
    let ss: f64 = zero.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
    Prepared {
        w: t.w,
        h: t.h,
        n: n as f64,
        mean,
        zero,
        norm: ss.sqrt(),
        std: (ss / n as f64).sqrt(),
    }
}

struct Integral {
    s: Vec<f64>,
    q: Vec<f64>,
    stride: usize,
}

fn integral(img: &Img) -> Integral {
    let stride = img.w + 1;
    let (mut s, mut q) = (
        vec![0.0; stride * (img.h + 1)],
        vec![0.0; stride * (img.h + 1)],
    );
    for y in 0..img.h {
        let (mut rs, mut rq) = (0.0, 0.0);
        for x in 0..img.w {
            let v = f64::from(img.gray[y * img.w + x]);
            rs += v;
            rq += v * v;
            s[(y + 1) * stride + x + 1] = s[y * stride + x + 1] + rs;
            q[(y + 1) * stride + x + 1] = q[y * stride + x + 1] + rq;
        }
    }
    Integral { s, q, stride }
}

/// NCC jendela di (x, y), atau -1 bila disaring (terlalu terang atau gelap, datar, kontras beda).
fn score_at(
    img: &Img,
    i: &Integral,
    t: &Prepared,
    x: usize,
    y: usize,
    (mean_tol, lo, hi): (f64, f64, f64),
) -> f64 {
    let (r0, r1) = (y * i.stride, (y + t.h) * i.stride);
    let rect = |a: &[f64]| a[r1 + x + t.w] - a[r0 + x + t.w] - a[r1 + x] + a[r0 + x];
    let sum = rect(&i.s);
    if (sum / t.n - t.mean).abs() > mean_tol {
        return -1.0;
    }
    let var_sum = rect(&i.q) - sum * sum / t.n;
    if var_sum <= 1.0 {
        return -1.0;
    }
    let std = (var_sum / t.n).sqrt();
    if std < t.std * lo || std > t.std * hi {
        return -1.0;
    }
    let mut num = 0.0f64;
    for j in 0..t.h {
        let (gi, ti) = ((y + j) * img.w + x, j * t.w);
        let row = &img.gray[gi..gi + t.w];
        num += row
            .iter()
            .zip(&t.zero[ti..ti + t.w])
            .map(|(&g, &z)| f64::from(g) * f64::from(z))
            .sum::<f64>();
    }
    num / (var_sum.sqrt() * t.norm)
}

#[derive(Clone, Debug)]
pub struct Hit {
    /// Sudut kiri atas dan ukuran kotak, piksel citra penuh.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub score: f64,
    /// Berapa kali contoh diputar 90 derajat searah jarum jam agar cocok (0..4).
    pub turns: u8,
}

struct Found {
    turns: u8,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    ow: usize,
    oh: usize,
    score: f64,
}

/// Korelasi dua citra seukuran hampir sempurna.
fn same_look(a: &Img, b: &Img) -> bool {
    if (a.w, a.h) != (b.w, b.h) {
        return false;
    }
    let mean = |i: &Img| i.gray.iter().map(|&v| f64::from(v)).sum::<f64>() / i.gray.len() as f64;
    let (ma, mb) = (mean(a), mean(b));
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (&x, &y) in a.gray.iter().zip(&b.gray) {
        let (x, y) = (f64::from(x) - ma, f64::from(y) - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab >= 0.97 * (aa * bb).sqrt()
}

/// Cari `templates` di `img`. `max_side` = sisi terpanjang contoh sesudah diperkecil.
/// `keep_going` dipanggil tiap baris; `false` membatalkan (hasil sementara dibuang).
pub fn find_matches(
    img: &Img,
    templates: &[Img],
    threshold: f64,
    max_side: usize,
    mut keep_going: impl FnMut(f64) -> bool,
) -> Result<Vec<Hit>, String> {
    if templates.is_empty() {
        return Ok(Vec::new());
    }
    let f = templates
        .iter()
        .map(|t| t.w.max(t.h).div_ceil(max_side))
        .max()
        .unwrap_or(1)
        .max(1);
    let small = img.downscale(f);
    let big = integral(&small);
    struct Variant {
        p: Prepared,
        img: Img,
        ow: usize,
        oh: usize,
        turns: u8,
    }
    let mut variants = Vec::new();
    for t in templates {
        let d = t.downscale(f);
        if d.w < 4 || d.h < 4 {
            continue;
        }
        // Empat arah; arah yang tampak sama (simbol simetris) tidak dicari dua kali.
        let mut seen: Vec<Img> = Vec::new();
        let mut r = d;
        for turns in 0..4u8 {
            if turns > 0 {
                r = r.rotate90();
            }
            if seen.iter().any(|s| same_look(s, &r)) {
                continue;
            }
            seen.push(r.clone());
            let (ow, oh) = if turns % 2 == 0 {
                (t.w, t.h)
            } else {
                (t.h, t.w)
            };
            variants.push(Variant {
                p: prepare(&r),
                img: r.clone(),
                ow,
                oh,
                turns,
            });
        }
    }
    if variants.is_empty() {
        return Err("Contoh terlalu kecil. Tarik kotak yang lebih besar di sekitar elemen.".into());
    }
    let mut found: Vec<Found> = Vec::new();
    let (w, h) = (small.w, small.h);
    let total = (variants.len() * h) as f64;
    let mut done = 0.0;
    for v in &variants {
        if w < v.p.w || h < v.p.h {
            done += h as f64;
            continue;
        }
        let (max_x, max_y) = (w - v.p.w, h - v.p.h);
        let full = |x: usize, y: usize| score_at(&small, &big, &v.p, x, y, (60.0, 0.4, 2.5));
        let mut push = |x: usize, y: usize, score: f64| {
            found.push(Found {
                turns: v.turns,
                x,
                y,
                w: v.p.w,
                h: v.p.h,
                ow: v.ow,
                oh: v.oh,
                score,
            })
        };
        if v.p.w.min(v.p.h) >= 16 {
            // Kasar lalu halus: cari pada citra dan contoh yang diperkecil 2x, haluskan di sekitar calon.
            let s2 = small.downscale(2);
            let i2 = integral(&s2);
            let t2 = prepare(&v.img.downscale(2));
            if s2.w >= t2.w && s2.h >= t2.h {
                for y2 in 0..=s2.h - t2.h {
                    if !keep_going((done + y2 as f64 * 2.0) / total) {
                        return Err("Pencarian dibatalkan".into());
                    }
                    for x2 in 0..=s2.w - t2.w {
                        if score_at(&s2, &i2, &t2, x2, y2, (70.0, 0.35, 3.0)) < threshold - 0.15 {
                            continue;
                        }
                        let mut best = (-1.0, 0, 0);
                        for dy in -2i64..=2 {
                            for dx in -2i64..=2 {
                                let (xx, yy) = (x2 as i64 * 2 + dx, y2 as i64 * 2 + dy);
                                if xx < 0 || yy < 0 || xx > max_x as i64 || yy > max_y as i64 {
                                    continue;
                                }
                                let sc = full(xx as usize, yy as usize);
                                if sc > best.0 {
                                    best = (sc, xx as usize, yy as usize);
                                }
                            }
                        }
                        if best.0 >= threshold {
                            push(best.1, best.2, best.0);
                        }
                    }
                }
            }
        } else {
            for y in 0..=max_y {
                if !keep_going((done + y as f64) / total) {
                    return Err("Pencarian dibatalkan".into());
                }
                for x in 0..=max_x {
                    let score = full(x, y);
                    if score >= threshold {
                        push(x, y, score);
                    }
                }
            }
        }
        done += h as f64;
    }
    // Buang tumpang tindih: skor tertinggi menang, jarak minimum 0,6 sisi terpendek contoh.
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<(f64, f64, Found)> = Vec::new();
    for c in found {
        let (cx, cy) = (c.x as f64 + c.w as f64 / 2.0, c.y as f64 + c.h as f64 / 2.0);
        let d = (c.w.min(c.h) as f64 * 0.6).max(1.0);
        if kept.iter().any(|(kx, ky, _)| (kx - cx).hypot(ky - cy) < d) {
            continue;
        }
        kept.push((cx, cy, c));
    }
    Ok(kept
        .into_iter()
        .map(|(_, _, c)| Hit {
            x: (c.x * f) as f64,
            y: (c.y * f) as f64,
            w: c.ow as f64,
            h: c.oh as f64,
            score: c.score,
            turns: c.turns,
        })
        .collect())
}

/// Sisi terpanjang render awal (piksel) dan batas render ulang untuk simbol kecil.
const BASE_SIDE: f32 = 3000.0;
const MAX_SIDE: f32 = 6000.0;
/// Contoh yang lebih kecil dari ini (piksel) memicu render ulang lebih tajam.
const MIN_TEMPLATE: usize = 28;

impl crate::viewer::Viewer {
    /// Cari semua simbol serupa kotak contoh (titik halaman) di halaman itu, di utas lain.
    pub(crate) fn run_find(&mut self, ctx: &eframe::egui::Context) {
        let Some((page, a, b, area)) = self.find_request.take() else {
            return;
        };
        let Some(project) = &self.project else {
            return;
        };
        let pdf = project.pdf.clone();
        let calib = project.takeoff.detect_log().calib;
        let (slot, ctx) = (self.find_slot.clone(), ctx.clone());
        self.start_task(move || {
            crate::background::Task::spawn("Mencari simbol serupa", 100, ctx, move |progress| {
                // Simbol kecil: render ulang lebih tajam supaya contoh cukup besar untuk dicocokkan.
                let mut side = BASE_SIDE;
                let (mut pic, mut scale) = crate::render::page_to_pic_with(pdf.clone(), page, |w, h| side / w.max(h))?;
                let mut s = f64::from(scale);
                let grab = |pic: &crate::ocr::Pic, s: f64| {
                    let img = Img { gray: crate::deskew::gray(&pic.data), w: pic.w, h: pic.h };
                    let (x0, x1) = (a[0].min(b[0]) * s, a[0].max(b[0]) * s);
                    let (y0, y1) = (a[1].min(b[1]) * s, a[1].max(b[1]) * s);
                    let t = img.crop(x0.floor() as usize, y0.floor() as usize, x1.ceil() as usize, y1.ceil() as usize);
                    (img, t)
                };
                let (mut img, mut template) = grab(&pic, s);
                let small = template.w.min(template.h);
                if (2..MIN_TEMPLATE).contains(&small) {
                    side = (side * MIN_TEMPLATE as f32 / small as f32).min(MAX_SIDE);
                    (pic, scale) = crate::render::page_to_pic_with(pdf, page, |w, h| side / w.max(h))?;
                    s = f64::from(scale);
                    (img, template) = grab(&pic, s);
                }
                if template.w < 6 || template.h < 6 {
                    return Err("Kotak contoh terlalu kecil. Perbesar tampilan lalu tarik kotak di sekitar satu elemen.".into());
                }
                if template.w > 400 || template.h > 400 {
                    return Err("Kotak contoh terlalu besar. Tarik kotak yang pas di sekitar satu elemen.".into());
                }
                let threshold = calib.as_ref().map_or(0.8, |c| c.threshold);
                // shortcut: contoh pelajaran hanya dipakai bila skala render sama (+-15%), kalau tidak dilewati.
                let usable = |list: &[crate::detect_log::Packed]| -> Vec<Img> {
                    list.iter().filter(|p| (p.scale / s - 1.0).abs() < 0.15).filter_map(|p| p.unpack()).collect()
                };
                let mut templates = vec![template.clone()];
                if let Some(c) = &calib {
                    templates.extend(usable(&c.templates));
                }
                let mut shown = 0;
                let (ox, oy, cropped) = match &area {
                    Some(poly) => {
                        let lo = |f: fn(f64, f64) -> f64, k: usize| poly.iter().map(|p| p[k]).fold(poly[0][k], f);
                        let (x0, y0) = ((lo(f64::min, 0) * s).floor().max(0.0) as usize, (lo(f64::min, 1) * s).floor().max(0.0) as usize);
                        (x0 as f64, y0 as f64, Some(img.crop(x0, y0, (lo(f64::max, 0) * s).ceil() as usize, (lo(f64::max, 1) * s).ceil() as usize)))
                    }
                    None => (0.0, 0.0, None),
                };
                let target = cropped.as_ref().unwrap_or(&img);
                if target.w < 8 || target.h < 8 {
                    return Err("Area terlalu kecil. Ubah area.".into());
                }
                let mut hits = find_matches(target, &templates, threshold, 24, |f| {
                    while shown < ((f * 90.0) as usize).min(89) {
                        progress.step();
                        shown += 1;
                    }
                    !progress.cancelled()
                })?;
                // Yang mirip contoh salah pelajaran dibuang.
                let negatives = calib.as_ref().map(|c| usable(&c.negatives)).unwrap_or_default();
                if !negatives.is_empty() {
                    let wrong = find_matches(target, &negatives, 0.9, 24, |_| !progress.cancelled())?;
                    hits.retain(|h| {
                        let (cx, cy) = (h.x + h.w / 2.0, h.y + h.h / 2.0);
                        !wrong.iter().any(|n| (n.x + n.w / 2.0 - cx).hypot(n.y + n.h / 2.0 - cy) < h.w.min(h.h) * 0.6)
                    });
                }
                for h in &mut hits {
                    h.x += ox;
                    h.y += oy;
                }
                // Area bebas: hanya yang pusatnya di dalam bentuk.
                if let Some(poly) = &area {
                    hits.retain(|h| inside(poly, [(h.x + h.w / 2.0) / s, (h.y + h.h / 2.0) / s]));
                }
                let found = hits
                    .iter()
                    .map(|h| crate::detect_log::Found {
                        page,
                        x: (h.x + h.w / 2.0) / s,
                        y: (h.y + h.h / 2.0) / s,
                        w: h.w / s,
                        h: h.h / s,
                        score: (h.score * 1000.0).round() / 1000.0,
                        turns: h.turns,
                    })
                    .collect();
                let run = crate::detect_log::Run { date: String::new(), item: 0, threshold, template: crate::detect_log::Packed::pack(&template, s), found };
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some((page, crate::detect_log::Outcome { run, sample: template }));
                }
                Ok(String::new())
            })
        });
    }
}

/// Titik di dalam poligon (pembagian sinar).
pub(crate) fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut in_ = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            in_ = !in_;
        }
        j = i;
    }
    in_
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_in_polygon() {
        let l = [
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [5.0, 10.0],
            [5.0, 5.0],
            [0.0, 5.0],
        ];
        assert!(inside(&l, [2.0, 2.0]) && inside(&l, [8.0, 8.0]));
        assert!(!inside(&l, [2.0, 8.0]));
    }

    /// Halaman putih dengan tiga persegi hitam beringsut; contoh = satu persegi.
    #[test]
    fn finds_all_copies_of_a_square() {
        let (w, h) = (300usize, 200usize);
        let mut gray = vec![255u8; w * h];
        let squares = [(40usize, 30usize), (150, 100), (230, 40)];
        for &(sx, sy) in &squares {
            for y in sy..sy + 24 {
                for x in sx..sx + 24 {
                    gray[y * w + x] = 0;
                }
            }
        }
        let img = Img { gray, w, h };
        let template = img.crop(36, 26, 68, 58);
        let hits = find_matches(&img, &[template], 0.8, 24, |_| true).unwrap();
        assert_eq!(hits.len(), 3, "{hits:?}");
        for (sx, sy) in squares {
            assert!(hits.iter().any(|hit| (hit.x + 4.0 - sx as f64).abs() <= 4.0
                && (hit.y + 4.0 - sy as f64).abs() <= 4.0));
        }
    }

    #[test]
    fn rotated_copy_is_reported_with_its_turns() {
        // Huruf L: batang tegak dan alas.
        let mut shape = Img {
            gray: vec![255; 30 * 20],
            w: 30,
            h: 20,
        };
        for y in 2..18 {
            for x in 2..28 {
                if x < 8 || y >= 13 {
                    shape.gray[y * 30 + x] = 0;
                }
            }
        }
        let mut page = Img {
            gray: vec![255; 200 * 100],
            w: 200,
            h: 100,
        };
        let quarter = shape.rotate90();
        let half = quarter.rotate90();
        let parts = [
            (shape.clone(), 10),
            (quarter, 60),
            (half.clone(), 100),
            (half.rotate90(), 150),
        ];
        for (part, ox) in parts {
            for y in 0..part.h {
                for x in 0..part.w {
                    page.gray[(30 + y) * 200 + ox + x] = part.gray[y * part.w + x];
                }
            }
        }
        let mut hits = find_matches(&page, &[shape], 0.9, 40, |_| true).unwrap();
        hits.sort_by(|a, b| a.x.total_cmp(&b.x));
        let turns: Vec<u8> = hits.iter().map(|h| h.turns).collect();
        assert_eq!(turns, [0, 1, 2, 3], "{hits:?}");
    }
}
