//! OCR Rust murni: model PP-OCR (deteksi DBNet, pengenal SVTR/CTC) dijalankan lewat `tract`.
//! Alurnya mengikuti `..\PDFKill\src\core\ppocr` (praproses, pasca-proses, petak, penyambungan).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tract_onnx::pb::tensor_shape_proto::dimension::Value as Dim;
use tract_onnx::pb::type_proto::Value as TypeValue;
use tract_onnx::prelude::*;

/// Gambar RGB berurutan, 3 byte per piksel.
#[derive(Clone)]
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// Satu baris teks terbaca, koordinat piksel gambar.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub conf: f32,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

#[derive(Clone, Copy)]
struct Found {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Pic {
    pub fn from_rgba(rgba: &[u8], w: usize, h: usize) -> Pic {
        let data = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        Pic { w, h, data }
    }

    fn crop(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Pic {
        let x0 = x0.floor().max(0.0) as usize;
        let y0 = y0.floor().max(0.0) as usize;
        let x1 = (x1.ceil().max(0.0) as usize).min(self.w);
        let y1 = (y1.ceil().max(0.0) as usize).min(self.h);
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let start = ((y0 + y) * self.w + x0) * 3;
            data.extend_from_slice(&self.data[start..start + w * 3]);
        }
        Pic { w, h, data }
    }

    /// Ubah ukuran dengan interpolasi bilinear (pusat piksel).
    fn resize(&self, nw: usize, nh: usize) -> Pic {
        let (nw, nh) = (nw.max(1), nh.max(1));
        if nw == self.w && nh == self.h {
            return self.clone();
        }
        let mut data = vec![0u8; nw * nh * 3];
        let (sx, sy) = (self.w as f32 / nw as f32, self.h as f32 / nh as f32);
        let at = |x: usize, y: usize, c: usize| f32::from(self.data[(y * self.w + x) * 3 + c]);
        for y in 0..nh {
            let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (self.h - 1) as f32);
            let (y0, wy) = (fy as usize, fy.fract());
            let y1 = (y0 + 1).min(self.h - 1);
            for x in 0..nw {
                let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (self.w - 1) as f32);
                let (x0, wx) = (fx as usize, fx.fract());
                let x1 = (x0 + 1).min(self.w - 1);
                for c in 0..3 {
                    let v = at(x0, y0, c) * (1.0 - wx) * (1.0 - wy)
                        + at(x1, y0, c) * wx * (1.0 - wy)
                        + at(x0, y1, c) * (1.0 - wx) * wy
                        + at(x1, y1, c) * wx * wy;
                    data[(y * nw + x) * 3 + c] = (v + 0.5) as u8;
                }
            }
        }
        Pic { w: nw, h: nh, data }
    }

    /// Putar `k` kali 90 derajat berlawanan jarum jam.
    fn rotate90(&self, k: usize) -> Pic {
        let k = k % 4;
        if k == 0 {
            return self.clone();
        }
        let (w, h) = (self.w, self.h);
        let (nw, nh) = if k == 2 { (w, h) } else { (h, w) };
        let mut data = vec![0u8; nw * nh * 3];
        for y in 0..h {
            for x in 0..w {
                let (px, py) = match k {
                    1 => (y, w - 1 - x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (h - 1 - y, x),
                };
                let (s, d) = ((y * w + x) * 3, (py * nw + px) * 3);
                data[d..d + 3].copy_from_slice(&self.data[s..s + 3]);
            }
        }
        Pic { w: nw, h: nh, data }
    }

    /// Pecahan piksel bertinta (cuplikan tiap 3 piksel); petak hampir kosong dilewati.
    fn ink(&self) -> f32 {
        let (mut n, mut dark) = (0usize, 0usize);
        for i in (1..self.data.len()).step_by(9) {
            n += 1;
            dark += usize::from(self.data[i] < 170);
        }
        if n == 0 { 0.0 } else { dark as f32 / n as f32 }
    }
}

type Plan = Arc<TypedRunnableModel<TypedModel>>;

/// Satu model ONNX; rencana jalan dibuat per ukuran masukan karena `tract` butuh bentuk tetap.
struct Net {
    proto: tract_onnx::pb::ModelProto,
    plans: Mutex<HashMap<(usize, usize), Plan>>,
}

