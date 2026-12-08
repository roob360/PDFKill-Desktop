//! "Ekspor PDF": penanda progres bertanggal digambar ke salinan PDF. PDF asli tidak diubah.
//!
//! Semua digambar dalam koordinat tampilan (asal kiri atas, setelah rotasi halaman), memakai
//! transformasi yang sama dengan yang dipakai layar.

use std::fmt::Write as _;
use std::sync::Arc;

use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use crate::edit::{err, inherited};
use crate::takeoff::Point;

pub type Rgb = [u8; 3];

/// Satu gambar di halaman, koordinat tampilan.
pub enum Item {
    /// Garis atau area. `fill` memakai tembus pandang.
    Path {
        points: Vec<Point>,
        closed: bool,
        color: Rgb,
        width: f64,
        fill: bool,
    },
    /// Isian area tanpa garis tepi: penuh, atau tembus pandang 20%.
    Fill {
        points: Vec<Point>,
        color: Rgb,
        solid: bool,
    },
    /// Penanda titik.
    Point {
        at: Point,
        radius: f64,
        square: bool,
        color: Rgb,
    },
    /// Kotak penuh dengan garis tepi (latar legenda dan kunci warnanya).
    Box {
        rect: [f64; 4],
        fill: Rgb,
        border: Option<Rgb>,
    },
    /// `at` = garis dasar sisi kiri. `halo` memberi tepi putih.
    Text {
        at: Point,
        text: String,
        size: f64,
        color: Rgb,
        halo: bool,
    },
}

/// Perkiraan lebar teks Helvetica tebal.
pub fn text_width(text: &str, size: f64) -> f64 {
    text.chars().count() as f64 * size * 0.58
}

/// Teks dalam WinAnsi, sebagai string heksadesimal PDF.
fn hex_text(text: &str) -> String {
    text.chars()
        .map(|c| match u32::from(c) {
            code @ (0x20..=0x7e | 0xa0..=0xff) => format!("{code:02X}"),
            _ => "3F".to_owned(),
        })
        .collect()
}

fn components(c: Rgb) -> String {
    let [r, g, b] = c.map(|v| f64::from(v) / 255.0);
    format!("{r:.3} {g:.3} {b:.3}")
}

fn path(out: &mut String, points: &[Point], closed: bool) {
    for (i, p) in points.iter().enumerate() {
        let op = if i == 0 { 'm' } else { 'l' };
        let _ = writeln!(out, "{:.2} {:.2} {op}", p[0], p[1]);
    }
    if closed {
        out.push_str("h\n");
    }
}

/// Lingkaran sebagai empat kurva.
fn circle(out: &mut String, [x, y]: Point, r: f64) {
    let k = r * 0.552_284_75;
    let _ = writeln!(
        out,
        "{a:.2} {y:.2} m\n{a:.2} {b:.2} {c:.2} {d:.2} {x:.2} {d:.2} c\n{e:.2} {d:.2} {f:.2} {b:.2} {f:.2} {y:.2} c\n{f:.2} {g:.2} {e:.2} {h:.2} {x:.2} {h:.2} c\n{c:.2} {h:.2} {a:.2} {g:.2} {a:.2} {y:.2} c\nh",
        a = x + r,
        b = y + k,
        c = x + k,
        d = y + r,
        e = x - k,
        f = x - r,
        g = y - k,
        h = y - r,
    );
}

