//! Tulisan di atas halaman: nomor halaman, header dan footer, watermark.
//!
//! Memakai Helvetica bawaan PDF (WinAnsi), jadi tidak ada fon yang ditanam. Letak mengikuti
//! tampilan halaman, termasuk halaman yang diputar.

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use crate::edit::{self, err};

const FONT: &str = "PKHelv";
const STATE: &str = "PKFade";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    TopCenter,
    BottomCenter,
    BottomRight,
    /// Miring di tengah halaman, memudar.
    Diagonal,
}

/// Lebar huruf Helvetica per 1000, spasi (32) sampai `~` (126).
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Teks menjadi byte WinAnsi; huruf di luar jangkauan ditolak, bukan diganti diam-diam.
fn encode(text: &str) -> Result<Vec<u8>, String> {
    text.chars()
        .map(|c| match c as u32 {
            32..=126 | 160..=255 => Ok(c as u8),
            _ => Err(format!(
                "Huruf \"{c}\" tidak bisa ditulis; pakai huruf Latin biasa"
            )),
        })
        .collect()
}

fn width(bytes: &[u8], size: f64) -> f64 {
    let units: u32 = bytes
        .iter()
        .map(|&b| {
            let i = (b as usize).wrapping_sub(32);
            WIDTHS.get(i).copied().unwrap_or(556) as u32
        })
        .sum();
    units as f64 * size / 1000.0
}

/// Teks sebagai string PDF heksadesimal, aman untuk kurung dan garis miring.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// Matriks dari koordinat tampilan (asal kiri bawah layar) ke koordinat PDF, beserta
/// lebar dan tinggi tampilan.
pub(crate) fn display_matrix([x0, y0, x1, y1]: [f64; 4], rotate: i64) -> ([f64; 6], f64, f64) {
    let (w, h) = (x1 - x0, y1 - y0);
    match rotate {
        90 => ([0.0, 1.0, -1.0, 0.0, x1, y0], h, w),
        180 => ([-1.0, 0.0, 0.0, -1.0, x1, y1], w, h),
        270 => ([0.0, -1.0, 1.0, 0.0, x0, y1], h, w),
        _ => ([1.0, 0.0, 0.0, 1.0, x0, y0], w, h),
    }
}

/// Perintah gambar satu tulisan pada bidang tampilan `w` x `h`.
fn drawing(bytes: &[u8], place: Place, size: f64, w: f64, h: f64) -> String {
    const EDGE: f64 = 24.0;
    let text = hex(bytes);
    if place == Place::Diagonal {
        let angle = (h / w).atan();
        let (sin, cos) = angle.sin_cos();
        // Dikecilkan bila lebih panjang daripada 90% diagonal.
        let room = (w * w + h * h).sqrt() * 0.9;
        let size = size.min(size * room / width(bytes, size).max(1.0));
        let along = width(bytes, size) / 2.0;
        let up = size * 0.35;
        let x = w / 2.0 - cos * along + sin * up;
        let y = h / 2.0 - sin * along - cos * up;
        return format!(
            "/{STATE} gs 0.5 g BT /{FONT} {size:.2} Tf {cos:.4} {sin:.4} {:.4} {cos:.4} {x:.2} {y:.2} Tm <{text}> Tj ET",
            -sin
        );
    }
    let long = width(bytes, size);
    let x = match place {
        Place::BottomRight => w - EDGE - long,
        _ => (w - long) / 2.0,
    };
    let y = match place {
        Place::TopCenter => h - EDGE - size * 0.72,
        _ => EDGE,
    };
    format!("0 g BT /{FONT} {size:.2} Tf {x:.2} {y:.2} Td <{text}> Tj ET")
}

/// Tambahkan fon dan keadaan gambar ke `Resources` halaman (disalin, tidak berbagi).
fn add_resources(doc: &mut Document, page: ObjectId) -> Result<(), String> {
    let owned = |doc: &Document, value: Option<Object>| -> Dictionary {
        value
            .and_then(|v| {
                doc.dereference(&v)
                    .ok()
                    .and_then(|(_, o)| o.as_dict().ok().cloned())
            })
            .unwrap_or_default()
    };
    let mut resources = owned(doc, edit::inherited(doc, page, b"Resources"));
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let mut fonts = owned(doc, resources.get(b"Font").ok().cloned());
    fonts.set(FONT, font);
    resources.set("Font", fonts);
    let mut states = owned(doc, resources.get(b"ExtGState").ok().cloned());
    states.set(
        STATE,
        dictionary! { "Type" => "ExtGState", "ca" => Object::Real(0.3) },
    );
    resources.set("ExtGState", states);
    doc.get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Resources", resources);
    Ok(())
}