impl Net {
    fn load(path: &Path) -> Result<Net, String> {
        let proto = tract_onnx::onnx()
            .proto_model_for_path(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Net {
            proto,
            plans: Mutex::default(),
        })
    }

    fn plan(&self, h: usize, w: usize) -> Result<Plan, String> {
        // Dikunci selama menyusun agar utas lain tidak menyusun ukuran yang sama.
        let mut plans = self.plans.lock().map_err(|_| "model OCR terkunci")?;
        if let Some(plan) = plans.get(&(h, w)) {
            return Ok(plan.clone());
        }
        let mut proto = self.proto.clone();
        let dims = [1, 3, h as i64, w as i64];
        if let Some(graph) = proto.graph.as_mut() {
            for input in &mut graph.input {
                let tensor = input.r#type.as_mut().and_then(|t| t.value.as_mut());
                if let Some(TypeValue::TensorType(t)) = tensor
                    && let Some(shape) = t.shape.as_mut()
                {
                    for (d, value) in shape.dim.iter_mut().zip(dims) {
                        d.value = Some(Dim::DimValue(value));
                    }
                }
            }
        }
        let plan = tract_onnx::onnx()
            .model_for_proto_model(&proto)
            .and_then(|m| m.into_optimized())
            .and_then(|m| m.into_runnable())
            .map(Arc::new)
            .map_err(|e| format!("model OCR: {e}"))?;
        plans.insert((h, w), plan.clone());
        Ok(plan)
    }

    /// Jalankan pada tensor [1,3,h,w]; hasilnya data dan bentuk keluaran pertama.
    fn run(&self, tensor: Vec<f32>, h: usize, w: usize) -> Result<(Vec<f32>, Vec<usize>), String> {
        let plan = self.plan(h, w)?;
        let input = Tensor::from_shape(&[1, 3, h, w], &tensor).map_err(|e| e.to_string())?;
        let out = plan
            .run(tvec!(input.into()))
            .map_err(|e| format!("OCR gagal: {e}"))?;
        let out = out[0].to_array_view::<f32>().map_err(|e| e.to_string())?;
        Ok((out.iter().copied().collect(), out.shape().to_vec()))
    }
}

/// Hasil kenali satu kotak: teks dan keyakinannya.
type Read = Option<(String, f32)>;

pub struct Engine {
    det: Net,
    rec: Net,
    chars: Vec<String>,
    allowed: Vec<usize>,
    /// Kemajuan halaman ini dalam per seribu, dan bagian 0..1 yang dipegang lintasan berjalan.
    report: Option<Arc<AtomicUsize>>,
    span: (f32, f32),
}

/// Karakter yang diizinkan untuk gambar kerja: latin, angka, tanda baca teknis.
fn technical(c: &str) -> bool {
    let mut it = c.chars();
    match (it.next(), it.next()) {
        (Some(ch), None) => {
            ch.is_ascii_alphanumeric() || " .,:;-_/\\()[]'\"%&+=*#°±×@!?<>|".contains(ch)
        }
        _ => false,
    }
}

impl Engine {
    /// Muat `det.onnx`, `rec.onnx`, dan `keys.txt` dari satu folder.
    pub fn load(dir: &Path) -> Result<Engine, String> {
        // Konvolusi besar: pakai beberapa inti, tetapi sisakan satu agar jendela tetap lancar.
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        tract_onnx::tract_core::tract_linalg::multithread::set_default_executor(
            tract_onnx::tract_core::tract_linalg::multithread::Executor::multithread(
                cores.saturating_sub(1).max(1),
            ),
        );
        let keys =
            std::fs::read_to_string(dir.join("keys.txt")).map_err(|e| format!("keys.txt: {e}"))?;
        let lines: Vec<&str> = keys.lines().collect();
        let mut chars = vec![String::new()];
        chars.extend(lines.iter().map(|l| (*l).to_owned()));
        chars.push(" ".into());
        let allowed = (0..chars.len())
            .filter(|&i| i == 0 || technical(&chars[i]))
            .collect();
        Ok(Engine {
            det: Net::load(&dir.join("det.onnx"))?,
            rec: Net::load(&dir.join("rec.onnx"))?,
            chars,
            allowed,
            report: None,
            span: (0.0, 1.0),
        })
    }