fn draw(out: &mut String, item: &Item) {
    match item {
        Item::Path {
            points,
            closed,
            color,
            width,
            fill,
        } => {
            if points.len() < 2 {
                return;
            }
            if *fill {
                let _ = writeln!(out, "q /PKA gs {} rg", components(*color));
                path(out, points, true);
                out.push_str("f Q\n");
            }
            let _ = writeln!(out, "q {} RG {width:.2} w 1 J 1 j", components(*color));
            path(out, points, *closed);
            out.push_str("S Q\n");
        }
        Item::Fill {
            points,
            color,
            solid,
        } => {
            let state = if *solid { "" } else { " /PKC gs" };
            let _ = writeln!(out, "q{state} {} rg", components(*color));
            path(out, points, true);
            out.push_str("f Q\n");
        }
        Item::Point {
            at,
            radius,
            square,
            color,
        } => {
            let outline = |out: &mut String| {
                if *square {
                    let _ = writeln!(
                        out,
                        "{:.2} {:.2} {s:.2} {s:.2} re",
                        at[0] - radius,
                        at[1] - radius,
                        s = radius * 2.0
                    );
                } else {
                    circle(out, *at, *radius);
                }
            };
            let tint = components(*color);
            let _ = writeln!(out, "q /PKB gs {tint} rg");
            outline(out);
            let _ = writeln!(out, "f Q\nq {tint} RG 1.2 w");
            outline(out);
            out.push_str("S Q\n");
        }
        Item::Box { rect, fill, border } => {
            let [x, y, x1, y1] = *rect;
            let _ = writeln!(out, "q {} rg", components(*fill));
            let _ = writeln!(out, "{x:.2} {y:.2} {:.2} {:.2} re", x1 - x, y1 - y);
            match border {
                Some(border) => {
                    let _ = writeln!(out, "{} RG 1 w B Q", components(*border));
                }
                None => out.push_str("f Q\n"),
            }
        }
        Item::Text {
            at,
            text,
            size,
            color,
            halo,
        } => {
            if text.is_empty() {
                return;
            }
            // Matriks teks membalik sumbu y kembali agar huruf tegak.
            let show = format!(
                "BT /PKF {size:.2} Tf 1 0 0 -1 {:.2} {:.2} Tm <{}> Tj ET",
                at[0],
                at[1],
                hex_text(text)
            );
            if *halo {
                let _ = writeln!(out, "q 1 1 1 RG 2 w 1 j 1 Tr {show} Q");
            }
            let _ = writeln!(out, "q {} rg 0 Tr {show} Q", components(*color));
        }
    }
}

/// Isi kamus (langsung atau rujukan) sebagai salinan.
fn dictionary_of(doc: &Document, value: Option<&Object>) -> Dictionary {
    value
        .and_then(|v| doc.dereference(v).ok())
        .and_then(|(_, v)| v.as_dict().ok().cloned())
        .unwrap_or_default()
}

/// Tambahkan sumber daya milik kita tanpa mengubah kamus yang dipakai bersama halaman lain.
fn add_resources(
    doc: &mut Document,
    page: ObjectId,
    added: &[(&str, &str, ObjectId)],
) -> Result<(), String> {
    let inherited = inherited(doc, page, b"Resources");
    let mut resources = dictionary_of(doc, inherited.as_ref());
    for &(kind, name, id) in added {
        let mut entries = dictionary_of(doc, resources.get(kind.as_bytes()).ok());
        entries.set(name, id);
        resources.set(kind, entries);
    }
    doc.get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Resources", resources);
    Ok(())
}