/// Tulis `lines` (letak, teks, ukuran) di halaman `number`. `area` dan `rotate` dari halaman.
pub fn stamp(
    doc: &mut Document,
    number: u32,
    area: [f64; 4],
    rotate: i64,
    lines: &[(Place, String, f64)],
) -> Result<(), String> {
    let id = *doc
        .get_pages()
        .get(&number)
        .ok_or_else(|| format!("halaman {number} tidak ada"))?;
    let (m, w, h) = display_matrix(area, rotate);
    let mut body = String::new();
    for (place, text, size) in lines {
        let bytes = encode(text)?;
        if !bytes.is_empty() {
            body.push_str(&format!("q {} Q\n", drawing(&bytes, *place, *size, w, h)));
        }
    }
    if body.is_empty() {
        return Ok(());
    }
    append(doc, id, m, &body)
}

/// Tambahkan gambar tulisan di atas isi halaman, dalam koordinat tampilan.
fn append(doc: &mut Document, id: ObjectId, m: [f64; 6], body: &str) -> Result<(), String> {
    add_resources(doc, id)?;
    // Isi lama dibungkus q/Q agar sisa keadaan gambarnya tidak menggeser tulisan.
    let open = doc.add_object(Stream::new(dictionary! {}, b"q\n".to_vec()));
    let tail = format!(
        "\nQ\nq {} {} {} {} {:.3} {:.3} cm\n{body}Q\n",
        m[0], m[1], m[2], m[3], m[4], m[5]
    );
    let close = doc.add_object(Stream::new(dictionary! {}, tail.into_bytes()));
    let mut contents: Vec<Object> = vec![open.into()];
    contents.extend(doc.get_page_contents(id).into_iter().map(Object::from));
    contents.push(close.into());
    doc.get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Contents", contents);
    Ok(())
}

/// Area tampilan (CropBox, atau MediaBox) dan putaran halaman.
pub(crate) fn geometry(doc: &Document, id: ObjectId) -> Result<([f64; 4], i64), String> {
    let area = edit::inherited(doc, id, b"CropBox")
        .or_else(|| edit::inherited(doc, id, b"MediaBox"))
        .and_then(|v| {
            doc.dereference(&v)
                .ok()
                .and_then(|(_, o)| o.as_array().ok().cloned())
        })
        .ok_or("Ukuran halaman tidak ditemukan")?;
    let mut n = [0.0; 4];
    for (slot, entry) in n.iter_mut().zip(&area) {
        let entry = doc.dereference(entry).map_err(err)?.1;
        *slot = f64::from(entry.as_float().map_err(err)?);
    }
    let area = [
        n[0].min(n[2]),
        n[1].min(n[3]),
        n[0].max(n[2]),
        n[1].max(n[3]),
    ];
    let rotate = edit::inherited(doc, id, b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0)
        .rem_euclid(360);
    Ok((area, rotate))
}

/// Pecah `text` menjadi baris selebar `room` pada ukuran `size` (kata terlalu panjang dipotong).
fn wrap(text: &str, size: f64, room: f64) -> Vec<String> {
    let fits = |s: &str| width(&s.bytes().collect::<Vec<_>>(), size) <= room;
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let try_line = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if fits(&try_line) {
                line = try_line;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // Kata yang lebih lebar daripada kotak dipotong per huruf.
            for c in word.chars() {
                let more = format!("{line}{c}");
                if !fits(&more) && !line.is_empty() {
                    lines.push(std::mem::replace(&mut line, c.to_string()));
                } else {
                    line = more;
                }
            }
        }
        lines.push(line);
    }
    lines
}

/// Ukuran terbesar (paling banyak `max`) yang membuat `text` muat dalam kotak `w` x `h`,
/// beserta barisnya. Tidak muat sampai 4 pt: dipakai 4 pt dan baris yang ada.
pub fn fit_box(text: &str, w: f64, h: f64, max: f64) -> (f64, Vec<String>) {
    let mut size = max.max(4.0);
    loop {
        let lines = wrap(text, size, w);
        if size <= 4.0 || lines.len() as f64 * size * 1.2 <= h {
            return (size, lines);
        }
        size = (size - 0.5).max(4.0);
    }
}