    /// Cari folder model: `PDFKILL_OCR_MODEL`, lalu `model/ppocr` di sebelah berkas jalan.
    pub fn locate() -> Option<std::path::PathBuf> {
        let found = |p: &Path| p.join("det.onnx").is_file();
        if let Some(dir) = std::env::var_os("PDFKILL_OCR_MODEL").map(std::path::PathBuf::from)
            && found(&dir)
        {
            return Some(dir);
        }
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?.join("model").join("ppocr");
        found(&dir).then_some(dir)
    }

    fn detect(&self, tile: &Pic, max_side: usize) -> Result<Vec<(Found, f32)>, String> {
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const STD: [f32; 3] = [0.229, 0.224, 0.225];
        let longest = tile.w.max(tile.h);
        let k = if longest > max_side {
            max_side as f32 / longest as f32
        } else {
            1.0
        };
        let round = |v: usize| (((v as f32 * k) / 32.0).round() as usize * 32).max(32);
        let (nw, nh) = (round(tile.w), round(tile.h));
        let r = tile.resize(nw, nh);
        let plane = nw * nh;
        let mut tensor = vec![0f32; 3 * plane];
        for i in 0..plane {
            for c in 0..3 {
                let v = f32::from(r.data[i * 3 + (2 - c)]) / 255.0;
                tensor[c * plane + i] = (v - MEAN[c]) / STD[c];
            }
        }
        let (prob, shape) = self.det.run(tensor, nh, nw)?;
        let (h, w) = (shape[shape.len() - 2], shape[shape.len() - 1]);
        let scale = (tile.w as f32 / nw as f32, tile.h as f32 / nh as f32);
        Ok(boxes(&prob, h, w, scale))
    }

    /// Kenali satu potongan; kotak tinggi dicoba dua arah putar dan diambil yang lebih yakin.
    fn read(&self, crop: &Pic) -> Result<Option<(String, f32)>, String> {
        if crop.w < 4 || crop.h < 4 {
            return Ok(None);
        }
        let tall = crop.h * 2 > crop.w * 3;
        let tries: Vec<Pic> = if tall {
            vec![crop.rotate90(1), crop.rotate90(3)]
        } else {
            vec![crop.clone()]
        };
        let mut best: Option<(String, f32)> = None;
        for pic in tries {
            const H: usize = 48;
            let want = (H * pic.w).div_ceil(pic.h).max(1);
            // Lebar dibulatkan ke kelipatan 32 agar rencana jalan bisa dipakai ulang.
            let w = want.max(320).div_ceil(32) * 32;
            let r = pic.resize(want.min(w), H);
            let mut tensor = vec![0f32; 3 * H * w];
            for y in 0..H {
                for x in 0..r.w {
                    for c in 0..3 {
                        let v = f32::from(r.data[(y * r.w + x) * 3 + (2 - c)]) / 255.0;
                        tensor[c * H * w + y * w + x] = (v - 0.5) / 0.5;
                    }
                }
            }
            let (out, shape) = self.rec.run(tensor, H, w)?;
            let (t, c) = (shape[1], shape[2]);
            let (glyphs, conf) = ctc(&out, t, c, &self.chars, &self.allowed);
            // Satu langkah waktu mewakili `w / t` piksel masukan.
            let step = w as f32 / t as f32;
            let got = (spaced(&glyphs, &word_gaps(&r), step), conf);
            if best.as_ref().is_none_or(|b| got.1 > b.1) {
                best = Some(got);
            }
        }
        Ok(best.filter(|(text, _)| !text.trim().is_empty()))
    }

