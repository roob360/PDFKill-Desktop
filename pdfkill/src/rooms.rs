//! Deteksi ruangan satu klik. Port dari `PDFKill/src/engineering/rooms.js`.
//! Garis vektor halaman digambar ke kisi piksel, dikembangkan sebesar celah (pintu), area diisi dari
//! titik klik, dikembalikan ke ukuran semula, lalu batasnya ditelusuri menjadi poligon.
//! Hasilnya usulan: pemilik tetap memeriksa titiknya.

const MAX_SIDE: f64 = 1600.0;

pub struct Room {
    pub pts: Vec<[f64; 2]>,
    /// `true` bila luas berubah-ubah menurut resolusi kisi (perlu dicek).
    pub low_confidence: bool,
}

#[derive(Debug, PartialEq)]
pub enum Miss {
    Leak,
    Empty,
    Tiny,
    Inconsistent,
}

impl Miss {
    pub fn message(&self) -> &'static str {
        match self {
            Miss::Leak => "Ruangan tidak tertutup; coba klik di ruangan yang dindingnya utuh",
            Miss::Empty => "Klik di luar halaman",
            Miss::Tiny => "Ruangan terlalu kecil",
            Miss::Inconsistent => "Batas ruangan tidak stabil (garis putus); gambar manual",
        }
    }
}

type Seg = [[f64; 2]; 2];

