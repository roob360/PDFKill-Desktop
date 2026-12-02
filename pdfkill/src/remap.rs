//! Takeoff, skala, dan progres terikat pada nomor halaman; saat halaman disusun, dihapus,
//! diputar, dicerminkan, atau dipangkas, datanya ikut. Aturan mengikuti
//! `PDFKill/src/core/pagemap.js`.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

/// Perubahan tampilan satu halaman. Koordinat: asal kiri atas, y ke bawah.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Move {
    #[default]
    None,
    /// Derajat searah jarum jam, kelipatan 90.
    Turn(i64),
    MirrorX,
    MirrorY,
    /// Dipangkas: sudut kiri atas yang baru.
    Shift(f64, f64),
    /// Diputar searah jarum jam `derajat` mengelilingi pusat halaman (ukuran tetap).
    Level(f64),
}

impl Move {
    /// `size` = (lebar, tinggi) sebelum berubah.
    pub fn point(self, [x, y]: [f64; 2], (w, h): (f64, f64)) -> [f64; 2] {
        match self {
            Move::None => [x, y],
            Move::Turn(degrees) => match degrees.rem_euclid(360) {
                90 => [h - y, x],
                180 => [w - x, h - y],
                270 => [y, w - x],
                _ => [x, y],
            },
            Move::MirrorX => [w - x, y],
            Move::MirrorY => [x, h - y],
            Move::Shift(dx, dy) => [x - dx, y - dy],
            Move::Level(degrees) => {
                let (s, c) = degrees.to_radians().sin_cos();
                let (dx, dy) = (x - w / 2.0, y - h / 2.0);
                [w / 2.0 + dx * c - dy * s, h / 2.0 + dx * s + dy * c]
            }
        }
    }
}

/// Asal satu halaman hasil.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Source {
    /// Halaman lama (mulai 0); kosong = halaman baru atau dari berkas lain.
    pub old: Option<usize>,
    /// Salinan: mewarisi skala dan tahap, tanpa ukuran dan penanda.
    pub copy: bool,
    pub change: Move,
}

impl Source {
    pub fn kept(old: usize) -> Self {
        Self {
            old: Some(old),
            ..Self::default()
        }
    }
}

/// Entri berhalaman: pindah ke nomor baru, atau dibuang bila halamannya hilang.
fn entries(list: &mut Vec<Value>, map: &[Source], sizes: &[(f32, f32)]) {
    list.retain_mut(|entry| {
        let Some(old) = entry.get("page").and_then(Value::as_u64) else {
            return true;
        };
        let old = old as usize;
        let Some(new) = map.iter().position(|s| s.old == Some(old) && !s.copy) else {
            return false;
        };
        entry["page"] = json!(new);
        let change = map[new].change;
        if change != Move::None
            && let Some(&(w, h)) = sizes.get(old)
            && let Some(points) = entry.get_mut("pts").and_then(Value::as_array_mut)
        {
            for point in points {
                if let (Some(x), Some(y)) = (point[0].as_f64(), point[1].as_f64()) {
                    *point = json!(change.point([x, y], (w as f64, h as f64)));
                }
            }
        }
        true
    });
}

/// Objek berkunci nomor halaman. Salinan ikut mewarisi bila `copies`.
fn keyed(object: &mut Map<String, Value>, map: &[Source], copies: bool) {
    let before = std::mem::take(object);
    for (new, source) in map.iter().enumerate() {
        if let Some(old) = source.old
            && (copies || !source.copy)
            && let Some(value) = before.get(&old.to_string())
        {
            object.insert(new.to_string(), value.clone());
        }
    }
}

/// Terapkan peta halaman ke bagian takeoff atau progres. `sizes` = ukuran halaman lama.
pub fn apply<T: Serialize + DeserializeOwned>(
    data: &T,
    map: &[Source],
    sizes: &[(f32, f32)],
) -> Result<T, String> {
    let mut value = serde_json::to_value(data).map_err(|e| e.to_string())?;
    for key in ["items", "measures", "dimensions", "regions", "legends"] {
        if let Some(list) = value.get_mut(key).and_then(Value::as_array_mut) {
            entries(list, map, sizes);
        }
    }
    for key in ["scales", "sheets", "verified", "axis", "raster"] {
        if let Some(object) = value.get_mut(key).and_then(Value::as_object_mut) {
            keyed(object, map, true);
        }
    }
    if let Some(refs) = value
        .pointer_mut("/coord/refs")
        .and_then(Value::as_object_mut)
    {
        keyed(refs, map, false);
        for (new, source) in map.iter().enumerate() {
            let (Some(old), change) = (source.old, source.change) else {
                continue;
            };
            let Some(&(w, h)) = sizes.get(old) else {
                continue;
            };
            let list = refs.get_mut(&new.to_string()).and_then(Value::as_array_mut);
            for entry in list.into_iter().flatten() {
                if change != Move::None
                    && let (Some(x), Some(y)) = (entry["pt"][0].as_f64(), entry["pt"][1].as_f64())
                {
                    entry["pt"] = json!(change.point([x, y], (w as f64, h as f64)));
                }
            }
        }
    }
    serde_json::from_value(value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::{Kind, Takeoff};

    #[test]
    fn data_follows_pages() {
        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        t.add_measure(c, 0, vec![[10., 20.]], false);
        t.add_measure(c, 1, vec![[1., 2.]], false);
        t.set_scale(0, 0.5, 2);

        // Halaman 2 dihapus, halaman 1 diputar 90 dan diduplikat.
        let map = [
            Source {
                old: Some(0),
                copy: false,
                change: Move::Turn(90),
            },
            Source {
                old: Some(0),
                copy: true,
                change: Move::None,
            },
        ];
        let data = apply(&t.data, &map, &[(100., 200.), (100., 200.)]).unwrap();
        assert_eq!(data.items.len(), 1);
        assert_eq!(data.measures.len(), 1);
        assert_eq!(data.measures[0].pts, [[180., 10.]]);
        assert_eq!(data.scales.keys().collect::<Vec<_>>(), ["0", "1"]);

        let mut with_ref = Takeoff::default();
        with_ref.add_coord_ref(0, [10., 20.], 1.0, 2.0, None);
        let turned = apply(&with_ref.data, &map, &[(100., 200.), (100., 200.)]).unwrap();
        assert_eq!(Takeoff::new(turned).coord_refs(0)[0].pt, [180., 10.]);

        assert_eq!(Move::MirrorX.point([10., 5.], (100., 50.)), [90., 5.]);
        assert_eq!(Move::Shift(4., 3.).point([10., 5.], (0., 0.)), [6., 2.]);
        assert_eq!(Move::Turn(-90).point([10., 20.], (100., 200.)), [20., 90.]);
    }
}
