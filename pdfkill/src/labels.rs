//! Penempatan label tanggal agar tidak bertumpuk (cara `PDFKill/src/progress/labels.js`):
//! tiap penanda titik mencoba kanan, kiri, bawah, atas, lalu diagonal; dipakai yang pertama
//! tidak menimpa apa pun, atau yang paling sedikit tumpang tindihnya.

use std::collections::{HashMap, HashSet};

/// Kotak `[x0, y0, x1, y1]`, sumbu y ke bawah.
pub type Box2 = [f64; 4];

fn overlap(a: Box2, b: Box2) -> f64 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0)
}

/// Rak sel agar pencarian bentrok cukup memeriksa sekitarnya.
pub struct Placer {
    cell: f64,
    gap: f64,
    boxes: Vec<Box2>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Placer {
    /// `size` kira-kira tinggi label.
    pub fn new(size: f64) -> Self {
        Self {
            cell: (size * 8.0).max(20.0),
            gap: size * 0.3,
            boxes: Vec::new(),
            cells: HashMap::new(),
        }
    }

    fn keys(&self, b: Box2) -> Vec<(i64, i64)> {
        let at = |v: f64| (v / self.cell).floor() as i64;
        // Kotak raksasa tidak perlu terdaftar di jutaan sel.
        let xs = at(b[0])..=at(b[2]).min(at(b[0]) + 64);
        xs.flat_map(|x| (at(b[1])..=at(b[3]).min(at(b[1]) + 64)).map(move |y| (x, y)))
            .collect()
    }

    /// Daerah yang sebaiknya tidak ditimpa label.
    pub fn block(&mut self, b: Box2) {
        let index = self.boxes.len();
        self.boxes.push(b);
        for key in self.keys(b) {
            self.cells.entry(key).or_default().push(index);
        }
    }

    fn hit(&self, b: Box2, own: Box2) -> f64 {
        let mut seen = HashSet::new();
        self.keys(b)
            .iter()
            .filter_map(|key| self.cells.get(key))
            .flatten()
            .filter(|&&i| seen.insert(i) && self.boxes[i] != own)
            .map(|&i| overlap(b, self.boxes[i]))
            .sum()
    }

    /// Tempat label berukuran `w` x `h` di sekitar `mark`, lalu daerahnya ditandai terpakai.
    pub fn place(&mut self, mark: Box2, w: f64, h: f64) -> Box2 {
        let [x0, y0, x1, y1] = mark;
        let (cx, cy, gap) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, self.gap);
        let (right, left) = (x1 + gap, x0 - gap - w);
        let (below, above) = (y1 + gap, y0 - gap - h);
        let candidates = [
            (right, cy - h / 2.0),
            (left, cy - h / 2.0),
            (cx - w / 2.0, below),
            (cx - w / 2.0, above),
            (right, y1),
            (left, above),
            (right, above),
            (left, y1),
        ];
        let mut best = ([0.0; 4], f64::INFINITY);
        for (x, y) in candidates {
            let b = [x, y, x + w, y + h];
            let hit = self.hit(b, mark);
            if hit < best.1 {
                best = (b, hit);
            }
            if hit == 0.0 {
                break;
            }
        }
        self.block(best.0);
        best.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_points_get_separate_labels() {
        let marks: Vec<Box2> = (0..6)
            .map(|i| {
                let x = i as f64 * 20.0;
                [x, 0.0, x + 8.0, 8.0]
            })
            .collect();
        let mut placer = Placer::new(10.0);
        for &m in &marks {
            placer.block(m);
        }
        let placed: Vec<Box2> = marks.iter().map(|&m| placer.place(m, 24.0, 11.0)).collect();
        for (i, &a) in placed.iter().enumerate() {
            assert!(
                marks.iter().all(|&m| overlap(a, m) == 0.0),
                "label {i} menimpa penanda"
            );
            assert!(
                placed[i + 1..].iter().all(|&b| overlap(a, b) == 0.0),
                "label {i} bertumpuk"
            );
        }
        // Satu penanda: label di kanannya.
        let one = Placer::new(10.0).place([0.0, 0.0, 8.0, 8.0], 24.0, 11.0);
        assert_eq!(one, [11.0, -1.5, 35.0, 9.5]);
    }
}
