//! Takeoff ke PDF: digambar ke salinan (tampil di semua pembaca), atau sebagai anotasi
//! pengukuran standar yang bisa diubah di penampil lain. PDF asli tidak diubah.

use std::fmt::Write as _;
use std::sync::Arc;

use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use lopdf::{Document, Object, Stream, dictionary};

use crate::edit::err;
use crate::pdf_export::{self, Item, Rgb};
use crate::takeoff::{Kind, Point, Takeoff, arc_points, format_quantity};

fn rgb(hex: &str) -> Rgb {
    let value = hex
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .unwrap_or(0x0a84ff);
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b]
}

fn middle(points: &[Point]) -> Point {
    let n = points.len().max(1) as f64;
    let sum = points
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    [sum[0] / n, sum[1] / n]
}

fn circle_points([x, y]: Point, edge: Point) -> Vec<Point> {
    let r = (edge[0] - x).hypot(edge[1] - y);
    (0..64)
        .map(|i| {
            let a = std::f64::consts::TAU * f64::from(i) / 64.0;
            [x + r * a.cos(), y + r * a.sin()]
        })
        .collect()
}

/// Isi gambar tiap halaman: ukuran yang tampil, angkanya, dan legenda bila dipasang.
pub fn drawings(takeoff: &Takeoff) -> Vec<(usize, Vec<Item>)> {
    drawings_with(takeoff, true)
}

/// Seperti `drawings`; `legend` = false menghilangkan legenda.
pub fn drawings_with(takeoff: &Takeoff, legend: bool) -> Vec<(usize, Vec<Item>)> {
    let mut pages = std::collections::BTreeMap::<usize, Vec<Item>>::new();
    for m in &takeoff.data.measures {
        let Some(item) = takeoff.item(m.item_id).filter(|i| !i.hidden) else {
            continue;
        };
        if m.pts.is_empty() || (m.deduct && !takeoff.deduct_shown()) {
            continue;
        }
        let color = rgb(&item.color);
        let list = pages.entry(m.page).or_default();
        let outline = match (item.kind, m.pts.as_slice()) {
            (Kind::Count, _) => {
                list.extend(m.pts.iter().map(|&at| Item::Point {
                    at,
                    radius: 4.0,
                    square: false,
                    color,
                }));
                continue;
            }
            (Kind::Circle, &[center, edge, ..]) => circle_points(center, edge),
            (Kind::Arc, &[a, b, c]) => arc_points(a, b, c),
            _ => m.pts.clone(),
        };
        let closed = matches!(item.kind, Kind::Area | Kind::Circle);
        list.push(Item::Path {
            points: outline.clone(),
            closed,
            color,
            width: 1.5,
            fill: closed && !m.deduct,
        });
        if takeoff.labels_shown()
            && let Some(q) = takeoff.quantity(m)
        {
            let sign = if m.deduct { "-" } else { "" };
            let text = format!("{sign}{}", format_quantity(q, item.kind.unit()));
            let at = if closed {
                middle(&outline)
            } else {
                middle(&[outline[(outline.len() - 1) / 2], outline[outline.len() / 2]])
            };
            let half = pdf_export::text_width(&text, 9.0) / 2.0;
            list.push(Item::Text {
                at: [at[0] - half, at[1]],
                text,
                size: 9.0,
                color: [20, 20, 20],
                halo: true,
            });
        }
    }
    // Legenda per halaman, di tempat yang sama dengan di layar.
    for (&page, list) in &mut pages {
        if !legend {
            break;
        }
        let Some([x, y]) = takeoff.legend_at(page) else {
            continue;
        };
        let rows: Vec<(Rgb, String)> = takeoff
            .data
            .items
            .iter()
            .filter(|i| !i.hidden)
            .filter_map(|item| {
                let t = takeoff.totals_where(item.id, |m| m.page == page);
                let unit = t.unit.unwrap_or(item.kind.unit());
                (t.count > t.unscaled).then(|| {
                    let text = format!("{}  {}", item.name, format_quantity(t.amount, unit));
                    (rgb(&item.color), text)
                })
            })
            .collect();
        let widest = rows
            .iter()
            .map(|(_, t)| pdf_export::text_width(t, 9.0))
            .fold(50.0, f64::max);
        let height = (rows.len() as f64 + 1.0) * 14.0 + 8.0;
        list.push(Item::Box {
            rect: [x, y, x + widest + 28.0, y + height],
            fill: [255, 255, 255],
            border: Some([150, 150, 150]),
        });
        let text = |at: Point, text: String| Item::Text {
            at,
            text,
            size: 9.0,
            color: [0, 0, 0],
            halo: false,
        };
        list.push(text([x + 6.0, y + 14.0], "Legenda".into()));
        for (i, (color, label)) in rows.into_iter().enumerate() {
            let top = y + 18.0 + i as f64 * 14.0;
            list.push(Item::Box {
                rect: [x + 6.0, top + 2.0, x + 15.0, top + 11.0],
                fill: color,
                border: None,
            });
            list.push(text([x + 20.0, top + 10.0], label));
        }
    }
    pages.into_iter().collect()
}