    /// Kenali semua kotak satu petak. Waktu OCR habis di sini, jadi dibagi ke beberapa utas;
    /// hanya separuh inti agar laptop tidak panas dan jendela tetap lancar.
    fn read_all(
        &self,
        tile: &Pic,
        boxes: &[(Found, f32)],
        (at, tiles): (f32, f32),
    ) -> Result<Vec<Read>, String> {
        let workers = std::thread::available_parallelism()
            .map_or(2, |n| n.get() / 2)
            .clamp(1, 8);
        let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let mut out = vec![None; boxes.len()];
        let work = || -> Result<Vec<(usize, Read)>, String> {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((b, _)) = boxes.get(i) else {
                    return Ok(mine);
                };
                let pad = ((b.y1 - b.y0) * 0.08).round().max(2.0);
                let crop = tile.crop(b.x0 - pad, b.y0 - pad, b.x1 + pad, b.y1 + pad);
                mine.push((i, self.read(&crop)?));
                let count = done.fetch_add(1, Ordering::Relaxed) + 1;
                self.progress((at + count as f32 / boxes.len() as f32) / tiles);
            }
        };
        std::thread::scope(|scope| {
            let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
            for thread in threads {
                let part = thread.join().map_err(|_| "OCR berhenti tiba-tiba")??;
                for (i, read) in part {
                    out[i] = read;
                }
            }
            Ok::<_, String>(())
        })?;
        Ok(out)
    }

    /// OCR satu gambar halaman, satu lintasan: petak bertumpuk, deteksi, kenali, sambung.
    pub fn read_image(&mut self, img: &Pic, min_conf: f32) -> Result<Vec<Line>, String> {
        const TILE: usize = 2048;
        const OVERLAP: usize = 200;
        let mut all = Vec::new();
        let (ys, xs) = (starts(img.h, TILE, OVERLAP), starts(img.w, TILE, OVERLAP));
        let tiles = (ys.len() * xs.len()) as f32;
        let mut done_tiles = 0.0;
        for y in ys {
            for x in xs.iter().copied() {
                let at = done_tiles;
                done_tiles += 1.0;
                self.progress(at / tiles);
                let tile = img.crop(x as f32, y as f32, (x + TILE) as f32, (y + TILE) as f32);
                if tile.w == 0 || tile.h == 0 || tile.ink() < 0.0003 {
                    continue;
                }
                let boxes = self.detect(&tile, 2048)?;
                let texts = self.read_all(&tile, &boxes, (at, tiles))?;
                for ((b, _), read) in boxes.into_iter().zip(texts) {
                    if let Some((text, conf)) = read
                        && conf >= min_conf
                    {
                        all.push(Line {
                            text,
                            conf,
                            x0: b.x0 + x as f32,
                            y0: b.y0 + y as f32,
                            x1: b.x1 + x as f32,
                            y1: b.y1 + y as f32,
                        });
                    }
                }
            }
        }
        self.progress(1.0);
        Ok(merge(join_seams(all)))
    }

    /// Lapor kemajuan `inner` (0..1) dari lintasan yang sedang berjalan.
    fn progress(&self, inner: f32) {
        if let Some(report) = &self.report {
            let share = self.span.0 + (self.span.1 - self.span.0) * inner.clamp(0.0, 1.0);
            report.store((share * 1000.0) as usize, Ordering::Relaxed);
        }
    }

    /// OCR berlapis: lintasan biasa, lintasan gambar diperbesar 1,5x (teks kecil), dan lintasan
    /// gambar diputar 90 derajat (teks tegak). Hasil digabung; yang paling yakin dipertahankan.
    pub fn read_image_layered(&mut self, img: &Pic, min_conf: f32) -> Result<Vec<Line>, String> {
        self.span = (0.0, 0.4);
        let mut all = self.read_image(img, min_conf)?;
        if img.w.max(img.h) * 3 / 2 <= 9000 {
            self.span = (0.4, 0.7);
            let (w, h) = (img.w * 3 / 2, img.h * 3 / 2);
            for l in self.read_image(&img.resize(w, h), min_conf)? {
                all.push(Line {
                    x0: l.x0 / 1.5,
                    y0: l.y0 / 1.5,
                    x1: l.x1 / 1.5,
                    y1: l.y1 / 1.5,
                    ..l
                });
            }
        }
        let width = img.w as f32;
        self.span = (0.7, 1.0);
        let turned = self.read_image(&img.rotate90(1), min_conf);
        self.span = (0.0, 1.0);
        for l in turned? {
            // Titik (px, py) pada gambar putar = (y, w-1-x) pada asal.
            all.push(Line {
                x0: width - l.y1,
                y0: l.x0,
                x1: width - l.y0,
                y1: l.x1,
                ..l
            });
        }
        Ok(merge(all))
    }
}

/// Posisi awal petak sepanjang satu sumbu.
fn starts(len: usize, tile: usize, overlap: usize) -> Vec<usize> {
    if len <= tile {
        return vec![0];
    }
    let step = tile - overlap;
    let mut out = Vec::new();
    let mut s = 0;
    while s + overlap < len {
        out.push(s.min(len - tile));
        s += step;
    }
    out.dedup();
    out
}

