//! Daftar isi dari bookmark PDF.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, decode_text_string};

use crate::merge::{dict_at, named_destinations, reference_at, resolve};

/// Batas pengaman untuk bookmark yang melingkar atau rusak.
const MAX_ENTRIES: usize = 20_000;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub depth: usize,
    pub title: String,
    /// Indeks halaman mulai 0; `None` bila tujuannya bukan halaman di berkas ini.
    pub page: Option<usize>,
    pub has_children: bool,
    /// Terbuka sejak awal (nilai `/Count` positif).
    pub open: bool,
}

struct Reader<'a> {
    doc: &'a Document,
    pages: HashMap<ObjectId, usize>,
    names: HashMap<Vec<u8>, Object>,
    seen: HashSet<ObjectId>,
    entries: Vec<Entry>,
}

impl Reader<'_> {
    fn page_of(&self, item: &Dictionary) -> Option<usize> {
        let mut dest = match item.get(b"Dest") {
            Ok(dest) => dest.clone(),
            Err(_) => {
                let action = dict_at(self.doc, item, b"A")?;
                if action.get(b"S").and_then(Object::as_name).ok()? != b"GoTo" {
                    return None;
                }
                action.get(b"D").ok()?.clone()
            }
        };
        if let Object::Name(name) | Object::String(name, _) = &dest {
            dest = self.names.get(name)?.clone();
        }
        let target = resolve(self.doc, &dest)?.as_array().ok()?.first()?;
        self.pages.get(&target.as_reference().ok()?).copied()
    }

    /// Baca satu rantai saudara beserta anak-anaknya.
    fn walk(&mut self, first: Option<ObjectId>, depth: usize) {
        let mut next = first;
        while let Some(id) = next {
            if self.entries.len() >= MAX_ENTRIES || !self.seen.insert(id) {
                return;
            }
            let Ok(item) = self.doc.get_dictionary(id) else {
                return;
            };
            let title = item
                .get(b"Title")
                .ok()
                .and_then(|t| resolve(self.doc, t))
                .and_then(|t| decode_text_string(t).ok())
                .unwrap_or_default();
            let child = reference_at(item, b"First");
            let has_children = child.is_some() && depth + 1 < MAX_DEPTH;
            self.entries.push(Entry {
                depth,
                title: title.replace(['\r', '\n', '\t'], " ").trim().to_owned(),
                page: self.page_of(item),
                has_children,
                open: item.get(b"Count").and_then(Object::as_i64).unwrap_or(0) > 0,
            });
            if has_children {
                self.walk(child, depth + 1);
            }
            next = reference_at(item, b"Next");
        }
    }
}

pub fn read(doc: &Document) -> Vec<Entry> {
    let Some(root) = doc
        .catalog()
        .ok()
        .and_then(|c| dict_at(doc, c, b"Outlines"))
    else {
        return Vec::new();
    };
    let mut reader = Reader {
        doc,
        pages: doc
            .get_pages()
            .into_iter()
            .map(|(number, id)| (id, number as usize - 1))
            .collect(),
        names: named_destinations(doc),
        seen: HashSet::new(),
        entries: Vec::new(),
    };
    reader.walk(reference_at(&root, b"First"), 0);
    reader.entries
}

pub fn load(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    Document::load_mem(bytes)
        .map(|doc| read(&doc))
        .map_err(|e| e.to_string())
}

/// Indeks entri yang tampil. Dengan saringan: yang judulnya cocok. Tanpa saringan:
/// semua yang induknya terbuka (`open[i]`).
pub fn visible(entries: &[Entry], open: &[bool], filter: &str) -> Vec<usize> {
    let filter = filter.trim().to_lowercase();
    if !filter.is_empty() {
        return (0..entries.len())
            .filter(|&i| entries[i].title.to_lowercase().contains(&filter))
            .collect();
    }
    let mut shown = Vec::new();
    // Kedalaman induk tertutup; semua yang lebih dalam disembunyikan.
    let mut closed: Option<usize> = None;
    for (i, entry) in entries.iter().enumerate() {
        if closed.is_some_and(|depth| entry.depth > depth) {
            continue;
        }
        closed = (entry.has_children && !open[i]).then_some(entry.depth);
        shown.push(i);
    }
    shown
}

