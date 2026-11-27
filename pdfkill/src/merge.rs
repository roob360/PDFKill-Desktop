//! Gabung PDF tanpa menghilangkan bookmark, layer, dan isian formulir.
//!
//! Tujuan bernama diubah menjadi tujuan langsung sebelum digabung, supaya nama yang sama
//! di dua berkas tidak bertabrakan. Tidak dibawa: label nomor halaman, struktur tag,
//! metadata, XFA, dan konfigurasi layer alternatif.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat, dictionary};

use crate::edit::{err, inherited};

type Result<T> = std::result::Result<T, String>;

pub(crate) fn resolve<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Object> {
    doc.dereference(object).ok().map(|(_, o)| o)
}

pub(crate) fn dict_at(doc: &Document, parent: &Dictionary, key: &[u8]) -> Option<Dictionary> {
    resolve(doc, parent.get(key).ok()?)?.as_dict().ok().cloned()
}

fn array_at(doc: &Document, parent: &Dictionary, key: &[u8]) -> Option<Vec<Object>> {
    resolve(doc, parent.get(key).ok()?)?
        .as_array()
        .ok()
        .cloned()
}

pub(crate) fn reference_at(dict: &Dictionary, key: &[u8]) -> Option<ObjectId> {
    dict.get(key).and_then(Object::as_reference).ok()
}

fn name_of(object: &Object) -> Option<&[u8]> {
    match object {
        Object::Name(name) => Some(name),
        Object::String(name, _) => Some(name),
        _ => None,
    }
}

/* ---------- tujuan bernama ---------- */

/// Semua tujuan bernama: dari `/Dests` (PDF 1.1) dan pohon nama `/Names /Dests`.
pub(crate) fn named_destinations(doc: &Document) -> HashMap<Vec<u8>, Object> {
    let mut found = HashMap::new();
    let Ok(catalog) = doc.catalog() else {
        return found;
    };
    // Nilai bisa berupa larik, atau kamus dengan larik di `/D`.
    let target = |value: &Object| match resolve(doc, value)? {
        Object::Dictionary(d) => d.get(b"D").ok().cloned(),
        _ => Some(value.clone()),
    };
    if let Some(dests) = dict_at(doc, catalog, b"Dests") {
        for (name, value) in dests.iter() {
            if let Some(t) = target(value) {
                found.insert(name.clone(), t);
            }
        }
    }
    let mut nodes: Vec<Dictionary> = dict_at(doc, catalog, b"Names")
        .and_then(|names| dict_at(doc, &names, b"Dests"))
        .into_iter()
        .collect();
    let mut seen = HashSet::new();
    while let Some(node) = nodes.pop() {
        for kid in array_at(doc, &node, b"Kids").unwrap_or_default() {
            if kid.as_reference().is_ok_and(|id| !seen.insert(id)) {
                continue;
            }
            if let Some(d) = resolve(doc, &kid).and_then(|o| o.as_dict().ok()) {
                nodes.push(d.clone());
            }
        }
        for pair in array_at(doc, &node, b"Names")
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
        {
            if let (Some(name), Some(t)) =
                (resolve(doc, &pair[0]).and_then(name_of), target(&pair[1]))
            {
                found.insert(name.to_vec(), t);
            }
        }
    }
    found
}

/// Ganti `/Dest nama` dan aksi `GoTo /D nama` dengan tujuan langsung.
fn make_explicit(object: &mut Object, names: &HashMap<Vec<u8>, Object>) {
    match object {
        Object::Array(items) => items.iter_mut().for_each(|o| make_explicit(o, names)),
        Object::Stream(stream) => explicit_dict(&mut stream.dict, names),
        Object::Dictionary(dict) => explicit_dict(dict, names),
        _ => {}
    }
}

fn explicit_dict(dict: &mut Dictionary, names: &HashMap<Vec<u8>, Object>) {
    let go_to = dict
        .get(b"S")
        .and_then(Object::as_name)
        .is_ok_and(|s| s == b"GoTo");
    for key in [b"Dest".as_slice(), b"D"] {
        if key == b"D" && !go_to {
            continue;
        }
        let target = dict
            .get(key)
            .ok()
            .and_then(name_of)
            .and_then(|n| names.get(n));
        if let Some(target) = target.cloned() {
            dict.set(key, target);
        }
    }
    for (_, value) in dict.iter_mut() {
        make_explicit(value, names);
    }
}

/* ---------- bookmark ---------- */

#[derive(Default)]
struct Outline {
    /// Bookmark tingkat teratas dari semua berkas, berurutan.
    top: Vec<ObjectId>,
    /// Jumlah bookmark yang terbuka (nilai `/Count` akar).
    count: i64,
}