/// Gaya kotak teks baru.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct BoxStyle {
    pub bold: bool,
    pub italic: bool,
    pub align: Align,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    /// Geser mendatar baris selebar `line` di kotak selebar `room`.
    pub fn offset(self, room: f64, line: f64) -> f64 {
        match self {
            Self::Left => 0.0,
            Self::Center => ((room - line) / 2.0).max(0.0),
            Self::Right => (room - line).max(0.0),
        }
    }
}

/// Teks di dalam kotak tampilan `rect` (asal kiri atas): membungkus baris dan mengecilkan
/// huruf sampai muat; perataan, tebal, dan miring dari `style`.
pub fn place_box(
    pdf: &[u8],
    page: usize,
    rect: [f64; 4],
    text: &str,
    max: f64,
    style: BoxStyle,
) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diubah".into());
    }
    let id = *doc
        .get_pages()
        .get(&(page as u32 + 1))
        .ok_or("Halaman tidak ada")?;
    let (area, rotate) = geometry(&doc, id)?;
    encode(text.replace('\n', " ").as_str())?;
    let (m, _, h) = display_matrix(area, rotate);
    let (size, lines) = fit_box(text, rect[2] - rect[0], rect[3] - rect[1], max);
    let skew = if style.italic { 0.2 } else { 0.0 };
    let mut body = format!("q 0 g 0 G BT /{FONT} {size:.2} Tf\n");
    if style.bold {
        body.push_str(&format!("2 Tr {:.2} w\n", size * 0.03));
    }
    for (n, line) in lines.iter().enumerate() {
        let bytes = encode(line)?;
        let x = rect[0] + style.align.offset(rect[2] - rect[0], width(&bytes, size));
        let y = h - rect[1] - size - n as f64 * size * 1.2;
        body.push_str(&format!(
            "1 0 {skew} 1 {x:.2} {y:.2} Tm <{}> Tj\n",
            hex(&bytes)
        ));
    }
    body.push_str("ET Q\n");
    append(&mut doc, id, m, &body)?;
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Ganti `{n}` dengan nomor halaman dan `{N}` dengan jumlah halaman.
pub fn fill(pattern: &str, number: u32, count: usize) -> String {
    pattern
        .replace("{n}", &number.to_string())
        .replace("{N}", &count.to_string())
}

/// Satu baris teks dengan kotaknya.
pub type Boxed = ([f64; 4], String);