/// Gambar `pages[n]` = (indeks halaman mulai 0, isinya) ke salinan `pdf`.
pub fn burn(pdf: &Arc<Vec<u8>>, pages: &[(usize, Vec<Item>)]) -> Result<Vec<u8>, String> {
    let view = Pdf::new(pdf.clone()).map_err(|e| format!("{e:?}"))?;
    let mut doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diekspor".into());
    }
    let ids = doc.get_pages();
    let font = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica-Bold",
        "Encoding" => "WinAnsiEncoding",
    });
    let alpha = doc.add_object(dictionary! { "Type" => "ExtGState", "ca" => 0.3 });
    let solid = doc.add_object(dictionary! { "Type" => "ExtGState", "ca" => 0.55 });
    let faint = doc.add_object(dictionary! { "Type" => "ExtGState", "ca" => 0.2 });
    let added = [
        ("Font", "PKF", font),
        ("ExtGState", "PKA", alpha),
        ("ExtGState", "PKB", solid),
        ("ExtGState", "PKC", faint),
    ];
    // Isi asli dibungkus q ... Q agar keadaan grafisnya tidak terbawa.
    let open = doc.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));

    for (index, items) in pages {
        let page = view.pages().get(*index).ok_or("Halaman tidak ada")?;
        let id = *ids.get(&(*index as u32 + 1)).ok_or("Halaman tidak ada")?;
        // Kebalikan transformasi tampilan: dari layar kembali ke ruang halaman.
        let [a, b, c, d, e, f] = page
            .initial_transform(true)
            .to_kurbo()
            .inverse()
            .as_coeffs();
        let mut content = format!("Q\nq {a:.6} {b:.6} {c:.6} {d:.6} {e:.4} {f:.4} cm\n");
        for item in items {
            draw(&mut content, item);
        }
        content.push_str("Q\n");
        let ours = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));

        let existing = doc
            .get_dictionary(id)
            .map_err(err)?
            .get(b"Contents")
            .ok()
            .cloned();
        let mut contents = vec![Object::Reference(open)];
        match existing {
            Some(Object::Array(list)) => contents.extend(list),
            Some(Object::Reference(r)) => match doc.get_object(r) {
                Ok(Object::Array(list)) => contents.extend(list.clone()),
                _ => contents.push(Object::Reference(r)),
            },
            _ => {}
        }
        contents.push(Object::Reference(ours));
        add_resources(&mut doc, id, &added)?;
        doc.get_object_mut(id)
            .and_then(Object::as_dict_mut)
            .map_err(err)?
            .set("Contents", contents);
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Region, render_region};
    use hayro::RenderCache;
    use hayro::hayro_interpret::InterpreterSettings;

    /// Halaman kosong dengan kotak potong tidak di nol dan rotasi tertentu.
    fn blank(rotate: i64) -> Arc<Vec<u8>> {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        // Isi asli menggeser sistem koordinat dan sengaja tidak memulihkannya.
        let content = doc.add_object(Stream::new(
            Dictionary::new(),
            b"1 0 0 1 500 500 cm".to_vec(),
        ));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
        });
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1, "Rotate" => rotate,
                "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
                "CropBox" => vec![20.into(), 30.into(), 220.into(), 330.into()],
            }
            .into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        Arc::new(out)
    }

    #[test]
    fn marks_land_where_the_screen_shows_them() {
        let red = [255, 0, 0];
        for rotate in [0, 90, 180, 270] {
            let items = vec![
                Item::Box {
                    rect: [10.0, 20.0, 30.0, 40.0],
                    fill: red,
                    border: None,
                },
                Item::Point {
                    at: [100.0, 60.0],
                    radius: 8.0,
                    square: false,
                    color: red,
                },
                Item::Text {
                    at: [50.0, 150.0],
                    text: "HH".into(),
                    size: 40.0,
                    color: [0, 0, 255],
                    halo: true,
                },
            ];
            let out = burn(&blank(rotate), &[(0, items)]).unwrap();
            let pdf = Pdf::new(out).unwrap();
            let page = &pdf.pages()[0];
            let (w, h) = page.render_dimensions();
            let region = Region {
                x: 0,
                y: 0,
                w: w as u16,
                h: h as u16,
            };
            let cache = RenderCache::new();
            let image =
                render_region(page, &cache, &InterpreterSettings::default(), 1.0, region).unwrap();
            let data = image.data_as_u8_slice();
            let pixel = |x: usize, y: usize| -> [u8; 3] {
                let at = (y * w as usize + x) * 4;
                [data[at], data[at + 1], data[at + 2]]
            };
            assert_eq!(pixel(20, 30), red, "kotak, rotasi {rotate}");
            assert_eq!(
                pixel(20, 50),
                [255, 255, 255],
                "di bawah kotak, rotasi {rotate}"
            );
            // Isi titik tembus pandang: merah muda.
            let inside = pixel(100, 60);
            assert!(
                inside[0] == 255 && inside[1] > 90 && inside[1] < 140,
                "{rotate}: {inside:?}"
            );
            // Huruf tegak: "H" berdiri di atas garis dasar, bukan di bawahnya.
            let blue = |y0: usize, y1: usize| {
                (y0..y1)
                    .flat_map(|y| (50..100).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        let p = pixel(x, y);
                        p[2] > 200 && p[0] < 60
                    })
                    .count()
            };
            assert!(
                blue(122, 148) > 100,
                "teks di atas garis dasar, rotasi {rotate}"
            );
            assert_eq!(
                blue(153, 175),
                0,
                "tidak ada teks di bawah, rotasi {rotate}"
            );
        }
    }

    #[test]
    fn text_outside_winansi_is_replaced() {
        assert_eq!(hex_text("A·é€"), "41B7E93F");
    }
}