impl Outline {
    fn collect(&mut self, doc: &Document) {
        let Some(root) = doc
            .catalog()
            .ok()
            .and_then(|c| dict_at(doc, c, b"Outlines"))
        else {
            return;
        };
        let mut next = reference_at(&root, b"First");
        let mut seen = HashSet::new();
        let mut here = 0;
        while let Some(id) = next.filter(|&id| seen.insert(id)) {
            let Ok(item) = doc.get_dictionary(id) else {
                break;
            };
            self.top.push(id);
            here += 1;
            next = reference_at(item, b"Next");
        }
        let open = root.get(b"Count").and_then(Object::as_i64).unwrap_or(0);
        self.count += open.max(here);
    }

    /// Rangkai ulang semua bookmark teratas di bawah satu akar baru.
    fn attach(&self, out: &mut Document) -> Result<Option<ObjectId>> {
        let (Some(&first), Some(&last)) = (self.top.first(), self.top.last()) else {
            return Ok(None);
        };
        let root = out.add_object(dictionary! {
            "Type" => "Outlines", "First" => first, "Last" => last, "Count" => self.count,
        });
        for (i, &id) in self.top.iter().enumerate() {
            let item = out
                .get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .map_err(err)?;
            item.set("Parent", root);
            match i.checked_sub(1) {
                Some(p) => item.set("Prev", self.top[p]),
                None => {
                    item.remove(b"Prev");
                }
            }
            match self.top.get(i + 1) {
                Some(&n) => item.set("Next", n),
                None => {
                    item.remove(b"Next");
                }
            }
        }
        Ok(Some(root))
    }
}

/* ---------- layer ---------- */

#[derive(Default)]
struct Layers {
    all: Vec<Object>,
    off: Vec<Object>,
    order: Vec<Object>,
    radio: Vec<Object>,
    locked: Vec<Object>,
    automatic: Vec<Object>,
}

impl Layers {
    fn collect(&mut self, doc: &Document) {
        let Some(properties) = doc
            .catalog()
            .ok()
            .and_then(|c| dict_at(doc, c, b"OCProperties"))
        else {
            return;
        };
        let all = array_at(doc, &properties, b"OCGs").unwrap_or_default();
        let config = dict_at(doc, &properties, b"D").unwrap_or_default();
        let list = |key: &[u8]| array_at(doc, &config, key).unwrap_or_default();

        // Keluaran memakai BaseState ON, jadi berkas ber-BaseState OFF diterjemahkan.
        let base_off = config
            .get(b"BaseState")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"OFF");
        if base_off {
            let on = list(b"ON");
            self.off
                .extend(all.iter().filter(|o| !on.contains(o)).cloned());
        } else {
            self.off.extend(list(b"OFF"));
        }
        self.order.extend(list(b"Order"));
        self.radio.extend(list(b"RBGroups"));
        self.locked.extend(list(b"Locked"));
        self.automatic.extend(list(b"AS"));
        self.all.extend(all);
    }

    fn properties(self) -> Option<Dictionary> {
        if self.all.is_empty() {
            return None;
        }
        let mut config = dictionary! { "Order" => self.order, "OFF" => self.off };
        for (key, value) in [
            ("RBGroups", self.radio),
            ("Locked", self.locked),
            ("AS", self.automatic),
        ] {
            if !value.is_empty() {
                config.set(key, value);
            }
        }
        Some(dictionary! { "OCGs" => self.all, "D" => config })
    }
}

/* ---------- formulir ---------- */

#[derive(Default)]
struct Form {
    fields: Vec<Object>,
    names: HashSet<Vec<u8>>,
    resources: Dictionary,
    calculation: Vec<Object>,
    extra: Dictionary,
}

