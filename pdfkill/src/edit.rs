//! Tulis balik PDF dengan `lopdf`: hapus, putar halaman, tambah anotasi. Gabung ada di `merge.rs`.

use std::collections::{HashMap, HashSet};

use lopdf::{Document, Object, ObjectId, Stream, dictionary};

type Result<T> = std::result::Result<T, String>;

pub(crate) fn err(e: lopdf::Error) -> String {
    e.to_string()
}

fn page_id(doc: &Document, number: u32) -> Result<ObjectId> {
    doc.get_pages()
        .get(&number)
        .copied()
        .ok_or_else(|| format!("halaman {number} tidak ada"))
}

/// Nilai atribut halaman, termasuk yang diwarisi dari pohon halaman.
pub(crate) fn inherited(doc: &Document, mut id: ObjectId, key: &[u8]) -> Option<Object> {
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
    let pages = doc.get_pages();
    let gone = numbers
        .iter()
        .filter_map(|n| pages.get(n).map(|&id| (id, None)))
        .collect();
    // Lebih dulu: `delete_pages` hanya membuang rujukannya dan menyisakan tujuan rusak.
    retarget(doc, &gone);
    let widgets = widgets_on(doc, gone.keys().copied());
    drop_widgets(doc, &widgets);
    doc.delete_pages(numbers);
    doc.prune_objects();
    Ok(())
}

/// Rujukan anotasi isian (Widget) di halaman `pages`.
fn widgets_on(doc: &Document, pages: impl Iterator<Item = ObjectId>) -> HashSet<ObjectId> {
    let mut out = HashSet::new();
    for page in pages {
        let Ok(dict) = doc.get_dictionary(page) else {
            continue;
        };
        let Some(annots) = dict
            .get(b"Annots")
            .ok()
            .and_then(|a| doc.dereference(a).ok())
            .and_then(|(_, o)| o.as_array().ok())
        else {
            continue;
        };
        for annot in annots {
            if let Ok(id) = annot.as_reference()
                && doc.get_dictionary(id).is_ok_and(|d| {
                    d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Widget")
                })
            {
                out.insert(id);
            }
        }
    }
    out
}

/// Keluarkan `widgets` dari isian formulir; isian yang kehilangan semua widget-nya ikut pergi.
/// Tanpa ini isian yatim tetap menahan halaman yang dihapus (dan isinya) di berkas.
fn drop_widgets(doc: &mut Document, widgets: &HashSet<ObjectId>) {
    if widgets.is_empty() {
        return;
    }
    fn keep(doc: &mut Document, list: &mut Vec<Object>, widgets: &HashSet<ObjectId>, depth: usize) {
        list.retain_mut(|item| {
            let Ok(id) = item.as_reference() else {
                return true;
            };
            if widgets.contains(&id) {
                return false;
            }
            let kids = doc
                .get_dictionary(id)
                .ok()
                .and_then(|d| d.get(b"Kids").ok())
                .and_then(|k| k.as_array().ok())
                .cloned();
            let Some(mut kids) = kids else {
                return true;
            };
            if depth >= 16 {
                return true;
            }
            let before = kids.len();
            keep(doc, &mut kids, widgets, depth + 1);
            if kids.len() != before
                && let Ok(field) = doc.get_object_mut(id).and_then(Object::as_dict_mut)
            {
                field.set("Kids", kids.clone());
            }
            before == 0 || !kids.is_empty()
        });
    }
    let Some(form) = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .cloned()
    else {
        return;
    };
    let (form_id, direct) = match form.as_reference() {
        Ok(id) => (Some(id), None),
        Err(_) => (None, Some(form)),
    };
    let dict = match (form_id, direct) {
        (Some(id), _) => doc.get_dictionary(id).ok().cloned(),
        (_, Some(Object::Dictionary(d))) => Some(d),
        _ => None,
    };
    let Some(dict) = dict else {
        return;
    };
    let fields = dict
        .get(b"Fields")
        .ok()
        .and_then(|f| doc.dereference(f).ok())
        .and_then(|(_, o)| o.as_array().ok())
        .cloned();
    let Some(mut fields) = fields else {
        return;
    };
    keep(doc, &mut fields, widgets, 0);
    match form_id {
        Some(id) => {
            if let Ok(d) = doc.get_object_mut(id).and_then(Object::as_dict_mut) {
                d.set("Fields", fields);
            }
        }
        None => {
            if let Ok(c) = doc.catalog_mut()
                && let Ok(Object::Dictionary(d)) = c.get_mut(b"AcroForm")
            {
                d.set("Fields", fields);
            }
        }
    }
}

/// Alihkan tujuan bookmark dan tautan: ke halaman pengganti, atau kosong bila halamannya dibuang.
pub(crate) fn retarget(doc: &mut Document, pages: &HashMap<ObjectId, Option<ObjectId>>) {
    fn walk(object: &mut Object, pages: &HashMap<ObjectId, Option<ObjectId>>) {
        match object {
            Object::Array(items) => {
                // Tujuan = [halaman /XYZ ...] atau [halaman /Fit... ...].
                let target = match items.as_slice() {
                    [Object::Reference(page), Object::Name(fit), ..]
                        if fit == b"XYZ" || fit.starts_with(b"Fit") =>
                    {
                        pages.get(page).copied()
                    }
                    _ => None,
                };
                match target {
                    Some(Some(new)) => items[0] = new.into(),
                    Some(None) => *object = Object::Null,
                    None => items.iter_mut().for_each(|o| walk(o, pages)),
                }
            }
            Object::Dictionary(dict) => dict.iter_mut().for_each(|(_, o)| walk(o, pages)),
            Object::Stream(stream) => stream.dict.iter_mut().for_each(|(_, o)| walk(o, pages)),
            _ => {}
        }
    }
    doc.objects.values_mut().for_each(|o| walk(o, pages));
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
    fn destinations_follow_deleted_and_replaced_pages() {
        let mut doc = sample(3, 300);
        let [one, two, three] = [1, 2, 3].map(|n| page_id(&doc, n).unwrap());
        let to = |page: ObjectId| Object::Array(vec![page.into(), "Fit".into()]);
        let dead = doc.add_object(dictionary! { "Dest" => to(two) });
        // Tujuan lewat aksi, dengan lariknya sebagai objek sendiri.
        let shared = doc.add_object(to(three));
        let live =
            doc.add_object(dictionary! { "A" => dictionary! { "S" => "GoTo", "D" => shared } });
        let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalog = doc.get_object_mut(root).unwrap().as_dict_mut().unwrap();
        catalog.set("Uji", vec![dead.into(), live.into()]);

        delete(&mut doc, &[2]).unwrap();
        let dest = doc.get_dictionary(dead).unwrap().get(b"Dest").unwrap();
        assert!(matches!(dest, Object::Null));
        assert_eq!(doc.get_object(shared).unwrap(), &to(three));

        retarget(&mut doc, &HashMap::from([(three, Some(one))]));
        assert_eq!(doc.get_object(shared).unwrap(), &to(one));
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
