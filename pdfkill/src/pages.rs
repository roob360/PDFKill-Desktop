//! Alat halaman: putar, hapus, ekstrak, duplikat, dan gabung.
//!
//! Hasilnya selalu berkas PDF baru; dokumen yang terbuka dan berkas aslinya tidak diubah.
//! Ini juga menjaga takeoff dan progres, yang terikat pada nomor halaman.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eframe::egui;
use lopdf::{Document, Object, ObjectId};

use crate::edit::{self, err};
use crate::merge;
use crate::report::export_name;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PageOp {
    Rotate,
    Delete,
    Extract,
    Duplicate,
    Merge,
}

impl PageOp {
    pub fn title(self) -> &'static str {
        match self {
            PageOp::Rotate => "Putar halaman",
            PageOp::Delete => "Hapus halaman",
            PageOp::Extract => "Ekstrak halaman",
            PageOp::Duplicate => "Duplikat halaman",
            PageOp::Merge => "Gabung PDF",
        }
    }

    /// Akhiran nama berkas hasil.
    fn suffix(self) -> &'static str {
        match self {
            PageOp::Rotate => "diputar",
            PageOp::Delete => "dikurangi",
            PageOp::Extract => "ekstrak",
            PageOp::Duplicate => "duplikat",
            PageOp::Merge => "gabungan",
        }
    }
}

/// "1-3, 5, 8-" menjadi nomor halaman (mulai 1), urut dan tanpa kembar.
pub fn parse_pages(text: &str, count: usize) -> Result<Vec<u32>, String> {
    let mut found = BTreeSet::new();
    let number = |part: &str| -> Result<usize, String> {
        part.trim()
            .parse()
            .ok()
            .filter(|n| (1..=count).contains(n))
            .ok_or_else(|| format!("Halaman harus 1 sampai {count}"))
    };
    for part in text.split([',', ';']).filter(|p| !p.trim().is_empty()) {
        let (from, to) = match part.split_once('-') {
            Some((from, to)) => {
                let to = if to.trim().is_empty() {
                    count
                } else {
                    number(to)?
                };
                (number(from)?, to)
            }
            None => {
                let one = number(part)?;
                (one, one)
            }
        };
        if from > to {
            return Err(format!("Rentang terbalik: {}", part.trim()));
        }
        found.extend((from..=to).map(|n| n as u32));
    }
    if found.is_empty() {
        return Err("Isi nomor halaman, mis. 1-3, 5".into());
    }
    Ok(found.into_iter().collect())
}

/// Sisipkan salinan halaman `number` tepat sesudahnya.
fn duplicate(doc: &mut Document, number: u32) -> Result<(), String> {
    let id = *doc
        .get_pages()
        .get(&number)
        .ok_or_else(|| format!("halaman {number} tidak ada"))?;
    let mut copy = doc.get_dictionary(id).map_err(err)?.clone();
    let parent = copy
        .get(b"Parent")
        .and_then(Object::as_reference)
        .map_err(err)?;

    // Anotasi disalin sendiri-sendiri. Isian formulir tidak ikut: namanya akan kembar.
    let annotations = copy
        .get(b"Annots")
        .ok()
        .and_then(|a| doc.dereference(a).ok())
        .and_then(|(_, a)| a.as_array().ok().cloned());
    let new_id = doc.new_object_id();
    if let Some(list) = annotations {
        let mut copies = Vec::new();
        for entry in list {
            let Some(mut note) = doc
                .dereference(&entry)
                .ok()
                .and_then(|(_, o)| o.as_dict().ok().cloned())
            else {
                continue;
            };
            if note
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Widget")
            {
                continue;
            }
            note.set("P", new_id);
            note.remove(b"Popup");
            copies.push(Object::Reference(doc.add_object(note)));
        }
        copy.set("Annots", copies);
    }
    doc.objects.insert(new_id, Object::Dictionary(copy));

    // Masukkan ke daftar anak induk; daftarnya bisa langsung atau rujukan.
    let kids = doc
        .get_dictionary(parent)
        .map_err(err)?
        .get(b"Kids")
        .map_err(err)?;
    let (holder, mut list) = match kids {
        Object::Reference(r) => (
            Some(*r),
            doc.get_object(*r)
                .and_then(Object::as_array)
                .map_err(err)?
                .clone(),
        ),
        other => (None, other.as_array().map_err(err)?.clone()),
    };
    let at = list
        .iter()
        .position(|k| k.as_reference().is_ok_and(|r| r == id))
        .ok_or("Susunan halaman PDF tidak dikenali")?;
    list.insert(at + 1, Object::Reference(new_id));
    match holder {
        Some(holder) => {
            doc.objects.insert(holder, Object::Array(list));
        }
        None => {
            doc.get_object_mut(parent)
                .and_then(Object::as_dict_mut)
                .map_err(err)?
                .set("Kids", list);
        }
    }
    // Jumlah halaman di semua leluhur.
    let mut node: Option<ObjectId> = Some(parent);
    let mut seen = BTreeSet::new();
    while let Some(current) = node.filter(|&n| seen.insert(n)) {
        let dict = doc
            .get_object_mut(current)
            .and_then(Object::as_dict_mut)
            .map_err(err)?;
        let count = dict.get(b"Count").and_then(Object::as_i64).unwrap_or(0);
        dict.set("Count", count + 1);
        node = dict.get(b"Parent").and_then(Object::as_reference).ok();
    }
    Ok(())
}