/// Tulis hasil OCR sebagai lapisan teks tak terlihat (Tr 3) agar halaman pindaian bisa dicari.
/// `pages`: (halaman mulai 0, baris dengan kotak [x0, y0, x1, y1] dalam koordinat tampilan, asal kiri atas).
pub fn add_text_layer(pdf: &[u8], pages: &[(usize, Vec<Boxed>)]) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diubah".into());
    }
    for (page, lines) in pages {
        let id = *doc
            .get_pages()
            .get(&(*page as u32 + 1))
            .ok_or("Halaman tidak ada")?;
        let (area, rotate) = geometry(&doc, id)?;
        let (m, _, h) = display_matrix(area, rotate);
        let mut body = String::new();
        for ([x0, y0, x1, y1], text) in lines {
            // Huruf di luar WinAnsi dilewati: lapisan ini hanya untuk pencarian.
            let text: String = text
                .chars()
                .filter(|c| matches!(*c as u32, 32..=126 | 160..=255))
                .collect();
            let bytes = encode(&text)?;
            let (box_h, box_w) = (y1 - y0, x1 - x0);
            if bytes.is_empty() || box_h <= 0.0 || box_w <= 0.0 {
                continue;
            }
            let size = (box_h * 0.75).max(1.0);
            let scale = (100.0 * box_w / width(&bytes, size).max(1.0)).clamp(20.0, 500.0);
            body.push_str(&format!(
                "BT 3 Tr /{FONT} {size:.2} Tf {scale:.1} Tz {x0:.2} {:.2} Td <{}> Tj ET
",
                h - (y1 - box_h * 0.2),
                hex(&bytes)
            ));
        }
        if !body.is_empty() {
            append(&mut doc, id, m, &body)?;
        }
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Warna kertas dan tinta di dalam `rect` (piksel: x0, y0, x1, y1) pada gambar `pic`.
/// Kertas = median piksel di cincin tipis tepat di luar kotak; tinta = rata-rata piksel kotak
/// yang jauh berbeda dari kertas (hitam bila tidak ada).
pub(crate) fn sample_colours(pic: &crate::ocr::Pic, rect: [f64; 4]) -> ([u8; 3], [u8; 3]) {
    let at = |x: i64, y: i64| -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x >= pic.w as i64 || y >= pic.h as i64 {
            return None;
        }
        let i = (y as usize * pic.w + x as usize) * 3;
        Some([pic.data[i], pic.data[i + 1], pic.data[i + 2]])
    };
    let (x0, y0) = (rect[0].floor() as i64, rect[1].floor() as i64);
    let (x1, y1) = (rect[2].ceil() as i64, rect[3].ceil() as i64);
    let mut ring: [Vec<u8>; 3] = Default::default();
    for y in (y0 - 3)..(y1 + 3) {
        for x in (x0 - 3)..(x1 + 3) {
            let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
            if inside {
                continue;
            }
            if let Some(c) = at(x, y) {
                for k in 0..3 {
                    ring[k].push(c[k]);
                }
            }
        }
    }
    let mut paper = [255u8; 3];
    for k in 0..3 {
        if !ring[k].is_empty() {
            ring[k].sort_unstable();
            paper[k] = ring[k][ring[k].len() / 2];
        }
    }
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for y in y0..y1 {
        for x in x0..x1 {
            if let Some(c) = at(x, y) {
                let far: i32 = (0..3).map(|k| (c[k] as i32 - paper[k] as i32).abs()).sum();
                if far > 150 {
                    for k in 0..3 {
                        sum[k] += c[k] as u64;
                    }
                    n += 1;
                }
            }
        }
    }
    let ink = if n == 0 {
        [0, 0, 0]
    } else {
        [0, 1, 2].map(|k| (sum[k] / n) as u8)
    };
    (paper, ink)
}