/// Peta probabilitas menjadi kotak teks: komponen terhubung, skor rata-rata, perluasan (unclip).
fn boxes(prob: &[f32], h: usize, w: usize, (rx, ry): (f32, f32)) -> Vec<(Found, f32)> {
    const THRESH: f32 = 0.3;
    const BOX_THRESH: f32 = 0.6;
    const UNCLIP: f32 = 1.5;
    let mut seen = vec![false; w * h];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    for s in 0..w * h {
        if seen[s] || prob[s] <= THRESH {
            continue;
        }
        seen[s] = true;
        stack.push(s);
        let (mut n, mut sum) = (0usize, 0f32);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
        while let Some(p) = stack.pop() {
            let (x, y) = (p % w, p / w);
            n += 1;
            sum += prob[p];
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let q = yy * w + xx;
                    if !seen[q] && prob[q] > THRESH {
                        seen[q] = true;
                        stack.push(q);
                    }
                }
            }
        }
        let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        let score = sum / n as f32;
        if n < 6 || bw.min(bh) < 3.0 || score < BOX_THRESH {
            continue;
        }
        let d = bw * bh * UNCLIP / (2.0 * (bw + bh));
        out.push((
            Found {
                x0: (x0 as f32 - d).max(0.0) * rx,
                y0: (y0 as f32 - d).max(0.0) * ry,
                x1: ((x1 + 1) as f32 + d).min(w as f32) * rx,
                y1: ((y1 + 1) as f32 + d).min(h as f32) * ry,
            },
            score,
        ));
        if out.len() >= 2000 {
            break;
        }
    }
    out
}

/// Tengah tiap celah antarkata pada potongan satu baris, dalam piksel dari kiri.
/// Model sering tidak mengeluarkan spasi, padahal celahnya jelas di gambar.
fn word_gaps(line: &Pic) -> Vec<f32> {
    let (w, h) = (line.w, line.h);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let light: Vec<u8> = line.data.as_chunks::<3>().0.iter().map(|p| p[1]).collect();
    let mut seen = [0usize; 256];
    for &v in &light {
        seen[usize::from(v)] += 1;
    }
    // Latar = terang yang paling sering muncul (kertas putih atau sel tabel abu-abu).
    let paper = (0..256).max_by_key(|&v| seen[v]).unwrap_or(255) as i32;
    let ink = |x: usize, y: usize| (i32::from(light[y * w + x]) - paper).abs() > 60;
    // Garis tabel atau garis bawah memenuhi satu baris piksel: bukan huruf.
    let rows: Vec<usize> = (0..h)
        .filter(|&y| {
            let n = (0..w).filter(|&x| ink(x, y)).count();
            n > 0 && n * 5 < w * 4
        })
        .collect();
    let (Some(&top), Some(&bottom)) = (rows.first(), rows.last()) else {
        return Vec::new();
    };
    let wide = ((bottom - top + 1) as f32 * 0.26).max(3.0);
    let mut gaps = Vec::new();
    let mut empty_from = None;
    let mut started = false;
    for x in 0..w {
        if rows.iter().any(|&y| ink(x, y)) {
            if let Some(from) = empty_from.take()
                && started
                && (x - from) as f32 >= wide
            {
                gaps.push((from + x) as f32 / 2.0);
            }
            started = true;
        } else if empty_from.is_none() {
            empty_from = Some(x);
        }
    }
    gaps
}

/// Susun huruf hasil CTC menjadi teks, dengan spasi di celah gambar yang belum berspasi.
fn spaced(glyphs: &[(&str, usize)], gaps: &[f32], step: f32) -> String {
    let mut text = String::new();
    let mut gaps = gaps.iter().peekable();
    // Angka "1" menyisakan ruang lebar; jangan pecah bilangan.
    let numeric = |s: &str| s.chars().all(|c| c.is_ascii_digit() || ".,".contains(c));
    let mut last = "";
    for &(glyph, at) in glyphs {
        let x = (at as f32 + 0.5) * step;
        let mut crossed = false;
        while gaps.next_if(|&&gap| gap < x).is_some() {
            crossed = true;
        }
        if crossed
            && !last.is_empty()
            && last != " "
            && glyph != " "
            && !(numeric(last) && numeric(glyph))
        {
            text.push(' ');
        }
        text.push_str(glyph);
        last = glyph;
    }
    text
}

