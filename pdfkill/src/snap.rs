//! Cari titik snap terdekat. Port `SnapIndex` dari `PDFKill/src/pdf/snap.js`.

use std::collections::HashMap;

use hayro::kurbo::Point;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Vertex,
    Cross,
    Mid,
    Edge,
}

pub struct SnapIndex {
    cell: f64,
    verts: HashMap<(i64, i64), Vec<Point>>,
    grid: HashMap<(i64, i64), Vec<u32>>,
    /// Ruas yang menjangkau terlalu banyak sel.
    longs: Vec<u32>,
    segs: Vec<[Point; 2]>,
}

fn nearest_on_segment([a, b]: [Point; 2], p: Point) -> Point {
    let d = b - a;
    let l2 = d.hypot2();
    let t = if l2 == 0.0 {
        0.0
    } else {
        ((p - a).dot(d) / l2).clamp(0.0, 1.0)
    };
    a + d * t
}

/// Perpotongan dua ruas, hanya bila berada di bagian dalam keduanya.
fn intersect([a, b]: [Point; 2], [c, d]: [Point; 2]) -> Option<Point> {
    let (r, s) = (b - a, d - c);
    let den = r.cross(s);
    if den.abs() < 1e-9 {
        return None;
    }
    let t = (c - a).cross(s) / den;
    let u = (c - a).cross(r) / den;
    let inside = |v: f64| v > 0.001 && v < 0.999;
    (inside(t) && inside(u)).then(|| a + r * t)
}

/// Calon terdekat dari `p` yang berjarak paling jauh `r`.
fn closest(p: Point, r: f64, candidates: impl Iterator<Item = Point>) -> Option<Point> {
    candidates
        .map(|c| (c, c.distance_squared(p)))
        .filter(|&(_, d)| d <= r * r)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(c, _)| c)
}

impl SnapIndex {
    pub fn new(verts: &[Point], segs: Vec<[Point; 2]>) -> Self {
        let cell = 24.0;
        let key = |v: f64| (v / cell).floor() as i64;
        let mut vert_grid: HashMap<_, Vec<Point>> = HashMap::new();
        for &v in verts {
            vert_grid.entry((key(v.x), key(v.y))).or_default().push(v);
        }
        let mut grid: HashMap<_, Vec<u32>> = HashMap::new();
        let mut longs = Vec::new();
        for (i, [a, b]) in segs.iter().enumerate() {
            let (x0, x1) = (key(a.x.min(b.x)), key(a.x.max(b.x)));
            let (y0, y1) = (key(a.y.min(b.y)), key(a.y.max(b.y)));
            if (x1 - x0 + 1).saturating_mul(y1 - y0 + 1) > 64 {
                longs.push(i as u32);
                continue;
            }
            for x in x0..=x1 {
                for y in y0..=y1 {
                    grid.entry((x, y)).or_default().push(i as u32);
                }
            }
        }
        Self {
            cell,
            verts: vert_grid,
            grid,
            longs,
            segs,
        }
    }

    /// Salinan dengan ruas tambahan (mis. hasil vektorisasi pindaian).
    pub fn extended(&self, extra: Vec<[Point; 2]>) -> Self {
        let verts: Vec<Point> = self.verts.values().flatten().copied().collect();
        let mut segs = self.segs.clone();
        let ends: Vec<Point> = extra.iter().flat_map(|s| *s).collect();
        segs.extend(extra);
        let mut all = verts;
        all.extend(ends);
        Self::new(&all, segs)
    }