fn load(bytes: &[u8]) -> Result<Document, String> {
    let doc = Document::load_mem(bytes).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diubah".into());
    }
    Ok(doc)
}

fn bytes_of(mut doc: Document) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Terapkan operasi satu dokumen. `degrees` hanya untuk putar.
pub fn apply(pdf: &[u8], op: PageOp, pages: &[u32], degrees: i64) -> Result<Vec<u8>, String> {
    let mut doc = load(pdf)?;
    let count = doc.get_pages().len() as u32;
    match op {
        PageOp::Rotate => {
            for &n in pages {
                edit::rotate(&mut doc, n, degrees)?;
            }
        }
        PageOp::Delete => edit::delete(&mut doc, pages)?,
        PageOp::Extract => {
            let others: Vec<u32> = (1..=count).filter(|n| !pages.contains(n)).collect();
            if !others.is_empty() {
                edit::delete(&mut doc, &others)?;
            }
        }
        PageOp::Duplicate => {
            // Dari belakang agar nomor yang belum diproses tidak bergeser.
            for &n in pages.iter().rev() {
                duplicate(&mut doc, n)?;
            }
        }
        PageOp::Merge => return Err("Gabung memakai merge_files".into()),
    }
    bytes_of(doc)
}

/// Gabungkan dokumen yang terbuka dengan berkas lain, berurutan.
pub fn merge_files(first: &[u8], others: &[PathBuf]) -> Result<Vec<u8>, String> {
    if others.is_empty() {
        return Err("Tambahkan minimal satu PDF".into());
    }
    let mut documents = vec![load(first)?];
    for path in others {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        documents.push(load(&bytes).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    bytes_of(merge::merge(documents)?)
}

/// Isian dialog alat halaman.
pub struct PageForm {
    op: PageOp,
    pages: String,
    degrees: i64,
    others: Vec<PathBuf>,
    open_result: bool,
    error: String,
}

impl Viewer {
    pub(crate) fn open_page_tool(&mut self, op: PageOp) {
        if self.project.is_none() || self.sizes.is_empty() {
            return;
        }
        let page = self.page_at(self.center.1) + 1;
        self.dialogs.pages = Some(PageForm {
            op,
            pages: page.to_string(),
            degrees: 90,
            others: Vec::new(),
            open_result: false,
            error: String::new(),
        });
    }

    /// Susun hasil dan tulis ke `target`. Dipakai dialog dan perintah.
    pub(crate) fn write_pages(
        &mut self,
        op: PageOp,
        pages: &str,
        degrees: i64,
        others: &[PathBuf],
        target: &Path,
    ) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let same =
            |a: &Path| target.exists() && a.canonicalize().ok() == target.canonicalize().ok();
        if same(&project.source_path) || others.iter().any(|o| same(o)) {
            return Err("Pilih nama lain; berkas sumber tidak boleh ditimpa".into());
        }
        let bytes = if op == PageOp::Merge {
            merge_files(&project.pdf, others)?
        } else {
            apply(
                &project.pdf,
                op,
                &parse_pages(pages, self.sizes.len())?,
                degrees,
            )?
        };
        std::fs::write(target, bytes)
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka di pembaca PDF): {e}"))
    }

    pub(crate) fn page_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.dialogs.pages.take() else {
            return;
        };
        let t = palette(ctx);
        let count = self.sizes.len();
        let (mut run, mut cancel) = (false, false);
        let response = egui::Modal::new(egui::Id::unique("alat-halaman")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(egui::RichText::new(form.op.title()).font(theme::strong(tokens::FONT_TITLE)));
            ui.label(
                egui::RichText::new("Hasilnya berkas PDF baru; berkas asli tidak diubah.")
                    .color(color(t.text_2)),
            );
            if self.project.as_ref().is_some_and(|p| {
                !p.takeoff.data.measures.is_empty() || !p.progress.data.items.is_empty()
            }) {
                ui.label(
                    egui::RichText::new("Takeoff dan progres tidak ikut ke berkas hasil.")
                        .color(color(t.warning)),
                );
            }
            ui.add_space(tokens::SPACE_2);
            if form.op == PageOp::Merge {
                ui.label("Dokumen ini, lalu:");
                let mut remove = None;
                for (i, path) in form.others.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        ui.label(format!("{}. {name}", i + 1));
                        if ui.button("Buang").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    form.others.remove(i);
                }
                if ui.button("Tambah PDF…").clicked()
                    && let Some(files) = rfd::FileDialog::new()
                        .add_filter("PDF", &["pdf"])
                        .pick_files()
                {
                    form.others.extend(files);
                }
            } else {
                ui.label(format!("Halaman (dokumen punya {count}), mis. 1-3, 5"));
                ui.add(
                    egui::TextEdit::singleline(&mut form.pages)
                        .hint_text("1-3, 5")
                        .desired_width(f32::INFINITY),
                );
                if form.op == PageOp::Rotate {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut form.degrees, 90, "90° searah jarum jam");
                        ui.radio_value(&mut form.degrees, -90, "90° berlawanan");
                        ui.radio_value(&mut form.degrees, 180, "180°");
                    });
                }
            }
            ui.checkbox(&mut form.open_result, "Buka hasilnya");
            if !form.error.is_empty() {
                ui.label(egui::RichText::new(&form.error).color(color(t.warning)));
            }
            ui.add_space(tokens::SPACE_2);
            ui.horizontal(|ui| {
                run = ui.button("Simpan sebagai…").clicked();
                cancel = ui.button("Batal").clicked();
            });
        });
        cancel |= response.should_close();
        if cancel {
            return;
        }
        if run {
            // Periksa isian sebelum menanyakan tempat simpan.
            let valid = if form.op == PageOp::Merge {
                (!form.others.is_empty())
                    .then_some(())
                    .ok_or_else(|| "Tambahkan minimal satu PDF".to_owned())
            } else {
                parse_pages(&form.pages, count).map(|_| ())
            };
            if let Err(error) = valid {
                form.error = error;
            } else if let Some(target) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .set_file_name(export_name(&self.name, form.op.suffix(), "pdf"))
                .save_file()
            {
                match self.write_pages(form.op, &form.pages, form.degrees, &form.others, &target) {
                    Ok(()) => {
                        self.toast("PDF baru disimpan".into(), false);
                        if form.open_result {
                            self.request_open(target);
                        }
                        return;
                    }
                    Err(error) => form.error = error,
                }
            }
        }
        self.dialogs.pages = Some(form);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    /// Dokumen `n` halaman; lebar tiap halaman 100 + nomornya.
    fn sample(n: usize) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let kids: Vec<Object> = (1..=n)
            .map(|i| {
                let note = doc.add_object(dictionary! { "Subtype" => "Text" });
                let field = doc.add_object(dictionary! { "Subtype" => "Widget" });
                doc.add_object(dictionary! {
                    "Type" => "Page", "Parent" => pages,
                    "MediaBox" => vec![0.into(), 0.into(), (100 + i as i64).into(), 200.into()],
                    "Annots" => vec![note.into(), field.into()],
                })
                .into()
            })
            .collect();
        doc.objects.insert(
            pages,
            dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n as i64 }.into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        bytes_of(doc).unwrap()
    }

    /// Lebar tiap halaman, urut.
    fn widths(bytes: &[u8]) -> Vec<i64> {
        let doc = Document::load_mem(bytes).unwrap();
        doc.get_pages()
            .values()
            .map(|&id| {
                let page = doc.get_dictionary(id).unwrap();
                page.get(b"MediaBox").unwrap().as_array().unwrap()[2]
                    .as_i64()
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn page_ranges() {
        assert_eq!(parse_pages("3, 1-2 ;3", 5).unwrap(), [1, 2, 3]);
        assert_eq!(parse_pages("4-", 6).unwrap(), [4, 5, 6]);
        for bad in ["", "0", "7", "3-1", "a", "1-9", "-2"] {
            assert!(parse_pages(bad, 6).is_err(), "{bad}");
        }
    }

    #[test]
    fn extract_delete_duplicate_rotate_merge() {
        let source = sample(4);
        let out = apply(&source, PageOp::Extract, &[2, 4], 0).unwrap();
        assert_eq!(widths(&out), [102, 104]);
        let out = apply(&source, PageOp::Delete, &[1, 2], 0).unwrap();
        assert_eq!(widths(&out), [103, 104]);
        assert!(apply(&source, PageOp::Delete, &[1, 2, 3, 4], 0).is_err());

        let out = apply(&source, PageOp::Duplicate, &[1, 3], 0).unwrap();
        assert_eq!(widths(&out), [101, 101, 102, 103, 103, 104]);
        let doc = Document::load_mem(&out).unwrap();
        let ids: Vec<_> = doc.get_pages().values().copied().collect();
        assert_ne!(ids[0], ids[1]);
        // Salinan membawa catatan tetapi bukan isian formulir.
        assert_eq!(doc.get_page_annotations(ids[1]).unwrap().len(), 1);
        assert_eq!(doc.get_page_annotations(ids[0]).unwrap().len(), 2);

        let out = apply(&source, PageOp::Rotate, &[2], -90).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let second = doc.get_pages()[&2];
        let turn = doc.get_dictionary(second).unwrap().get(b"Rotate").unwrap();
        assert_eq!(turn.as_i64().unwrap(), 270);

        let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-gabung-b.pdf");
        std::fs::write(&other, sample(2)).unwrap();
        let out = merge_files(&source, &[other]).unwrap();
        assert_eq!(widths(&out), [101, 102, 103, 104, 101, 102]);
        assert!(merge_files(&source, &[]).is_err());
    }

    /// Hasil tiap operasi pada PDF sungguhan, untuk diperiksa pembaca lain.
    #[test]
    #[ignore = "butuh PDFKILL_FOTO_PKP"]
    fn real_file_outputs() {
        let source = std::env::var("PDFKILL_FOTO_PKP").expect("PDFKILL_FOTO_PKP");
        let pdf = crate::pkp::decode(&std::fs::read(source).unwrap())
            .unwrap()
            .pdf;
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-halaman-asli");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("asal.pdf"), &pdf).unwrap();
        for (name, op) in [
            ("rotate", PageOp::Rotate),
            ("delete", PageOp::Delete),
            ("extract", PageOp::Extract),
            ("duplicate", PageOp::Duplicate),
        ] {
            let out = apply(&pdf, op, &[2, 3], 90).unwrap();
            std::fs::write(folder.join(format!("{name}.pdf")), out).unwrap();
        }
    }
}