/// Dekode CTC rakus dengan pembatasan karakter. Hasil: huruf beserta langkah waktunya, dan
/// rata-rata skor huruf terpilih.
fn ctc<'a>(
    logits: &[f32],
    t: usize,
    c: usize,
    chars: &'a [String],
    allowed: &[usize],
) -> (Vec<(&'a str, usize)>, f32) {
    let (mut text, mut sum, mut n, mut prev) = (Vec::new(), 0f32, 0usize, usize::MAX);
    for step in 0..t {
        let row = &logits[step * c..(step + 1) * c];
        let (mut best, mut value) = (0usize, f32::NEG_INFINITY);
        for &i in allowed {
            if i < c && row[i] > value {
                (best, value) = (i, row[i]);
            }
        }
        if best != 0 && best != prev {
            text.push((chars.get(best).map_or("", String::as_str), step));
            sum += value;
            n += 1;
        }
        prev = best;
    }
    (text, if n == 0 { 0.0 } else { sum / n as f32 })
}

fn iou(a: &Line, b: &Line) -> f32 {
    let ix = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    let iy = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    let inter = ix * iy;
    let union = (a.x1 - a.x0) * (a.y1 - a.y0) + (b.x1 - b.x0) * (b.y1 - b.y0) - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_uppercase()
}

/// Buang duplikat dari petak bertumpuk; teks yang lebih panjang menang bila memuat yang terpotong.
fn merge(lines: Vec<Line>) -> Vec<Line> {
    let mut sorted = lines;
    sorted.sort_by(|a, b| b.conf.total_cmp(&a.conf));
    let mut keep: Vec<Line> = Vec::new();
    for d in sorted {
        match keep.iter().position(|k| iou(&d, k) >= 0.3) {
            None => keep.push(d),
            Some(i) => {
                let (long, short) = (squash(&d.text), squash(&keep[i].text));
                if short.len() >= 3 && long.len() > short.len() && long.contains(&short) {
                    let conf = d.conf.max(keep[i].conf);
                    keep[i] = Line { conf, ..d };
                }
            }
        }
    }
    keep
}

/// Sambung baris yang terpotong di batas petak: segaris, bersentuhan, akhir kiri sama dengan awal kanan.
fn join_seams(lines: Vec<Line>) -> Vec<Line> {
    const MIN_OVERLAP: usize = 3;
    let mut list = lines;
    list.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    'again: loop {
        for i in 0..list.len() {
            for j in 0..list.len() {
                if i == j {
                    continue;
                }
                let (a, b) = (&list[i], &list[j]);
                let h = (a.y1 - a.y0).max(b.y1 - b.y0);
                let aligned = b.x0 >= a.x0
                    && (a.y0 - b.y0).abs() <= h * 0.35
                    && (a.y1 - b.y1).abs() <= h * 0.35
                    && b.x0 <= a.x1 + h * 0.5;
                if !aligned {
                    continue;
                }
                let (sa, sb) = (squash(&a.text), squash(&b.text));
                let mut k = sa.chars().count().min(sb.chars().count());
                let head = |k: usize| sb.chars().take(k).collect::<String>();
                while k >= MIN_OVERLAP && !sa.ends_with(&head(k)) {
                    k -= 1;
                }
                if k < MIN_OVERLAP || (k == sb.chars().count() && sb == sa) {
                    continue;
                }
                let (mut used, mut cut) = (0, 0);
                for (at, ch) in b.text.char_indices() {
                    if used >= k {
                        break;
                    }
                    used += usize::from(!ch.is_whitespace());
                    cut = at + ch.len_utf8();
                }
                let joined = Line {
                    text: format!("{}{}", a.text, &b.text[cut..]),
                    conf: a.conf.max(b.conf),
                    x0: a.x0,
                    y0: a.y0.min(b.y0),
                    x1: a.x1.max(b.x1),
                    y1: a.y1.max(b.y1),
                };
                list[i] = joined;
                list.remove(j);
                continue 'again;
            }
        }
        break;
    }
    list
}

