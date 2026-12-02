//! Koreksi perspektif dan skala. Port dari `PDFKill/src/pdf/rectify.js`.
//! Empat sudut persegi panjang bergambar miring (kiri atas, kanan atas, kanan bawah, kiri bawah,
//! satuan titik halaman, y ke bawah) dipetakan ke persegi panjang tegak lewat homografi. Halaman
//! diganti gambar hasil warp, dengan skala mendatar dan tegak yang sama.

use lopdf::{Document, Object, Stream, dictionary};

type P = [f64; 2];
type H = [f64; 9];

fn solve(a: &mut [[f64; 9]; 8]) -> Result<[f64; 8], String> {
    const N: usize = 8;
    for c in 0..N {
        let p = (c..N)
            .max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))
            .unwrap_or(c);
        if a[p][c].abs() < 1e-12 {
            return Err(
                "Empat titik tidak membentuk segi empat yang sah (ada yang segaris atau berimpit)"
                    .into(),
            );
        }
        a.swap(c, p);
        for r in c + 1..N {
            let f = a[r][c] / a[c][c];
            for k in c..=N {
                a[r][k] -= f * a[c][k];
            }
        }
    }
    let mut x = [0.0; N];
    for r in (0..N).rev() {
        let s: f64 = (r + 1..N).map(|k| a[r][k] * x[k]).sum();
        x[r] = (a[r][N] - s) / a[r][r];
    }
    Ok(x)
}

/// Homografi (baris demi baris, h33 = 1) yang memetakan `src[i]` ke `dst[i]`.
pub fn homography(src: &[P; 4], dst: &[P; 4]) -> Result<H, String> {
    let mut a = [[0.0; 9]; 8];
    for i in 0..4 {
        let ([x, y], [u, v]) = (src[i], dst[i]);
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    let h = solve(&mut a)?;
    Ok([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0])
}

pub fn apply_h(h: &H, [x, y]: P) -> P {
    let w = h[6] * x + h[7] * y + h[8];
    [
        (h[0] * x + h[1] * y + h[2]) / w,
        (h[3] * x + h[4] * y + h[5]) / w,
    ]
}

fn invert(h: &H) -> Result<H, String> {
    let [a, b, c, d, e, f, g, hh, i] = *h;
    let (aa, bb, cc) = (e * i - f * hh, -(d * i - f * g), d * hh - e * g);
    let det = a * aa + b * bb + c * cc;
    if det.abs() < 1e-14 {
        return Err("Transformasi tidak bisa dibalik".into());
    }
    Ok([
        aa / det,
        -(b * i - c * hh) / det,
        (b * f - c * e) / det,
        bb / det,
        (a * i - c * g) / det,
        -(a * f - c * d) / det,
        cc / det,
        -(a * hh - b * g) / det,
        (a * e - b * d) / det,
    ])
}

fn mul(a: &H, b: &H) -> H {
    let mut o = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            o[r * 3 + c] = (0..3).map(|t| a[r * 3 + t] * b[t * 3 + c]).sum();
        }
    }
    o
}

fn dist(p: P, q: P) -> f64 {
    (p[0] - q[0]).hypot(p[1] - q[1])
}

pub struct Plan {
    /// Titik halaman asal ke halaman hasil (titik).
    pub h: H,
    pub out_w: f64,
    pub out_h: f64,
}

pub fn plan(pts: &[P; 4], width_m: f64, height_m: f64, page: (f64, f64)) -> Result<Plan, String> {
    if width_m <= 0.0 || height_m <= 0.0 {
        return Err("Lebar dan tinggi harus lebih dari 0".into());
    }
    let dst_w = (dist(pts[0], pts[1]) + dist(pts[3], pts[2])) / 2.0;
    let dst_h = dst_w * height_m / width_m;
    let rect = [[0.0, 0.0], [dst_w, 0.0], [dst_w, dst_h], [0.0, dst_h]];
    let h0 = homography(pts, &rect)?;
    let corners =
        [[0.0, 0.0], [page.0, 0.0], [page.0, page.1], [0.0, page.1]].map(|p| apply_h(&h0, p));
    let extreme = "Perspektif terlalu ekstrem untuk dikoreksi";
    if corners
        .iter()
        .any(|p| !p[0].is_finite() || !p[1].is_finite())
    {
        return Err(extreme.into());
    }
    let min = |i: usize| corners.iter().map(|p| p[i]).fold(f64::MAX, f64::min);
    let max = |i: usize| corners.iter().map(|p| p[i]).fold(f64::MIN, f64::max);
    // Perspektif kuat menggembungkan tepi halaman; batasi ke 60% persegi panjang tiap sisi.
    let (mx, my) = (dst_w * 0.6, dst_h * 0.6);
    let (min_x, min_y) = (min(0).max(-mx), min(1).max(-my));
    let (w, h) = (
        max(0).min(dst_w + mx) - min_x,
        max(1).min(dst_h + my) - min_y,
    );
    if w <= 0.0 || h <= 0.0 {
        return Err(extreme.into());
    }
    let limit = page.0.max(page.1) * 3.0;
    let k = if w.max(h) > limit {
        limit / w.max(h)
    } else {
        1.0
    };
    let h = mul(
        &[k, 0.0, -min_x * k, 0.0, k, -min_y * k, 0.0, 0.0, 1.0],
        &h0,
    );
    Ok(Plan {
        h,
        out_w: w * k,
        out_h: (max(1).min(dst_h + my) - min_y) * k,
    })
}