/// Satukan isi halaman yang sama: tiap halaman hanya boleh digambar sekali.
pub fn merged(pages: Vec<(usize, Vec<Item>)>) -> Vec<(usize, Vec<Item>)> {
    let mut map = std::collections::BTreeMap::<usize, Vec<Item>>::new();
    for (page, items) in pages {
        map.entry(page).or_default().extend(items);
    }
    map.into_iter().collect()
}

fn utf16(text: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
    Object::String(bytes, lopdf::StringFormat::Hexadecimal)
}

fn reals(values: &[f64]) -> Vec<Object> {
    values.iter().map(|&v| Object::Real(v as f32)).collect()
}

/// Kamus Measure (ISO 32000): skala dari satuan halaman ke meter dan meter persegi.
fn measure_dictionary(m_per_pt: f64) -> lopdf::Dictionary {
    let format = |unit: &str, factor: f64| {
        vec![Object::Dictionary(dictionary! {
            "Type" => "NumberFormat",
            "U" => utf16(unit),
            "C" => Object::Real(factor as f32),
        })]
    };
    dictionary! {
        "Type" => "Measure",
        "Subtype" => "RL",
        "R" => utf16(&format!("1 pt = {m_per_pt:.6} m")),
        "X" => format("m", m_per_pt),
        "D" => format("m", 1.0),
        "A" => format("m²", 1.0),
    }
}