/// Halaman (mulai 0) yang tidak punya teks sama sekali: kandidat OCR.
pub fn pages_without_text(pdf: Arc<Vec<u8>>) -> Result<Vec<usize>, String> {
    use hayro::RenderCache;
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    let doc = Pdf::new(pdf).map_err(|e| format!("{e:?}"))?;
    let cache = hayro::hayro_interpret::InterpreterCache::new();
    let settings = InterpreterSettings::default();
    let _ = RenderCache::new();
    Ok(doc
        .pages()
        .iter()
        .enumerate()
        .filter(|(_, page)| {
            crate::extract::page_content(page, &cache, &settings)
                .chars
                .is_empty()
        })
        .map(|(i, _)| i)
        .collect())
}

/// Baca beberapa halaman; `go` dipanggil sebelum tiap halaman dan `false` menghentikan.
/// Koordinat hasil dalam satuan PDF (asal kiri atas halaman).
pub fn read_pages(
    pdf: &Arc<Vec<u8>>,
    pages: &[usize],
    max_side: u32,
    go: impl FnMut(usize) -> bool,
) -> Result<Vec<(usize, Vec<Line>)>, String> {
    read_pages_with(pdf, pages, max_side, false, go)
}

/// Seperti `read_pages`; `layered` = OCR berlapis (lebih lambat, teks kecil dan tegak lebih terbaca).
pub fn read_pages_with(
    pdf: &Arc<Vec<u8>>,
    pages: &[usize],
    max_side: u32,
    layered: bool,
    go: impl FnMut(usize) -> bool,
) -> Result<Vec<(usize, Vec<Line>)>, String> {
    read_pages_part(pdf, pages, max_side, layered, None, go)
}

/// Seperti `read_pages_with`; `part` diisi kemajuan halaman berjalan dalam per seribu.
pub fn read_pages_part(
    pdf: &Arc<Vec<u8>>,
    pages: &[usize],
    max_side: u32,
    layered: bool,
    part: Option<Arc<AtomicUsize>>,
    mut go: impl FnMut(usize) -> bool,
) -> Result<Vec<(usize, Vec<Line>)>, String> {
    let dir =
        Engine::locate().ok_or("Model OCR tidak ditemukan (PDFKILL_OCR_MODEL atau model/ppocr)")?;
    let mut engine = Engine::load(&dir)?;
    engine.report = part.clone();
    let mut out = Vec::new();
    for &page in pages {
        if let Some(part) = &part {
            part.store(0, Ordering::Relaxed);
        }
        if !go(page) {
            return Err("Dibatalkan".into());
        }
        let (pic, scale) = crate::render::page_to_pic(pdf.clone(), page, max_side)?;
        let found = if layered {
            engine.read_image_layered(&pic, 0.3)?
        } else {
            engine.read_image(&pic, 0.3)?
        };
        let lines = found
            .into_iter()
            .map(|l| Line {
                x0: l.x0 / scale,
                y0: l.y0 / scale,
                x1: l.x1 / scale,
                y1: l.y1 / scale,
                ..l
            })
            .collect();
        out.push((page, lines));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x0: f32, x1: f32) -> Line {
        Line {
            text: text.into(),
            conf: 0.9,
            x0,
            y0: 0.0,
            x1,
            y1: 10.0,
        }
    }

    #[test]
    fn tiles_cover_the_whole_axis() {
        assert_eq!(starts(1000, 1500, 200), vec![0]);
        let s = starts(4000, 1500, 200);
        assert_eq!(s[0], 0);
        assert_eq!(*s.last().unwrap(), 2500);
    }

    #[test]
    fn seam_lines_are_joined_without_repeating_overlap() {
        let joined = join_seams(vec![
            line("HK-JKN/MA", 0.0, 100.0),
            line("JKN/MA/T1", 95.0, 190.0),
        ]);
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].text, "HK-JKN/MA/T1");
    }

    #[test]
    fn longer_text_wins_the_duplicate() {
        let merged = merge(vec![
            line("KLM-04", 0.0, 60.0),
            line("T1/KLM-04", 0.0, 60.0),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].text, "T1/KLM-04");
    }

    #[test]
    fn ctc_collapses_repeats_and_blanks() {
        let chars: Vec<String> = ["", "A", "B"].map(String::from).to_vec();
        // langkah: A A blank B B -> "AB"
        let logits = [
            0.0, 0.9, 0.1, 0.0, 0.8, 0.2, 0.9, 0.0, 0.1, 0.0, 0.1, 0.9, 0.0, 0.2, 0.8,
        ];
        let (text, conf) = ctc(&logits, 5, 3, &chars, &[0, 1, 2]);
        assert_eq!(spaced(&text, &[], 8.0), "AB");
        assert!(conf > 0.8);
    }

    #[test]
    fn spaces_come_from_gaps_in_the_picture() {
        // Tiga gumpalan tinta setinggi 20 px; celah 3 px (antarhuruf) dan 12 px (antarkata).
        let (w, h) = (80, 30);
        let mut data = vec![255u8; w * h * 3];
        for y in 5..25 {
            for x in (4..14).chain(17..27).chain(39..49) {
                data[(y * w + x) * 3..][..3].fill(0);
            }
        }
        let gaps = word_gaps(&Pic { w, h, data });
        assert_eq!(gaps, vec![33.0]);
        assert_eq!(spaced(&[("a", 1), ("b", 2), ("c", 5)], &gaps, 8.0), "ab c");
        assert_eq!(
            spaced(&[("a", 1), (" ", 3), ("c", 5)], &gaps, 8.0),
            "a c",
            "spasi dari model tidak digandakan"
        );
        assert_eq!(spaced(&[("1", 2), ("0", 5)], &gaps, 8.0), "10");
    }

    /// Butuh model PP-OCR dan sebuah PDF: `PDFKILL_OCR_MODEL=<folder> PDFKILL_OCR_PDF=<berkas>`.
    #[test]
    #[ignore]
    fn reads_a_real_page() {
        let dir = Engine::locate().expect("set PDFKILL_OCR_MODEL");
        let mut engine = Engine::load(&dir).unwrap();
        let path = std::env::var("PDFKILL_OCR_PDF").expect("set PDFKILL_OCR_PDF");
        let data = std::sync::Arc::new(std::fs::read(path).unwrap());
        let (pic, _) = crate::render::page_to_pic(
            data,
            0,
            std::env::var("PDFKILL_OCR_SIDE")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(2000),
        )
        .unwrap();
        let started = std::time::Instant::now();
        let lines = engine.read_image(&pic, 0.3).unwrap();
        eprintln!("{} baris dalam {:?}", lines.len(), started.elapsed());
        for l in lines.iter().take(30) {
            eprintln!("{:.2} {}", l.conf, l.text);
        }
        assert!(!lines.is_empty());
    }
}