impl Form {
    /// Isian bernama sama di dua berkas akan berbagi nilai, jadi yang belakangan diberi akhiran.
    /// Skrip hitung yang menyebut nama lama tidak ikut diubah.
    fn collect(&mut self, doc: &mut Document) -> Result<()> {
        let Some(form) = doc
            .catalog()
            .ok()
            .and_then(|c| dict_at(doc, c, b"AcroForm"))
        else {
            return Ok(());
        };
        let fields = array_at(doc, &form, b"Fields").unwrap_or_default();
        let mut mine = HashSet::new();
        for field in &fields {
            let Ok(id) = field.as_reference() else {
                continue;
            };
            let Ok(dict) = doc.get_dictionary(id) else {
                continue;
            };
            let Some(name) = dict.get(b"T").ok().and_then(name_of).map(<[u8]>::to_vec) else {
                continue;
            };
            if self.names.contains(&name) {
                let new = (2..)
                    .map(|n| suffixed(&name, n))
                    .find(|c| !self.names.contains(c) && !mine.contains(c))
                    .expect("akhiran tak habis");
                let dict = doc
                    .get_object_mut(id)
                    .and_then(Object::as_dict_mut)
                    .map_err(err)?;
                dict.set("T", Object::String(new.clone(), StringFormat::Literal));
                mine.insert(new);
            } else {
                mine.insert(name);
            }
        }
        self.names.extend(mine);
        self.fields.extend(fields);
        self.calculation
            .extend(array_at(doc, &form, b"CO").unwrap_or_default());

        // Sumber daya huruf: gabung per jenis; nama sama memakai yang pertama.
        if let Some(resources) = dict_at(doc, &form, b"DR") {
            for (kind, value) in resources.iter() {
                let Some(entries) = resolve(doc, value).and_then(|o| o.as_dict().ok()) else {
                    if !self.resources.has(kind) {
                        self.resources.set(kind.clone(), value.clone());
                    }
                    continue;
                };
                let mut merged = self
                    .resources
                    .get(kind)
                    .and_then(Object::as_dict)
                    .cloned()
                    .unwrap_or_default();
                for (name, entry) in entries.iter() {
                    if !merged.has(name) {
                        merged.set(name.clone(), entry.clone());
                    }
                }
                self.resources.set(kind.clone(), merged);
            }
        }
        for key in [b"DA".as_slice(), b"Q"] {
            if let Ok(value) = form.get(key)
                && !self.extra.has(key)
            {
                self.extra.set(key, value.clone());
            }
        }
        if form
            .get(b"NeedAppearances")
            .and_then(Object::as_bool)
            .unwrap_or(false)
        {
            self.extra.set("NeedAppearances", true);
        }
        Ok(())
    }

    fn dictionary(self) -> Option<Dictionary> {
        if self.fields.is_empty() {
            return None;
        }
        let mut form = self.extra;
        form.set("Fields", self.fields);
        if !self.resources.is_empty() {
            form.set("DR", self.resources);
        }
        if !self.calculation.is_empty() {
            form.set("CO", self.calculation);
        }
        Some(form)
    }
}

/// `nama` + `_n`, mengikuti pengodean nama (UTF-16BE atau satu byte).
fn suffixed(name: &[u8], n: u32) -> Vec<u8> {
    let suffix = format!("_{n}");
    let mut out = name.to_vec();
    if name.starts_with(&[0xFE, 0xFF]) {
        out.extend(suffix.encode_utf16().flat_map(u16::to_be_bytes));
    } else {
        out.extend(suffix.bytes());
    }
    out
}

/* ---------- gabung ---------- */

