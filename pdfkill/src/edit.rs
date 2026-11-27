//! Tulis balik PDF dengan `lopdf`: gabung, hapus, putar halaman, tambah anotasi.

use std::collections::HashSet;

use lopdf::{Document, Object, ObjectId, Stream, dictionary};

type Result<T> = std::result::Result<T, String>;

fn err(e: lopdf::Error) -> String {
    e.to_string()
}

fn page_id(doc: &Document, number: u32) -> Result<ObjectId> {
    doc.get_pages()
        .get(&number)
        .copied()
        .ok_or_else(|| format!("halaman {number} tidak ada"))
}

/// Nilai atribut halaman, termasuk yang diwarisi dari pohon halaman.
fn inherited(doc: &Document, mut id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut seen = HashSet::new();
    while seen.insert(id) {
        let node = doc.get_dictionary(id).ok()?;
        if let Ok(value) = node.get(key)
            && doc
                .dereference(value)
                .is_ok_and(|(_, v)| !matches!(v, Object::Null))
        {
            return Some(value.clone());
        }
        id = node.get(b"Parent").and_then(Object::as_reference).ok()?;
    }
    None
}

/// Putar halaman (nomor mulai 1) searah jarum jam, kelipatan 90.
pub fn rotate(doc: &mut Document, number: u32, degrees: i64) -> Result<()> {
    if degrees % 90 != 0 {
        return Err("putaran harus kelipatan 90".into());
    }
    let id = page_id(doc, number)?;
    let current = inherited(doc, id, b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let page = doc
        .get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?;
    page.set("Rotate", (current + degrees).rem_euclid(360));
    Ok(())
}

pub fn delete(doc: &mut Document, numbers: &[u32]) -> Result<()> {
    if numbers.len() >= doc.get_pages().len() {
        return Err("tidak boleh menghapus semua halaman".into());
    }
    doc.delete_pages(numbers);
    doc.prune_objects();
    Ok(())
}

/// Anotasi kotak merah dengan tampilan (AP) sendiri agar tampil di semua pembaca.
/// `rect` dalam koordinat PDF (asal kiri bawah).
pub fn add_square(doc: &mut Document, number: u32, rect: [f32; 4]) -> Result<()> {
    let id = page_id(doc, number)?;
    let [x0, y0, x1, y1] = rect;
    let (w, h) = (x1 - x0, y1 - y0);
    let drawing = format!("1 0 0 RG 2 w 1 1 {} {} re S", w - 2.0, h - 2.0);
    let appearance = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), w.into(), h.into()],
        },
        drawing.into_bytes(),
    ));
    let annotation = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Square",
        "Rect" => vec![x0.into(), y0.into(), x1.into(), y1.into()],
        "C" => vec![1.into(), 0.into(), 0.into()],
        "F" => 4,
        "P" => id,
        "AP" => dictionary! { "N" => appearance },
    });

    // /Annots bisa berupa larik langsung atau rujukan ke larik.
    let mut annots = match doc.get_dictionary(id).map_err(err)?.get(b"Annots") {
        Ok(value) => doc
            .dereference(value)
            .and_then(|(_, v)| v.as_array())
            .map_err(err)?
            .clone(),
        Err(_) => Vec::new(),
    };
    annots.push(annotation.into());
    let page = doc
        .get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?;
    page.set("Annots", annots);
    Ok(())
}

/// Gabung halaman beberapa dokumen berurutan.
///
/// Belum dibawa: bookmark, isian formulir (AcroForm), pengaturan layer (OCProperties),
/// dan tujuan bernama.
pub fn merge(documents: Vec<Document>) -> Result<Document> {
    let mut out = Document::with_version("1.7");
    let pages_id = out.new_object_id();
    let mut next = pages_id.0 + 1;
    let mut kids = Vec::new();

    for mut doc in documents {
        // Salin atribut warisan ke tiap halaman sebelum pohon halaman lama dibuang.
        for id in doc.get_pages().into_values() {
            let media = inherited(&doc, id, b"MediaBox");
            let crop = inherited(&doc, id, b"CropBox").or_else(|| media.clone());
            let resources = inherited(&doc, id, b"Resources");
            let rotation = inherited(&doc, id, b"Rotate").unwrap_or(Object::Integer(0));
            let page = doc
                .get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .map_err(err)?;
            for (key, value) in [
                ("MediaBox", media),
                ("CropBox", crop),
                ("Resources", resources),
            ] {
                if let Some(value) = value {
                    page.set(key, value);
                }
            }
            page.set("Rotate", rotation);
        }
        doc.renumber_objects_with(next);
        next = doc.max_id + 1;
        for id in doc.get_pages().into_values() {
            let page = doc
                .get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .map_err(err)?;
            page.set("Parent", pages_id);
            kids.push(Object::Reference(id));
        }
        out.objects.extend(doc.objects);
    }

    let count = kids.len() as u32;
    out.objects.insert(
        pages_id,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into(),
    );
    out.max_id = next - 1;
    let catalog = out.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    out.trailer.set("Root", catalog);
    out.prune_objects();
    out.renumber_objects();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dokumen dengan atribut halaman diwarisi dari induk.
    fn sample(pages: usize, width: i64) -> Document {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let kids: Vec<Object> = (0..pages)
            .map(|_| {
                doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id })
                    .into()
            })
            .collect();
        doc.objects.insert(
            pages_id,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => pages as i64, "Rotate" => 90,
                "MediaBox" => vec![0.into(), 0.into(), width.into(), 800.into()],
            }
            .into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc
    }

    fn reload(mut doc: Document) -> Document {
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        Document::load_mem(&bytes).unwrap()
    }

    #[test]
    fn merge_keeps_order_and_inherited_attributes() {
        let merged = reload(merge(vec![sample(2, 300), sample(1, 600)]).unwrap());
        let widths: Vec<i64> = merged
            .get_pages()
            .into_values()
            .map(|id| {
                assert_eq!(
                    inherited(&merged, id, b"Rotate").unwrap().as_i64().unwrap(),
                    90
                );
                inherited(&merged, id, b"MediaBox")
                    .unwrap()
                    .as_array()
                    .unwrap()[2]
                    .as_i64()
                    .unwrap()
            })
            .collect();
        assert_eq!(widths, [300, 300, 600]);
    }

    #[test]
    fn rotate_adds_to_inherited_value() {
        let mut doc = sample(2, 300);
        rotate(&mut doc, 1, -180).unwrap();
        let doc = reload(doc);
        assert_eq!(
            inherited(&doc, page_id(&doc, 1).unwrap(), b"Rotate")
                .unwrap()
                .as_i64()
                .unwrap(),
            270
        );
        assert!(rotate(&mut sample(1, 300), 1, 45).is_err());
    }

    #[test]
    fn delete_and_annotate() {
        let mut doc = sample(3, 300);
        delete(&mut doc, &[2]).unwrap();
        add_square(&mut doc, 1, [10.0, 10.0, 60.0, 40.0]).unwrap();
        add_square(&mut doc, 1, [20.0, 20.0, 70.0, 50.0]).unwrap();
        let doc = reload(doc);
        assert_eq!(doc.get_pages().len(), 2);
        assert_eq!(
            doc.get_page_annotations(page_id(&doc, 1).unwrap())
                .unwrap()
                .len(),
            2
        );
        assert!(delete(&mut sample(1, 300), &[1]).is_err());
    }
}