/// Ganti daftar isi dengan bookmark datar `(halaman mulai 0, judul)`; yang lama dibuang.
pub fn write(doc: &mut Document, entries: &[(usize, String)]) -> Result<(), String> {
    use lopdf::StringFormat;
    let pages: Vec<ObjectId> = doc.get_pages().values().copied().collect();
    let list: Vec<&(usize, String)> = entries
        .iter()
        .filter(|(p, t)| *p < pages.len() && !t.trim().is_empty())
        .collect();
    let root = doc.catalog().map_err(|e| e.to_string())?;
    let had = root.has(b"Outlines");
    if list.is_empty() {
        if had {
            doc.catalog_mut()
                .map_err(|e| e.to_string())?
                .remove(b"Outlines");
        }
        return Ok(());
    }
    let outlines = doc.new_object_id();
    let ids: Vec<ObjectId> = list.iter().map(|_| doc.new_object_id()).collect();
    for (k, (page, title)) in list.iter().enumerate() {
        let mut utf16 = vec![0xFE, 0xFF];
        for unit in title.trim().encode_utf16() {
            utf16.extend(unit.to_be_bytes());
        }
        let mut item = Dictionary::new();
        item.set("Title", Object::String(utf16, StringFormat::Hexadecimal));
        item.set("Parent", outlines);
        item.set("Dest", vec![Object::Reference(pages[*page]), "Fit".into()]);
        if k > 0 {
            item.set("Prev", ids[k - 1]);
        }
        if k + 1 < ids.len() {
            item.set("Next", ids[k + 1]);
        }
        doc.objects.insert(ids[k], item.into());
    }
    let mut top = Dictionary::new();
    top.set("Type", "Outlines");
    top.set("First", ids[0]);
    top.set("Last", ids[ids.len() - 1]);
    top.set("Count", ids.len() as i64);
    doc.objects.insert(outlines, top.into());
    doc.catalog_mut()
        .map_err(|e| e.to_string())?
        .set("Outlines", outlines);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, text_string};

    /// Tiga halaman. "Bab" (tertutup) berisi "Anak" lewat aksi GoTo bernama, lalu "Lampiran".
    fn sample() -> Document {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let kids: Vec<Object> = (0..3)
            .map(|_| {
                let page = dictionary! { "Type" => "Page", "Parent" => pages_id };
                doc.add_object(page).into()
            })
            .collect();
        let third = kids[2].clone();
        let second = kids[1].clone();
        doc.objects.insert(
            pages_id,
            dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => 3 }.into(),
        );
        let root = doc.new_object_id();
        let chapter = doc.new_object_id();
        let appendix = doc.new_object_id();
        let child = doc.add_object(dictionary! {
            "Title" => text_string("Anak é"),
            "A" => dictionary! { "S" => "GoTo", "D" => Object::string_literal("tiga") },
        });
        doc.objects.insert(
            chapter,
            dictionary! {
                "Title" => text_string("Bab"), "First" => child, "Count" => -1,
                "Dest" => vec![second, "Fit".into()], "Next" => appendix,
            }
            .into(),
        );
        // Next menunjuk diri sendiri: harus berhenti.
        doc.objects.insert(
            appendix,
            dictionary! { "Title" => text_string("Lampiran"), "Next" => appendix }.into(),
        );
        doc.objects.insert(
            root,
            dictionary! { "Type" => "Outlines", "First" => chapter }.into(),
        );
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages_id, "Outlines" => root,
            "Dests" => dictionary! { "tiga" => vec![third, "Fit".into()] },
        });
        doc.trailer.set("Root", catalog);
        doc
    }

    #[test]
    fn reads_titles_pages_and_nesting() {
        let entries = read(&sample());
        let summary: Vec<_> = entries
            .iter()
            .map(|e| (e.depth, e.title.as_str(), e.page, e.has_children, e.open))
            .collect();
        assert_eq!(
            summary,
            [
                (0, "Bab", Some(1), true, false),
                (1, "Anak é", Some(2), false, false),
                (0, "Lampiran", None, false, false),
            ]
        );
    }

    #[test]
    fn closed_parents_hide_children_and_filter_finds_them() {
        let entries = read(&sample());
        let mut open: Vec<bool> = entries.iter().map(|e| e.open).collect();
        assert_eq!(visible(&entries, &open, ""), [0, 2]);
        open[0] = true;
        assert_eq!(visible(&entries, &open, ""), [0, 1, 2]);
        open[0] = false;
        assert_eq!(visible(&entries, &open, " ANAK "), [1]);
    }
}