/// Gabung halaman beberapa dokumen berurutan.
pub fn merge(documents: Vec<Document>) -> Result<Document> {
    let mut out = Document::with_version("1.7");
    let pages_id = out.new_object_id();
    let mut next = pages_id.0 + 1;
    let mut kids = Vec::new();
    let mut outline = Outline::default();
    let mut layers = Layers::default();
    let mut form = Form::default();

    for mut doc in documents {
        if doc.is_encrypted() {
            return Err("berkas terkunci kata sandi tidak bisa digabung".into());
        }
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

        let names = named_destinations(&doc);
        if !names.is_empty() {
            doc.objects
                .values_mut()
                .for_each(|o| make_explicit(o, &names));
        }
        outline.collect(&doc);
        layers.collect(&doc);
        form.collect(&mut doc)?;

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
    let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => pages_id };
    if let Some(root) = outline.attach(&mut out)? {
        catalog.set("Outlines", root);
    }
    if let Some(properties) = layers.properties() {
        catalog.set("OCProperties", properties);
    }
    if let Some(form) = form.dictionary() {
        catalog.set("AcroForm", form);
    }
    let catalog = out.add_object(catalog);
    out.trailer.set("Root", catalog);
    out.prune_objects();
    out.renumber_objects();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Object {
        Object::string_literal(s)
    }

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

    /// Satu bookmark lewat tujuan bernama ke halaman terakhir, dua layer (satu tersembunyi),
    /// dan satu isian bernama "nama".
    fn rich(pages: usize, base_off: bool) -> Document {
        let mut doc = sample(pages, 300);
        let last = *doc.get_pages().values().last().unwrap();
        let outlines = doc.new_object_id();
        let item = doc.add_object(
            dictionary! { "Title" => text("Bab"), "Parent" => outlines, "Dest" => text("akhir") },
        );
        doc.objects.insert(
            outlines,
            dictionary! { "Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1 }
                .into(),
        );
        let seen = doc.add_object(dictionary! { "Type" => "OCG", "Name" => text("tampil") });
        let hidden = doc.add_object(dictionary! { "Type" => "OCG", "Name" => text("sembunyi") });
        let config = if base_off {
            dictionary! { "BaseState" => "OFF", "ON" => vec![seen.into()] }
        } else {
            dictionary! { "OFF" => vec![hidden.into()] }
        };
        let field =
            doc.add_object(dictionary! { "FT" => "Tx", "T" => text("nama"), "V" => text("isi") });
        let dest: Vec<Object> = vec![last.into(), "Fit".into()];
        let catalog = doc.catalog_mut().unwrap();
        catalog.set("Outlines", outlines);
        catalog.set(
            "Names",
            dictionary! { "Dests" => dictionary! { "Names" => vec![text("akhir"), dest.into()] } },
        );
        catalog.set(
            "OCProperties",
            dictionary! { "OCGs" => vec![seen.into(), hidden.into()], "D" => config },
        );
        catalog.set("AcroForm", dictionary! { "Fields" => vec![field.into()] });
        doc
    }

    fn reload(mut doc: Document) -> Document {
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        Document::load_mem(&bytes).unwrap()
    }

    #[test]
    fn keeps_order_and_inherited_attributes() {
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
        let catalog = merged.catalog().unwrap();
        for key in [b"Outlines".as_slice(), b"OCProperties", b"AcroForm"] {
            assert!(!catalog.has(key), "tidak menambah yang tidak ada");
        }
    }

    #[test]
    fn keeps_bookmarks_layers_and_fields() {
        let merged = reload(merge(vec![rich(2, false), sample(1, 600), rich(3, true)]).unwrap());
        let pages: Vec<ObjectId> = merged.get_pages().into_values().collect();
        let catalog = merged.catalog().unwrap();

        // Dua bookmark berurutan, masing-masing menunjuk halaman akhir berkas asalnya.
        let root = dict_at(&merged, catalog, b"Outlines").unwrap();
        assert_eq!(root.get(b"Count").unwrap().as_i64().unwrap(), 2);
        let first = merged
            .get_dictionary(reference_at(&root, b"First").unwrap())
            .unwrap();
        let second = merged
            .get_dictionary(reference_at(first, b"Next").unwrap())
            .unwrap();
        assert_eq!(reference_at(&root, b"Last"), reference_at(first, b"Next"));
        assert!(!second.has(b"Next") && second.has(b"Prev"));
        for (item, page) in [(first, pages[1]), (second, pages[5])] {
            assert_eq!(
                item.get(b"Dest").unwrap().as_array().unwrap()[0]
                    .as_reference()
                    .unwrap(),
                page
            );
        }

        // Empat layer; yang tersembunyi tetap tersembunyi, termasuk dari BaseState OFF.
        let properties = dict_at(&merged, catalog, b"OCProperties").unwrap();
        assert_eq!(array_at(&merged, &properties, b"OCGs").unwrap().len(), 4);
        let config = dict_at(&merged, &properties, b"D").unwrap();
        let off: Vec<Vec<u8>> = array_at(&merged, &config, b"OFF")
            .unwrap()
            .iter()
            .map(|o| {
                let layer = resolve(&merged, o).unwrap().as_dict().unwrap();
                name_of(layer.get(b"Name").unwrap()).unwrap().to_vec()
            })
            .collect();
        assert_eq!(off, [b"sembunyi".to_vec(), b"sembunyi".to_vec()]);

        // Isian bernama sama dibedakan, nilainya tetap.
        let form = dict_at(&merged, catalog, b"AcroForm").unwrap();
        let names: Vec<Vec<u8>> = array_at(&merged, &form, b"Fields")
            .unwrap()
            .iter()
            .map(|o| {
                let field = resolve(&merged, o).unwrap().as_dict().unwrap();
                assert_eq!(name_of(field.get(b"V").unwrap()).unwrap(), b"isi");
                name_of(field.get(b"T").unwrap()).unwrap().to_vec()
            })
            .collect();
        assert_eq!(names, [b"nama".to_vec(), b"nama_2".to_vec()]);
    }

    #[test]
    fn suffix_follows_utf16() {
        assert_eq!(suffixed(b"a", 2), b"a_2");
        assert_eq!(
            suffixed(&[0xFE, 0xFF, 0, b'a'], 2),
            [0xFE, 0xFF, 0, b'a', 0, b'_', 0, b'2']
        );
    }
}
