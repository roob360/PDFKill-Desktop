//! Koordinat dunia: titik acuan di halaman ke N, E, Z. Aturan mengikuti
//! `PDFKill/src/engineering/coords.js`. Halaman: sumbu y ke bawah; dunia: N ke atas.
//!
//! Transformasi kesebangunan lewat bilangan kompleks `w = a*z + b`, `z = x - iy`,
//! `w = E + iN`: satu titik = geser (skala halaman), dua = geser, putar, skala; tiga atau
//! lebih = kuadrat terkecil.

use serde_json::{Value, json};

use crate::takeoff::{Point, Takeoff};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Reference {
    pub id: u64,
    pub pt: Point,
    pub n: f64,
    pub e: f64,
    pub z: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Fit {
    a: [f64; 2],
    b: [f64; 2],
    /// Galat sisa (akar rata-rata kuadrat), meter.
    pub rms: f64,
    pub z: Option<f64>,
}

fn times(p: [f64; 2], q: [f64; 2]) -> [f64; 2] {
    [p[0] * q[0] - p[1] * q[1], p[0] * q[1] + p[1] * q[0]]
}

impl Fit {
    /// (N, E) titik halaman.
    pub fn apply(&self, [x, y]: Point) -> (f64, f64) {
        let w = times(self.a, [x, -y]);
        (w[1] + self.b[1], w[0] + self.b[0])
    }
}

/// `m_per_pt` wajib bila hanya ada satu titik.
pub fn fit(refs: &[Reference], m_per_pt: Option<f64>) -> Result<Fit, String> {
    if refs.is_empty() {
        return Err("Belum ada titik acuan".into());
    }
    let count = refs.len() as f64;
    let mean = |pick: &dyn Fn(&Reference) -> [f64; 2]| {
        refs.iter().fold([0.0, 0.0], |s, r| {
            let v = pick(r);
            [s[0] + v[0] / count, s[1] + v[1] / count]
        })
    };
    let mz = mean(&|r| [r.pt[0], -r.pt[1]]);
    let mw = mean(&|r| [r.e, r.n]);
    let a = if refs.len() == 1 {
        let scale = m_per_pt.filter(|s| *s > 0.0).ok_or(
            "Satu titik acuan butuh skala halaman. Atur skala, atau tambah titik acuan kedua.",
        )?;
        [scale, 0.0]
    } else {
        let (mut num, mut den) = ([0.0, 0.0], 0.0);
        for r in refs {
            let dz = [r.pt[0] - mz[0], -r.pt[1] - mz[1]];
            let dw = [r.e - mw[0], r.n - mw[1]];
            let t = times([dz[0], -dz[1]], dw);
            num = [num[0] + t[0], num[1] + t[1]];
            den += dz[0] * dz[0] + dz[1] * dz[1];
        }
        if den <= 1e-12 {
            return Err("Titik acuan berimpit di halaman".into());
        }
        [num[0] / den, num[1] / den]
    };
    let moved = times(a, mz);
    let mut fit = Fit {
        a,
        b: [mw[0] - moved[0], mw[1] - moved[1]],
        rms: 0.0,
        z: None,
    };
    let squares: f64 = refs
        .iter()
        .map(|r| {
            let (n, e) = fit.apply(r.pt);
            (n - r.n).powi(2) + (e - r.e).powi(2)
        })
        .sum();
    fit.rms = (squares / count).sqrt();
    let heights: Vec<f64> = refs.iter().filter_map(|r| r.z).collect();
    fit.z = (!heights.is_empty()).then(|| heights.iter().sum::<f64>() / heights.len() as f64);
    Ok(fit)
}

/// "N E Z": pemisah titik koma atau tab (desimal boleh koma), atau spasi/koma (desimal titik).
pub fn parse_nez(text: &str) -> Result<(f64, f64, Option<f64>), String> {
    let wrong = || "Isi: N, E, Z (Z boleh kosong). Contoh: 9123456.78 456789.12 12.5".to_owned();
    let text = text.trim();
    let parts: Vec<String> = if text.contains([';', '\t']) {
        text.split([';', '\t'])
            .map(|p| p.trim().replace(',', "."))
            .filter(|p| !p.is_empty())
            .collect()
    } else {
        text.split([' ', ','])
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let values: Vec<f64> = parts
        .iter()
        .map(|p| {
            p.replace(' ', "")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        })
        .collect::<Option<_>>()
        .ok_or_else(wrong)?;
    match values[..] {
        [n, e] => Ok((n, e, None)),
        [n, e, z] => Ok((n, e, Some(z))),
        _ => Err(wrong()),
    }
}

/// Sistem koordinat proyek: lokal atau UTM (zona, belahan), dan urutan isian (N E atau E N).
#[derive(Clone, PartialEq, Debug)]
pub struct System {
    pub utm: bool,
    pub zone: Option<u32>,
    pub south: bool,
    pub enz: bool,
}

impl Default for System {
    fn default() -> Self {
        Self {
            utm: false,
            zone: None,
            south: true,
            enz: false,
        }
    }
}

/// Peringatan kewajaran koordinat UTM; kosong bila wajar atau sistem lokal.
pub fn utm_warnings(sys: &System, n: f64, e: f64) -> Vec<String> {
    let mut out = Vec::new();
    if !sys.utm {
        return out;
    }
    if !sys.zone.is_some_and(|z| (1..=60).contains(&z)) {
        out.push("Zona UTM harus 1 sampai 60 (Indonesia: 46 sampai 54).".to_owned());
    }
    if !(100_000.0..=900_000.0).contains(&e) {
        out.push("Easting di luar rentang UTM umum (100.000 sampai 900.000 m). Urutan N dan E mungkin tertukar.".to_owned());
    }
    if !(0.0..=10_000_000.0).contains(&n) {
        out.push("Northing di luar rentang UTM (0 sampai 10.000.000 m).".to_owned());
    }
    if sys.south && n < 1_000_000.0 {
        out.push(
            "Belahan selatan: northing biasanya di atas 1.000.000 m (false northing 10.000.000)."
                .to_owned(),
        );
    }
    out
}

impl Takeoff {
    pub fn coord_system(&self) -> System {
        let sys = self.data.extra.get("coord").map(|c| &c["sys"]);
        let Some(sys) = sys else {
            return System::default();
        };
        System {
            utm: sys["kind"] == "utm",
            zone: sys["zone"]
                .as_u64()
                .map(|z| z as u32)
                .filter(|z| (1..=60).contains(z)),
            south: sys["hemi"] != "N",
            enz: sys["order"] == "ENZ",
        }
    }

    pub fn set_coord_system(&mut self, s: &System) {
        if self.coord_system() == *s {
            return;
        }
        let coord = self.coord_mut();
        coord["sys"] = json!({
            "kind": if s.utm { "utm" } else { "local" },
            "zone": s.zone,
            "hemi": if s.south { "S" } else { "N" },
            "order": if s.enz { "ENZ" } else { "NEZ" },
        });
        self.revision += 1;
    }

    pub fn coord_refs(&self, page: usize) -> Vec<Reference> {
        let list = self
            .data
            .extra
            .get("coord")
            .and_then(|c| c["refs"][page.to_string()].as_array());
        list.into_iter()
            .flatten()
            .filter_map(|r| {
                Some(Reference {
                    id: r["id"].as_u64()?,
                    pt: [r["pt"][0].as_f64()?, r["pt"][1].as_f64()?],
                    n: r["n"].as_f64()?,
                    e: r["e"].as_f64()?,
                    z: r["z"].as_f64(),
                })
            })
            .collect()
    }

    /// Titik acuan dan sistem koordinat ikut tersimpan; bukan langkah urungkan.
    fn coord_mut(&mut self) -> &mut Value {
        let coord = self.data.extra.entry("coord").or_insert(Value::Null);
        if !coord.is_object() {
            *coord = json!({
                "sys": { "kind": "local", "zone": null, "hemi": "S", "order": "NEZ" },
                "refs": {},
            });
        }
        if !coord["refs"].is_object() {
            coord["refs"] = json!({});
        }
        coord
    }

    pub fn add_coord_ref(&mut self, page: usize, pt: Point, n: f64, e: f64, z: Option<f64>) {
        let id = self.data.next_id;
        self.data.next_id += 1;
        let coord = self.coord_mut();
        let key = page.to_string();
        if !coord["refs"][&key].is_array() {
            coord["refs"][&key] = json!([]);
        }
        if let Some(list) = coord["refs"][&key].as_array_mut() {
            list.push(json!({ "id": id, "pt": pt, "n": n, "e": e, "z": z }));
        }
        self.revision += 1;
    }

    pub fn remove_coord_ref(&mut self, page: usize, id: u64) {
        let key = page.to_string();
        let coord = self.coord_mut();
        if let Some(list) = coord["refs"][&key].as_array_mut() {
            list.retain(|r| r["id"].as_u64() != Some(id));
            if list.is_empty()
                && let Some(refs) = coord["refs"].as_object_mut()
            {
                refs.remove(&key);
            }
            self.revision += 1;
        }
    }

    /// Halaman yang punya titik acuan: (halaman mulai 0, jumlah titik), berurut.
    pub fn coord_summary(&self) -> Vec<(usize, usize)> {
        let mut list: Vec<(usize, usize)> = self
            .data
            .extra
            .get("coord")
            .and_then(|c| c["refs"].as_object())
            .into_iter()
            .flatten()
            .filter_map(|(page, refs)| Some((page.parse().ok()?, refs.as_array()?.len())))
            .filter(|&(_, n)| n > 0)
            .collect();
        list.sort_unstable();
        list
    }

    /// Buang semua titik acuan satu halaman.
    pub fn clear_coord_refs(&mut self, page: usize) {
        let key = page.to_string();
        let coord = self.coord_mut();
        if let Some(refs) = coord["refs"].as_object_mut()
            && refs.remove(&key).is_some()
        {
            self.revision += 1;
        }
    }

    pub fn coord_fit(&self, page: usize) -> Option<Fit> {
        fit(&self.coord_refs(page), self.scale_of(page)).ok()
    }

    /// Skala halaman ini sudah diperiksa terhadap dimensi nyata.
    pub fn mark_verified(&mut self, page: usize) {
        let Some(scale) = self.scale_of(page) else {
            return;
        };
        let list = self
            .data
            .extra
            .entry("verified")
            .or_insert_with(|| json!({}));
        if !list.is_object() {
            *list = json!({});
        }
        if list[page.to_string()].as_f64() != Some(scale) {
            list[page.to_string()] = json!(scale);
            self.revision += 1;
        }
    }

    /// Hanya berlaku selama nilai skalanya masih sama.
    pub fn is_verified(&self, page: usize) -> bool {
        let saved = self
            .data
            .extra
            .get("verified")
            .and_then(|v| v[page.to_string()].as_f64());
        match (self.scale_of(page), saved) {
            (Some(scale), Some(saved)) => (scale - saved).abs() <= scale * 1e-9,
            _ => false,
        }
    }
}

/// CSV titik Hitung (dan titik acuan) berkoordinat dunia, untuk dipindah ke alat ukur.
pub fn points_csv(takeoff: &Takeoff) -> Result<String, String> {
    let number = |v: f64| format!("{v:.3}").replace('.', ",");
    let mut lines = vec!["\"No\";\"Item\";\"Halaman\";\"N\";\"E\";\"Z\"".to_owned()];
    let mut count = 0;
    for m in &takeoff.data.measures {
        let Some(item) = takeoff.item(m.item_id) else {
            continue;
        };
        if item.kind != crate::takeoff::Kind::Count || m.deduct {
            continue;
        }
        let Some(fit) = takeoff.coord_fit(m.page) else {
            continue;
        };
        // Tanda rumus di awal nama tidak boleh dijalankan Excel.
        let name = item.name.replace('"', "\"\"");
        let guard = if name.starts_with(['=', '+', '-', '@']) {
            "'"
        } else {
            ""
        };
        for &p in &m.pts {
            count += 1;
            let (n, e) = fit.apply(p);
            lines.push(format!(
                "{count};\"{guard}{name}\";{};{};{};{}",
                m.page + 1,
                number(n),
                number(e),
                fit.z.map_or(String::new(), number)
            ));
        }
    }
    if count == 0 {
        return Err("Tidak ada titik Hitung di halaman yang punya titik acuan".into());
    }
    Ok(format!("\u{feff}{}\r\n", lines.join("\r\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Kind;

    #[test]
    fn utm_system_round_trips_and_warns() {
        let mut t = Takeoff::default();
        assert_eq!(t.coord_system(), System::default());
        let utm = System {
            utm: true,
            zone: Some(49),
            south: true,
            enz: true,
        };
        t.set_coord_system(&utm);
        assert_eq!(t.coord_system(), utm);
        assert!(utm_warnings(&utm, 9_123_456.0, 456_789.0).is_empty());
        assert!(
            utm_warnings(&utm, 456_789.0, 9_123_456.0).len() >= 2,
            "N dan E tertukar"
        );
        assert!(utm_warnings(&System::default(), 1.0, 1.0).is_empty());
    }

    fn point(id: u64, pt: Point, n: f64, e: f64) -> Reference {
        Reference {
            id,
            pt,
            n,
            e,
            z: None,
        }
    }

    #[test]
    fn fits_and_parsing() {
        assert!(fit(&[point(1, [0., 0.], 10., 20.)], None).is_err());
        let one = fit(&[point(1, [10., 10.], 100., 200.)], Some(2.0)).unwrap();
        // 5 satuan ke kanan = 10 m ke timur; 5 ke bawah = 10 m ke selatan.
        assert_eq!(one.apply([15., 15.]), (90., 210.));

        // Gambar diputar 90 derajat: arah kanan layar = utara.
        let two = fit(
            &[point(1, [0., 0.], 0., 0.), point(2, [10., 0.], 20., 0.)],
            None,
        )
        .unwrap();
        let (n, e) = two.apply([0., 10.]);
        assert!(n.abs() < 1e-9 && (e - 20.0).abs() < 1e-9, "{n} {e}");
        assert!(two.rms < 1e-9);

        assert_eq!(parse_nez("1.5 2.5").unwrap(), (1.5, 2.5, None));
        assert_eq!(parse_nez("1,5; 2,5; 3").unwrap(), (1.5, 2.5, Some(3.0)));
        assert!(parse_nez("1").is_err() && parse_nez("a b").is_err());
    }

    #[test]
    fn stored_references_csv_and_verified() {
        let mut t = Takeoff::default();
        let c = t.add_item(Kind::Count);
        t.add_measure(c, 0, vec![[15., 15.]], false);
        assert!(points_csv(&t).is_err());
        t.set_scale(0, 2.0, 1);
        t.add_coord_ref(0, [10., 10.], 100., 200., Some(5.0));
        let csv = points_csv(&t).unwrap();
        assert!(
            csv.contains("1;\"Hitung 1\";1;90,000;210,000;5,000"),
            "{csv}"
        );
        t.remove_coord_ref(0, t.coord_refs(0)[0].id);
        assert!(t.coord_refs(0).is_empty());

        assert!(!t.is_verified(0));
        t.mark_verified(0);
        assert!(t.is_verified(0));
        t.set_scale(0, 3.0, 1);
        assert!(!t.is_verified(0));
    }
}