/// Ganti isi satu baris pindaian: tutup kotaknya dengan warna kertas, lalu tulis `text` dengan
/// warna tinta. `rect` = [x0, y0, x1, y1] dalam koordinat tampilan (asal kiri atas), halaman
/// `page` mulai 0. Gambar pindaian di bawahnya tidak diubah.
pub fn rewrite_scan_line(
    pdf: &[u8],
    page: usize,
    rect: [f64; 4],
    text: &str,
) -> Result<Vec<u8>, String> {
    let bytes = encode(text)?;
    let mut doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diubah".into());
    }
    let id = *doc
        .get_pages()
        .get(&(page as u32 + 1))
        .ok_or("Halaman tidak ada")?;
    let [x0, y0, x1, y1] = rect;
    let (box_w, box_h) = (x1 - x0, y1 - y0);
    if box_w <= 0.0 || box_h <= 0.0 {
        return Err("Kotak baris kosong".into());
    }
    let (pic, scale) =
        crate::render::page_to_pic_with(std::sync::Arc::new(pdf.to_vec()), page, |_, _| 2.0)?;
    let s = f64::from(scale);
    let (paper, ink) = sample_colours(&pic, [x0 * s, y0 * s, x1 * s, y1 * s]);
    let rgb = |c: [u8; 3]| c.map(|v| format!("{:.3}", f64::from(v) / 255.0)).join(" ");

    let size = (box_h * 0.75).max(1.0);
    let natural = width(&bytes, size).max(1.0);
    // Terlalu lebar dipepatkan sampai seperempat; sisanya melebar ke kanan.
    let tz = (100.0 * box_w / natural).clamp(75.0, 100.0);
    let drawn = natural * tz / 100.0;
    let cover_w = box_w.max(drawn);
    let (m, _, h) = display_matrix(geometry(&doc, id)?.0, geometry(&doc, id)?.1);
    let pad = 1.0;
    let mut body = format!(
        "q {} rg {:.2} {:.2} {:.2} {:.2} re f Q
",
        rgb(paper),
        x0 - pad,
        h - y1 - pad,
        cover_w + 2.0 * pad,
        box_h + 2.0 * pad
    );
    if !bytes.is_empty() {
        body.push_str(&format!(
            "q {} rg BT /{FONT} {size:.2} Tf {tz:.1} Tz {x0:.2} {:.2} Td <{}> Tj ET Q
",
            rgb(ink),
            h - (y1 - box_h * 0.2),
            hex(&bytes)
        ));
    }
    append(&mut doc, id, m, &body)?;
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_rules() {
        assert_eq!(fill("Hal {n} dari {N}", 2, 9), "Hal 2 dari 9");
        assert!(encode("Rahasia (1) é").is_ok());
        assert!(encode("漢").is_err());
        // Pojok kiri bawah tampilan jatuh di pojok PDF yang benar.
        let (m, w, h) = display_matrix([0., 0., 100., 200.], 90);
        assert_eq!(([m[4], m[5]], w, h), ([100., 0.], 200., 100.));
        assert!((width(b"AA", 10.0) - 13.34).abs() < 1e-9);
    }

    #[test]
    fn colours_come_from_paper_and_ink() {
        // Kertas krem, tinta merah tua di tengah kotak 10x10.
        let (w, h) = (30, 30);
        let mut data = vec![0u8; w * h * 3];
        for p in data.chunks_mut(3) {
            p.copy_from_slice(&[250, 240, 220]);
        }
        for y in 12..18 {
            for x in 12..18 {
                let i = (y * w + x) * 3;
                data[i..i + 3].copy_from_slice(&[120, 10, 10]);
            }
        }
        let pic = crate::ocr::Pic { w, h, data };
        let (paper, ink) = sample_colours(&pic, [10.0, 10.0, 20.0, 20.0]);
        assert_eq!(paper, [250, 240, 220]);
        assert_eq!(ink, [120, 10, 10]);
        // Tanpa tinta: hitam.
        let (_, ink) = sample_colours(&pic, [0.0, 0.0, 8.0, 8.0]);
        assert_eq!(ink, [0, 0, 0]);
    }

    #[test]
    fn ocr_layer_makes_a_blank_page_searchable() {
        use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
        use hayro::hayro_syntax::Pdf;
        use std::sync::Arc;
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
        });
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut blank = Vec::new();
        doc.save_to(&mut blank).unwrap();

        let out = add_text_layer(
            &blank,
            &[(0, vec![([10.0, 10.0, 90.0, 30.0], "KOLOM K1".into())])],
        )
        .unwrap();
        let pdf = Pdf::new(Arc::new(out)).unwrap();
        let content = crate::extract::page_content(
            &pdf.pages()[0],
            &InterpreterCache::new(),
            &InterpreterSettings::default(),
        );
        let (text, _) = crate::extract::plain_text(&content.chars);
        assert_eq!(text.into_iter().collect::<String>().trim(), "KOLOM K1");
    }

    #[test]
    fn long_text_wraps_and_shrinks_to_fit_the_box() {
        let (size, lines) = fit_box("satu dua tiga empat lima enam tujuh", 60.0, 40.0, 20.0);
        assert!(lines.len() > 1 && size < 20.0, "{size} {lines:?}");
        assert!(lines.len() as f64 * size * 1.2 <= 40.0 + 1e-9);
        assert_eq!(
            fit_box("halo", 200.0, 30.0, 12.0),
            (12.0, vec!["halo".to_owned()])
        );
    }

    #[test]
    fn box_text_follows_alignment_bold_and_italic() {
        let mut doc = lopdf::Document::with_version("1.5");
        let pages = doc.new_object_id();
        let page = doc.add_object(lopdf::dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
        });
        doc.objects.insert(
            pages,
            lopdf::Object::Dictionary(lopdf::dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }),
        );
        let root = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        let style = BoxStyle {
            bold: true,
            italic: true,
            align: Align::Right,
        };
        let out = place_box(&bytes, 0, [20.0, 20.0, 220.0, 60.0], "Halo", 20.0, style).unwrap();
        let doc = lopdf::Document::load_mem(&out).unwrap();
        let id = *doc.get_pages().get(&1).unwrap();
        let text = String::from_utf8_lossy(&doc.get_page_content(id)).into_owned();
        assert!(
            text.contains("2 Tr") && text.contains("1 0 0.2 1"),
            "{text}"
        );
        assert_eq!(Align::Right.offset(200.0, 50.0), 150.0);
        assert_eq!(Align::Center.offset(200.0, 50.0), 75.0);
    }
}