    /// Titik snap dalam radius `r`. Prioritas: sudut, perpotongan, titik tengah, tepi.
    pub fn nearest(&self, p: Point, r: f64) -> Option<(Point, Kind)> {
        let span = (r / self.cell).ceil() as i64;
        let cx = (p.x / self.cell).floor() as i64;
        let cy = (p.y / self.cell).floor() as i64;
        let cells = || {
            (cx - span..=cx + span).flat_map(move |x| (cy - span..=cy + span).map(move |y| (x, y)))
        };

        let verts = cells()
            .filter_map(|k| self.verts.get(&k))
            .flatten()
            .copied();
        if let Some(v) = closest(p, r, verts) {
            return Some((v, Kind::Vertex));
        }

        let mut near: Vec<u32> = cells()
            .filter_map(|k| self.grid.get(&k))
            .flatten()
            .chain(&self.longs)
            .copied()
            .filter(|&i| nearest_on_segment(self.segs[i as usize], p).distance_squared(p) <= r * r)
            .collect();
        near.sort_unstable();
        near.dedup();
        near.truncate(40);
        let near: Vec<[Point; 2]> = near.into_iter().map(|i| self.segs[i as usize]).collect();

        let crosses = near
            .iter()
            .enumerate()
            .flat_map(|(i, &a)| near[i + 1..].iter().filter_map(move |&b| intersect(a, b)));
        if let Some(c) = closest(p, r, crosses) {
            return Some((c, Kind::Cross));
        }

        let mids = near
            .iter()
            .filter(|[a, b]| a.distance(*b) >= r * 3.0)
            .map(|[a, b]| a.midpoint(*b));
        if let Some(m) = closest(p, r, mids) {
            return Some((m, Kind::Mid));
        }

        closest(p, r, near.iter().map(|&s| nearest_on_segment(s, p))).map(|e| (e, Kind::Edge))
    }
}

#[cfg(test)]
mod tests {
    // Kasus sama dengan `PDFKill/tests/snap.test.js`.
    use super::*;

    fn seg(x1: f64, y1: f64, x2: f64, y2: f64) -> [Point; 2] {
        [Point::new(x1, y1), Point::new(x2, y2)]
    }

    #[test]
    fn crossing_lines() {
        let index = SnapIndex::new(&[], vec![seg(0., 0., 100., 100.), seg(0., 100., 100., 0.)]);
        assert_eq!(
            index.nearest(Point::new(52., 49.), 6.),
            Some((Point::new(50., 50.), Kind::Cross))
        );
    }

    #[test]
    fn midpoint_of_long_line_only() {
        let long = SnapIndex::new(&[], vec![seg(0., 0., 200., 0.)]);
        assert_eq!(
            long.nearest(Point::new(101., 3.), 6.),
            Some((Point::new(100., 0.), Kind::Mid))
        );
        let short = SnapIndex::new(&[], vec![seg(0., 0., 10., 0.)]);
        assert_eq!(
            short.nearest(Point::new(5., 2.), 6.).map(|s| s.1),
            Some(Kind::Edge)
        );
    }

    #[test]
    fn touching_ends_are_not_a_crossing() {
        let index = SnapIndex::new(&[], vec![seg(0., 0., 100., 0.), seg(100., 0., 100., 100.)]);
        assert_ne!(
            index.nearest(Point::new(98., 2.), 6.).map(|s| s.1),
            Some(Kind::Cross)
        );
    }

    #[test]
    fn nearest_on_segment_clamps() {
        let s = seg(0., 0., 10., 0.);
        assert_eq!(
            nearest_on_segment(s, Point::new(-5., 3.)),
            Point::new(0., 0.)
        );
        assert_eq!(
            nearest_on_segment(s, Point::new(15., 3.)),
            Point::new(10., 0.)
        );
        assert_eq!(
            nearest_on_segment(seg(2., 2., 2., 2.), Point::new(5., 5.)),
            Point::new(2., 2.)
        );
    }

    #[test]
    fn very_long_segment_still_snaps() {
        let index = SnapIndex::new(&[], vec![seg(0., 0., 100_000., 0.)]);
        assert_eq!(index.longs.len(), 1);
        assert_eq!(
            index.nearest(Point::new(5000., 3.), 6.).map(|s| s.0),
            Some(Point::new(5000., 0.))
        );
    }

    #[test]
    fn vertex_beats_edge_and_radius_limits() {
        let index = SnapIndex::new(&[Point::new(10., 0.)], vec![seg(0., 0., 100., 0.)]);
        assert_eq!(
            index.nearest(Point::new(11., 2.), 6.),
            Some((Point::new(10., 0.), Kind::Vertex))
        );
        assert_eq!(index.nearest(Point::new(50., 50.), 6.), None);
    }
}