/// Warp gambar RGB (`sw` x `sh`, `src_scale` piksel per titik) ke `ow` x `oh` pada `out_scale`.
pub fn warp(
    src: &[u8],
    (sw, sh): (usize, usize),
    src_scale: f64,
    h: &H,
    (ow, oh): (usize, usize),
    out_scale: f64,
) -> Result<Vec<u8>, String> {
    let inv = invert(h)?;
    let mut out = vec![255u8; ow * oh * 3];
    for oy in 0..oh {
        for ox in 0..ow {
            let [px, py] = apply_h(
                &inv,
                [(ox as f64 + 0.5) / out_scale, (oy as f64 + 0.5) / out_scale],
            );
            let (x, y) = (px * src_scale - 0.5, py * src_scale - 0.5);
            if !(x >= 0.0 && y >= 0.0 && x <= (sw - 1) as f64 && y <= (sh - 1) as f64) {
                continue;
            }
            let (x0, y0) = (x as usize, y as usize);
            let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
            let (fx, fy) = (x - x0 as f64, y - y0 as f64);
            for ch in 0..3 {
                let at = |xx: usize, yy: usize| f64::from(src[(yy * sw + xx) * 3 + ch]);
                let v = (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy)
                    + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy;
                out[(oy * ow + ox) * 3 + ch] = v as u8;
            }
        }
    }
    Ok(out)
}

/// Objek halaman baru berisi gambar RGB seukuran `w` x `h` titik.
pub fn image_page(
    doc: &mut Document,
    rgb: Vec<u8>,
    px: (usize, usize),
    size: (f64, f64),
) -> Result<lopdf::ObjectId, String> {
    let mut image = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => px.0 as i64, "Height" => px.1 as i64,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
        },
        rgb,
    );
    image.compress().map_err(|e| e.to_string())?;
    let image = doc.add_object(image);
    let (w, h) = (size.0 as f32, size.1 as f32);
    let content = doc.add_object(Stream::new(
        dictionary! {},
        format!("q {w} 0 0 {h} 0 0 cm /Gb Do Q").into_bytes(),
    ));
    Ok(doc.add_object(dictionary! {
        "Type" => "Page", "Contents" => content,
        "MediaBox" => vec![0.into(), 0.into(), Object::Real(w), Object::Real(h)],
        "Resources" => dictionary! { "XObject" => dictionary! { "Gb" => image } },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homography_maps_corners_and_plan_keeps_scale() {
        let pts = [
            [100.0, 100.0],
            [300.0, 120.0],
            [310.0, 260.0],
            [90.0, 250.0],
        ];
        let rect = [[0.0, 0.0], [200.0, 0.0], [200.0, 140.0], [0.0, 140.0]];
        let h = homography(&pts, &rect).unwrap();
        for (p, q) in pts.iter().zip(&rect) {
            let m = apply_h(&h, *p);
            assert!(dist(m, *q) < 1e-6, "{m:?}");
        }
        let plan = plan(&pts, 10.0, 7.0, (500.0, 400.0)).unwrap();
        assert!(plan.out_w > 0.0 && plan.out_h > 0.0);
        let inv = invert(&plan.h).unwrap();
        let back = apply_h(&inv, apply_h(&plan.h, pts[0]));
        assert!(dist(back, pts[0]) < 1e-6);
    }

    #[test]
    fn collinear_points_are_refused() {
        let pts = [[0.0, 0.0], [10.0, 0.0], [20.0, 0.0], [30.0, 0.0]];
        assert!(plan(&pts, 1.0, 1.0, (100.0, 100.0)).is_err());
    }
}