/// Garis, Ruas, dan Luas berskala sebagai anotasi Line, PolyLine, dan Polygon.
/// Mengembalikan (PDF, jumlah ditulis, jumlah dilewati).
pub fn annotate(pdf: &Arc<Vec<u8>>, takeoff: &Takeoff) -> Result<(Vec<u8>, usize, usize), String> {
    let view = Pdf::new(pdf.clone()).map_err(|e| format!("{e:?}"))?;
    let mut doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diekspor".into());
    }
    let ids = doc.get_pages();
    let (mut written, mut skipped) = (0, 0);
    for m in &takeoff.data.measures {
        let Some(item) = takeoff.item(m.item_id).filter(|i| !i.hidden) else {
            continue;
        };
        let area = item.kind == Kind::Area;
        let supported = matches!(item.kind, Kind::Linear | Kind::Segment | Kind::Area);
        let scale = takeoff.scale_at(m.page, m.pts.first().copied());
        let (true, Some(scale), Some(quantity), true) =
            (supported, scale, takeoff.quantity(m), m.pts.len() >= 2)
        else {
            skipped += 1;
            continue;
        };
        let (Some(page), Some(&page_id)) =
            (view.pages().get(m.page), ids.get(&(m.page as u32 + 1)))
        else {
            skipped += 1;
            continue;
        };
        // Dari koordinat tampilan kembali ke ruang halaman.
        let back = page.initial_transform(true).to_kurbo().inverse();
        let [a, b, c, d, e, f] = back.as_coeffs();
        let points: Vec<Point> = m
            .pts
            .iter()
            .map(|&[x, y]| [a * x + c * y + e, b * x + d * y + f])
            .collect();
        let low = |k: usize| points.iter().map(|p| p[k]).fold(f64::MAX, f64::min) - 4.0;
        let high = |k: usize| points.iter().map(|p| p[k]).fold(f64::MIN, f64::max) + 4.0;
        let rect = [low(0), low(1), high(0), high(1)];
        let color = rgb(&item.color).map(|v| f64::from(v) / 255.0);

        let mut drawing = format!("{:.3} {:.3} {:.3} RG 1.5 w\n", color[0], color[1], color[2]);
        for (i, p) in points.iter().enumerate() {
            let op = if i == 0 { 'm' } else { 'l' };
            let _ = writeln!(drawing, "{:.2} {:.2} {op}", p[0], p[1]);
        }
        drawing.push_str(if area { "h S" } else { "S" });
        let appearance = doc.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => reals(&rect) },
            drawing.into_bytes(),
        ));

        let flat: Vec<f64> = points.iter().flatten().copied().collect();
        let sign = if m.deduct { "- " } else { "" };
        let shown = format!("{sign}{}", format_quantity(quantity, item.kind.unit()));
        let mut note = dictionary! {
            "Type" => "Annot",
            "Rect" => reals(&rect),
            "Contents" => utf16(&shown),
            "Subj" => utf16(&item.name),
            "C" => reals(&color),
            "F" => 4,
            "P" => page_id,
            "AP" => dictionary! { "N" => appearance },
            "Measure" => measure_dictionary(scale),
        };
        if area {
            note.set("Subtype", "Polygon");
            note.set("Vertices", reals(&flat));
            note.set("IT", "PolygonDimension");
        } else if points.len() == 2 {
            note.set("Subtype", "Line");
            note.set("L", reals(&flat));
            note.set("IT", "LineDimension");
        } else {
            note.set("Subtype", "PolyLine");
            note.set("Vertices", reals(&flat));
            note.set("IT", "PolyLineDimension");
        }
        let note = doc.add_object(note);
        let mut list = match doc.get_dictionary(page_id).map_err(err)?.get(b"Annots") {
            Ok(value) => doc
                .dereference(value)
                .and_then(|(_, v)| v.as_array())
                .map_err(err)?
                .clone(),
            Err(_) => Vec::new(),
        };
        list.push(note.into());
        doc.get_object_mut(page_id)
            .and_then(Object::as_dict_mut)
            .map_err(err)?
            .set("Annots", list);
        written += 1;
    }
    if written == 0 {
        return Err("Belum ada ukuran Garis, Ruas, atau Luas berskala".into());
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok((out, written, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report_pdf::{Table, render};

    #[test]
    fn markup_and_annotations_on_a_real_page() {
        let table = Table {
            title: "x".into(),
            columns: vec![("a", 100.0, false)],
            rows: Vec::new(),
        };
        let pdf = Arc::new(render("Uji", "", &[table]).unwrap());
        let mut t = Takeoff::default();
        let line = t.add_item(Kind::Linear);
        t.add_measure(line, 0, vec![[10., 10.], [110., 10.]], false);
        let count = t.add_item(Kind::Count);
        t.add_measure(count, 0, vec![[50., 50.]], false);
        assert!(annotate(&pdf, &t).is_err());
        t.set_scale(0, 0.5, 1);
        let (bytes, written, skipped) = annotate(&pdf, &t).unwrap();
        assert_eq!((written, skipped), (1, 1));
        let doc = Document::load_mem(&bytes).unwrap();
        let page = doc.get_pages()[&1];
        assert_eq!(doc.get_page_annotations(page).unwrap().len(), 1);

        t.set_legend(0, Some([12., 12.]));
        let pages = drawings(&t);
        assert_eq!(pages.len(), 1);
        assert!(pdf_export::burn(&pdf, &pages).is_ok());
    }
}