fn draw_line(mask: &mut [u8], w: usize, h: usize, a: [f64; 2], b: [f64; 2]) {
    let (mut x0, mut y0) = (a[0].round() as i64, a[1].round() as i64);
    let (x1, y1) = (b[0].round() as i64, b[1].round() as i64);
    let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    for _ in 0..100_000 {
        if x0 >= 0 && x0 < w as i64 && y0 >= 0 && y0 < h as i64 {
            mask[y0 as usize * w + x0 as usize] = 1;
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// Kembangkan mask `r` piksel (kotak Chebyshev, dua lintasan terpisah).
fn dilate(src: &[u8], w: usize, h: usize, r: i64) -> Vec<u8> {
    if r <= 0 {
        return src.to_vec();
    }
    let (mut tmp, mut out) = (vec![0u8; w * h], vec![0u8; w * h]);
    for y in 0..h {
        let mut last = -1_000_000_000i64;
        for x in 0..w {
            if src[y * w + x] != 0 {
                last = x as i64;
            }
            if x as i64 - last <= r {
                tmp[y * w + x] = 1;
            }
        }
        last = 1_000_000_000;
        for x in (0..w).rev() {
            if src[y * w + x] != 0 {
                last = x as i64;
            }
            if last - x as i64 <= r {
                tmp[y * w + x] = 1;
            }
        }
    }
    for x in 0..w {
        let mut last = -1_000_000_000i64;
        for y in 0..h {
            if tmp[y * w + x] != 0 {
                last = y as i64;
            }
            if y as i64 - last <= r {
                out[y * w + x] = 1;
            }
        }
        last = 1_000_000_000;
        for y in (0..h).rev() {
            if tmp[y * w + x] != 0 {
                last = y as i64;
            }
            if last - y as i64 <= r {
                out[y * w + x] = 1;
            }
        }
    }
    out
}

/// Isi 4 arah dari (sx, sy) pada sel kosong. Hasil: (area, menyentuh tepi).
fn flood(blocked: &[u8], w: usize, h: usize, sx: usize, sy: usize) -> (Vec<u8>, bool) {
    let mut region = vec![0u8; w * h];
    let mut stack = vec![sy * w + sx];
    region[sy * w + sx] = 1;
    let mut touches = false;
    while let Some(i) = stack.pop() {
        let (x, y) = (i % w, i / w);
        if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
            touches = true;
        }
        let mut visit = |j: usize| {
            if blocked[j] == 0 && region[j] == 0 {
                region[j] = 1;
                stack.push(j);
            }
        };
        if x > 0 {
            visit(i - 1);
        }
        if x < w - 1 {
            visit(i + 1);
        }
        if y > 0 {
            visit(i - w);
        }
        if y < h - 1 {
            visit(i + w);
        }
    }
    (region, touches)
}

/// Kembalikan area yang menyusut akibat pengembangan garis, tanpa menimpa dinding asli, lalu
/// bersihkan tonjolan sempit yang menembus celah pintu (pembukaan morfologi).
fn regrow(region: &[u8], wall: &[u8], w: usize, h: usize, r: i64) -> Vec<u8> {
    if r <= 0 {
        return region.to_vec();
    }
    let mut grown = dilate(region, w, h, r);
    for (g, wl) in grown.iter_mut().zip(wall) {
        if *wl != 0 {
            *g = 0;
        }
    }
    let inv: Vec<u8> = grown.iter().map(|&v| u8::from(v == 0)).collect();
    let mut eroded = dilate(&inv, w, h, r);
    for v in &mut eroded {
        *v = u8::from(*v == 0);
    }
    let mut opened = dilate(&eroded, w, h, r);
    for (i, o) in opened.iter_mut().enumerate() {
        if wall[i] != 0 || grown[i] == 0 {
            *o = 0;
        }
    }
    opened
}

/// Telusuri batas luar area menjadi sudut `[x, y]` (sumbu y ke bawah).
fn trace(region: &[u8], w: usize, h: usize) -> Vec<[i64; 2]> {
    let at = |x: i64, y: i64| {
        x >= 0
            && y >= 0
            && (x as usize) < w
            && (y as usize) < h
            && region[y as usize * w + x as usize] == 1
    };
    let Some(start) = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .find(|&(x, y)| at(x as i64, y as i64))
    else {
        return Vec::new();
    };
    const DX: [i64; 4] = [1, 0, -1, 0];
    const DY: [i64; 4] = [0, 1, 0, -1];
    let (sx, sy) = (start.0 as i64, start.1 as i64);
    let (mut x, mut y, mut d) = (sx, sy, 0usize);
    let mut pts = Vec::new();
    for _ in 0..(4 * w * h + 8) {
        x += DX[d];
        y += DY[d];
        let (left, right) = match d {
            0 => (at(x, y - 1), at(x, y)),
            1 => (at(x, y), at(x - 1, y)),
            2 => (at(x - 1, y), at(x - 1, y - 1)),
            _ => (at(x - 1, y - 1), at(x, y - 1)),
        };
        let nd = if left {
            (d + 3) % 4
        } else if right {
            d
        } else {
            (d + 1) % 4
        };
        if nd != d {
            pts.push([x, y]);
        }
        d = nd;
        if x == sx && y == sy && d == 0 {
            break;
        }
    }
    pts
}

fn simplify_open(arr: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if arr.len() < 3 {
        return arr.to_vec();
    }
    let (p, q) = (arr[0], arr[arr.len() - 1]);
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let len = dx.hypot(dy).max(1e-12);
    let (mut best, mut at) = (-1.0, 0);
    for (i, a) in arr.iter().enumerate().take(arr.len() - 1).skip(1) {
        let d = (dy * a[0] - dx * a[1] + q[0] * p[1] - q[1] * p[0]).abs() / len;
        if d > best {
            best = d;
            at = i;
        }
    }
    if best <= tol {
        return vec![p, q];
    }
    let mut left = simplify_open(&arr[..=at], tol);
    left.pop();
    left.extend(simplify_open(&arr[at..], tol));
    left
}

/// Sederhanakan poligon tertutup (Douglas-Peucker), toleransi dalam satuan titik.
pub fn simplify_closed(pts: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let far = (0..pts.len())
        .max_by(|&i, &j| {
            let d = |k: usize| (pts[k][0] - pts[0][0]).hypot(pts[k][1] - pts[0][1]);
            d(i).total_cmp(&d(j))
        })
        .unwrap_or(0);
    let mut first = simplify_open(&pts[..=far], tol);
    let mut second_in = pts[far..].to_vec();
    second_in.push(pts[0]);
    let mut second = simplify_open(&second_in, tol);
    first.pop();
    second.pop();
    first.extend(second);
    first
}

pub fn area(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    let sum: f64 = (0..n)
        .map(|i| pts[i][0] * pts[(i + 1) % n][1] - pts[(i + 1) % n][0] * pts[i][1])
        .sum();
    sum.abs() / 2.0
}

fn detect_at(
    segs: &[Seg],
    click: [f64; 2],
    size: (f64, f64),
    max_side: f64,
) -> Result<(Vec<[f64; 2]>, f64), Miss> {
    const GAPS: [f64; 4] = [30.0, 16.0, 8.0, 0.0];
    let res = size.0.max(size.1) / max_side;
    let (w, h) = (
        (size.0 / res).ceil() as usize + 2,
        (size.1 / res).ceil() as usize + 2,
    );
    let mut wall = vec![0u8; w * h];
    let px = |p: [f64; 2]| [p[0] / res + 1.0, p[1] / res + 1.0];
    for s in segs {
        draw_line(&mut wall, w, h, px(s[0]), px(s[1]));
    }
    let (cx, cy) = (
        (click[0] / res + 1.0).round() as i64,
        (click[1] / res + 1.0).round() as i64,
    );
    if cx < 1 || cy < 1 || cx >= w as i64 - 1 || cy >= h as i64 - 1 {
        return Err(Miss::Empty);
    }
    for gap in GAPS {
        let r = (gap / res / 2.0).ceil() as i64;
        let blocked = dilate(&wall, w, h, r);
        let (mut sx, mut sy) = (cx, cy);
        if blocked[sy as usize * w + sx as usize] != 0 {
            let mut found = false;
            'near: for rad in 1..=6i64 {
                for dy in -rad..=rad {
                    for dx in -rad..=rad {
                        let (x, y) = (cx + dx, cy + dy);
                        if x > 0
                            && y > 0
                            && x < w as i64 - 1
                            && y < h as i64 - 1
                            && blocked[y as usize * w + x as usize] == 0
                        {
                            (sx, sy, found) = (x, y, true);
                            break 'near;
                        }
                    }
                }
            }
            if !found {
                continue;
            }
        }
        let (region, touches) = flood(&blocked, w, h, sx as usize, sy as usize);
        if touches {
            continue;
        }
        let region = regrow(&region, &wall, w, h, r);
        let outline: Vec<[f64; 2]> = trace(&region, w, h)
            .into_iter()
            .map(|[x, y]| [(x - 1) as f64 * res, (y - 1) as f64 * res])
            .collect();
        let pts = simplify_closed(&outline, (1.2 * res).max(0.8));
        if pts.len() < 3 {
            return Err(Miss::Tiny);
        }
        let a = area(&pts);
        if a < 4.0 {
            return Err(Miss::Tiny);
        }
        return Ok((pts, a));
    }
    Err(Miss::Leak)
}

/// Deteksi ruangan di `click` (satuan titik, y ke bawah) dengan gerbang keyakinan: hasil diperiksa
/// ulang pada dua resolusi kisi lain; luas yang berubah-ubah ditolak atau diberi tanda rendah.
pub fn detect(segs: &[Seg], click: [f64; 2], size: (f64, f64)) -> Result<Room, Miss> {
    let (pts, main) = detect_at(segs, click, size, MAX_SIDE)?;
    let mut areas = vec![main];
    for f in [0.7, 1.4] {
        match detect_at(segs, click, size, (MAX_SIDE * f).round()) {
            Ok((_, a)) => areas.push(a),
            Err(_) => return Err(Miss::Inconsistent),
        }
    }
    let spread = (areas.iter().copied().fold(f64::MIN, f64::max)
        - areas.iter().copied().fold(f64::MAX, f64::min))
        / main;
    if spread > 0.12 {
        return Err(Miss::Inconsistent);
    }
    Ok(Room {
        pts,
        low_confidence: spread > 0.04,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Seg> {
        vec![
            [[x0, y0], [x1, y0]],
            [[x1, y0], [x1, y1]],
            [[x1, y1], [x0, y1]],
            [[x0, y1], [x0, y0]],
        ]
    }

    #[test]
    fn closed_room_is_found_with_its_area() {
        let room = detect(
            &rect(100.0, 100.0, 300.0, 250.0),
            [200.0, 170.0],
            (500.0, 400.0),
        )
        .unwrap();
        assert!(
            (area(&room.pts) - 200.0 * 150.0).abs() / (200.0 * 150.0) < 0.05,
            "{}",
            area(&room.pts)
        );
    }

    #[test]
    fn open_room_leaks() {
        let mut segs = rect(100.0, 100.0, 300.0, 250.0);
        segs.remove(1);
        segs.remove(1);
        assert_eq!(
            detect(&segs, [200.0, 170.0], (500.0, 400.0)).err(),
            Some(Miss::Leak)
        );
    }

    #[test]
    fn door_gap_is_closed() {
        let mut segs = rect(100.0, 100.0, 300.0, 250.0);
        segs[0] = [[100.0, 100.0], [190.0, 100.0]];
        segs.push([[210.0, 100.0], [300.0, 100.0]]);
        let room = detect(&segs, [200.0, 170.0], (500.0, 400.0)).unwrap();
        assert!(area(&room.pts) > 25_000.0);
    }
}
