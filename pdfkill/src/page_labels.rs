//! Label halaman (/PageLabels: "i, ii, 1, 2, A-1"). Label menempel pada posisi, jadi saat
//! halaman dihapus atau disisipkan, awal tiap rentang ikut bergeser; tanpa ini label di
//! pembaca PDF lain jatuh di halaman yang salah.

use lopdf::{Dictionary, Document, Object, dictionary};

use crate::remap::Source;

const MAX_DEPTH: usize = 16;

/// Datar: (halaman awal, kamus rentang) dari pohon bilangan, urut menurut halaman awal.
fn flatten(doc: &Document, node: &Object, out: &mut Vec<(usize, Dictionary)>, depth: usize) {
    let Ok((_, node)) = doc.dereference(node) else {
        return;
    };
    let Ok(dict) = node.as_dict() else {
        return;
    };
    if let Ok(nums) = dict.get(b"Nums").and_then(Object::as_array) {
        for pair in nums.chunks(2) {
            let [at, label] = pair else { continue };
            let at = doc.dereference(at).ok().and_then(|(_, o)| o.as_i64().ok());
            let label = doc
                .dereference(label)
                .ok()
                .and_then(|(_, o)| o.as_dict().ok().cloned());
            if let (Some(at), Some(label)) = (at, label)
                && at >= 0
            {
                out.push((at as usize, label));
            }
        }
    }
    if depth < MAX_DEPTH
        && let Ok(kids) = dict.get(b"Kids").and_then(Object::as_array)
    {
        for kid in kids {
            flatten(doc, kid, out, depth + 1);
        }
    }
}

/// Sesuaikan rentang label dengan susunan baru `map` (halaman hasil -> asal). Hanya bila
/// halaman lama tetap berurutan (hapus, sisip, duplikat, kosong); susun ulang membiarkan label
/// di posisinya, seperti pembaca PDF lain.
pub fn shift(doc: &mut Document, map: &[Source]) {
    let olds: Vec<usize> = map
        .iter()
        .filter(|s| !s.copy)
        .filter_map(|s| s.old)
        .collect();
    if olds.windows(2).any(|w| w[0] >= w[1]) {
        return;
    }
    let Some(root) = doc.trailer.get(b"Root").ok().cloned() else {
        return;
    };
    let Ok((_, catalog)) = doc.dereference(&root) else {
        return;
    };
    let Some(labels) = catalog
        .as_dict()
        .ok()
        .and_then(|c| c.get(b"PageLabels").ok().cloned())
    else {
        return;
    };
    let mut ranges = Vec::new();
    flatten(doc, &labels, &mut ranges, 0);
    ranges.sort_by_key(|(at, _)| *at);
    let mut moved: Vec<(usize, Dictionary)> = Vec::new();
    for (start, dict) in ranges {
        let new = map
            .iter()
            .position(|s| !s.copy && s.old.is_some_and(|o| o >= start));
        let Some(new) = new else { continue };
        // Rentang yang semua halamannya dibuang diganti rentang berikutnya.
        if moved.last().is_some_and(|(at, _)| *at == new) {
            moved.pop();
        }
        moved.push((new, dict));
    }
    let mut nums = Vec::new();
    for (at, dict) in moved {
        nums.push(Object::Integer(at as i64));
        nums.push(Object::Dictionary(dict));
    }
    let tree = dictionary! { "Nums" => nums };
    let Ok(root) = root.as_reference() else {
        return;
    };
    if let Ok(catalog) = doc.get_object_mut(root).and_then(Object::as_dict_mut) {
        catalog.set("PageLabels", Object::Dictionary(tree));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with(nums: Vec<Object>) -> Document {
        let mut doc = Document::with_version("1.5");
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "PageLabels" => dictionary! { "Nums" => nums },
        });
        doc.trailer.set("Root", catalog);
        doc
    }

    fn starts(doc: &Document) -> Vec<usize> {
        let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalog = doc.get_dictionary(root).unwrap();
        let mut out = Vec::new();
        flatten(doc, catalog.get(b"PageLabels").unwrap(), &mut out, 0);
        out.into_iter().map(|(at, _)| at).collect()
    }

    #[test]
    fn deleting_pages_moves_ranges() {
        let style = |s: &str| Object::Dictionary(dictionary! { "S" => Object::Name(s.into()) });
        // Halaman 0-1 romawi, 2- desimal.
        let mut doc = doc_with(vec![0.into(), style("r"), 2.into(), style("D")]);
        // Halaman 0 dihapus: sisa 1, 2, 3, 4.
        let map: Vec<Source> = (1..5).map(Source::kept).collect();
        shift(&mut doc, &map);
        assert_eq!(starts(&doc), vec![0, 1]);
        // Semua halaman romawi dihapus: rentang romawi hilang.
        let mut doc = doc_with(vec![0.into(), style("r"), 2.into(), style("D")]);
        let map: Vec<Source> = (2..5).map(Source::kept).collect();
        shift(&mut doc, &map);
        assert_eq!(starts(&doc), vec![0]);
        // Susun ulang: label tinggal di posisinya.
        let mut doc = doc_with(vec![0.into(), style("r"), 2.into(), style("D")]);
        let map = vec![Source::kept(1), Source::kept(0), Source::kept(2)];
        shift(&mut doc, &map);
        assert_eq!(starts(&doc), vec![0, 2]);
    }
}