#[cfg(test)]
mod real {
    use super::*;

    /// Gambar kerja nyata: `PDFKILL_OCR_PDF` = bored pile, nomor BP6.213 sampai BP6.479.
    /// Kunci: `PDFKILL_OCR_SIDE` (bawaan 6000). Hanya mencetak recall; tidak gagal bila rendah.
    #[test]
    #[ignore]
    fn boredpile_tag_recall() {
        let path = std::env::var("PDFKILL_OCR_PDF").expect("set PDFKILL_OCR_PDF");
        let side = std::env::var("PDFKILL_OCR_SIDE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(6000);
        let pdf = Arc::new(std::fs::read(path).unwrap());
        let started = std::time::Instant::now();
        let pages = read_pages(&pdf, &[0], side, |_| true).unwrap();
        let lines = &pages[0].1;
        let re = crate::tags::compile(r"^BP6\.\d+$").unwrap();
        let found: std::collections::BTreeSet<u32> = crate::tags::find(lines, &re)
            .iter()
            .filter_map(|t| t.text.rsplit('.').next()?.parse().ok())
            .collect();
        let mut near: Vec<&str> = lines
            .iter()
            .map(|l| l.text.as_str())
            .filter(|t| t.to_uppercase().contains("BP"))
            .collect();
        near.sort_unstable();
        eprintln!(
            "mengandung BP: {} contoh: {:?}",
            near.len(),
            &near[..near.len().min(40)]
        );
        let hit = (213..=479).filter(|n| found.contains(n)).count();
        eprintln!(
            "sisi {side}: {} baris, {hit}/267 tag ({:.1}%), {:?}",
            lines.len(),
            hit as f32 / 2.67,
            started.elapsed()
        );
    }
}
