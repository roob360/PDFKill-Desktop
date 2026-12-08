//! Alat halaman: putar, hapus, ekstrak, duplikat, gabung, susun ulang, halaman kosong,
//! sisipkan dari PDF, cermin, dan pangkas.
//!
//! Hasilnya selalu berkas baru; dokumen yang terbuka dan berkas aslinya tidak diubah.
//! Hasil `.pkp` membawa takeoff, skala, dan progres yang ikut bergeser (`remap.rs`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Layout, vec2};
use lopdf::{Document, Object, ObjectId, Stream, dictionary};

use crate::dialog::{self, Kind as Button, Size};
use crate::edit::{self, err};
use crate::merge;
use crate::overlay_text::{self, Place};
use crate::project;
use crate::rectify;
use crate::remap::{self, Move, Source};
use crate::theme::tokens;
use crate::viewer::Viewer;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PageOp {
    Rotate,
    Delete,
    Extract,
    Duplicate,
    Merge,
    Reorder,
    Blank,
    InsertPdf,
    MirrorX,
    MirrorY,
    Crop,
    Number,
    Header,
    Watermark,
    Replace,
    Level,
    Slice,
    Rectify,
    Bookmarks,
}

impl PageOp {
    pub const ALL: [(&'static str, PageOp); 19] = [
        ("rotate", PageOp::Rotate),
        ("delete", PageOp::Delete),
        ("extract", PageOp::Extract),
        ("duplicate", PageOp::Duplicate),
        ("merge", PageOp::Merge),
        ("reorder", PageOp::Reorder),
        ("blank", PageOp::Blank),
        ("insert", PageOp::InsertPdf),
        ("mirror_x", PageOp::MirrorX),
        ("mirror_y", PageOp::MirrorY),
        ("crop", PageOp::Crop),
        ("number", PageOp::Number),
        ("header", PageOp::Header),
        ("watermark", PageOp::Watermark),
        ("replace", PageOp::Replace),
        ("level", PageOp::Level),
        ("slice", PageOp::Slice),
        ("rectify", PageOp::Rectify),
        ("bookmarks", PageOp::Bookmarks),
    ];

    pub fn title(self) -> &'static str {
        match self {
            PageOp::Rotate => "Putar halaman",
            PageOp::Delete => "Hapus halaman",
            PageOp::Extract => "Ekstrak halaman",
            PageOp::Duplicate => "Duplikat halaman",
            PageOp::Merge => "Gabung PDF",
            PageOp::Reorder => "Susun ulang halaman",
            PageOp::Blank => "Halaman kosong",
            PageOp::InsertPdf => "Sisipkan dari PDF",
            PageOp::MirrorX => "Cermin kiri-kanan",
            PageOp::MirrorY => "Cermin atas-bawah",
            PageOp::Crop => "Pangkas halaman",
            PageOp::Number => "Nomor halaman",
            PageOp::Header => "Header dan footer",
            PageOp::Watermark => "Watermark",
            PageOp::Replace => "Ganti lembar revisi",
            PageOp::Level => "Ratakan halaman",
            PageOp::Slice => "Potong jadi halaman",
            PageOp::Rectify => "Koreksi perspektif",
            PageOp::Bookmarks => "Bookmark dari lembar",
        }
    }

    fn takes_files(self) -> bool {
        matches!(self, PageOp::Merge | PageOp::InsertPdf | PageOp::Replace)
    }
}

/// Permintaan satu operasi halaman; juga isian dialognya.
pub struct PageForm {
    pub op: PageOp,
    /// Daftar halaman; urutan baru untuk susun ulang; posisi untuk sisipkan.
    pub pages: String,
    pub degrees: i64,
    pub others: Vec<PathBuf>,
    /// Pangkasan kiri, atas, kanan, bawah menurut tampilan, dalam mm.
    pub margins: String,
    /// Header, pola nomor halaman, atau tulisan watermark.
    pub text: String,
    pub footer: String,
    /// Empat sudut koreksi perspektif (titik halaman); ukuran nyata "lebar, tinggi" meter di `text`.
    pub rect: Option<[[f64; 2]; 4]>,
    /// Bookmark yang ditulis: (halaman mulai 0, judul).
    pub bookmarks: Vec<(usize, String)>,
    error: String,
}

impl PageForm {
    pub fn new(op: PageOp) -> Self {
        Self {
            op,
            pages: String::new(),
            degrees: 90,
            others: Vec::new(),
            margins: "10, 10, 10, 10".into(),
            text: match op {
                PageOp::Number => "{n} / {N}".into(),
                _ => String::new(),
            },
            footer: String::new(),
            rect: None,
            bookmarks: Vec::new(),
            error: String::new(),
        }
    }
}

/// Urutan baru: setiap halaman disebut tepat sekali, mis. "3, 1, 4-6, 2".
pub fn parse_order(text: &str, count: usize) -> Result<Vec<u32>, String> {
    let mut order = Vec::new();
    for part in text.split([',', ';']).filter(|p| !p.trim().is_empty()) {
        order.extend(parse_pages(part, count)?);
    }
    let mut sorted = order.clone();
    sorted.sort_unstable();
    if sorted != (1..=count as u32).collect::<Vec<_>>() {
        return Err(format!("Sebut tiap halaman 1 sampai {count} tepat sekali"));
    }
    Ok(order)
}

/// "kiri, atas, kanan, bawah" dalam mm menjadi satuan PDF.
pub fn parse_margins(text: &str) -> Result<[f64; 4], String> {
    let values: Vec<f64> = text
        .split([',', ';'])
        .filter_map(|v| v.trim().parse().ok())
        .filter(|v: &f64| v.is_finite() && *v >= 0.0)
        .collect();
    let four: [f64; 4] = values
        .try_into()
        .map_err(|_| "Isi empat angka mm: kiri, atas, kanan, bawah".to_owned())?;
    if four == [0.0; 4] {
        return Err("Semua pangkasan nol".into());
    }
    Ok(four.map(|mm| mm * 72.0 / 25.4))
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

fn page_ids(doc: &Document) -> Vec<ObjectId> {
    doc.get_pages().values().copied().collect()
}

/// Jadikan `order` satu-satunya susunan halaman, tanpa pohon bertingkat.
fn arrange(doc: &mut Document, order: &[ObjectId]) -> Result<(), String> {
    let root = doc
        .catalog()
        .and_then(|c| c.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(err)?;
    for &id in order {
        // Atribut warisan dipindah ke halaman sebelum induknya berubah.
        let inherited: Vec<(&str, Object)> = ["MediaBox", "CropBox", "Rotate", "Resources"]
            .into_iter()
            .filter_map(|key| Some((key, edit::inherited(doc, id, key.as_bytes())?)))
            .collect();
        let page = doc
            .get_object_mut(id)
            .and_then(Object::as_dict_mut)
            .map_err(err)?;
        for (key, value) in inherited {
            page.set(key, value);
        }
        page.set("Parent", root);
    }
    let pages = doc
        .get_object_mut(root)
        .and_then(Object::as_dict_mut)
        .map_err(err)?;
    let kids: Vec<Object> = order.iter().map(|&id| id.into()).collect();
    pages.set("Count", kids.len() as i64);
    pages.set("Kids", kids);
    pages.remove(b"Parent");
    Ok(())
}

/// Kotak yang tampil (CropBox, kalau tidak MediaBox) dan putaran halaman.
fn view_box(doc: &Document, id: ObjectId) -> Result<([f64; 4], i64), String> {
    let value = edit::inherited(doc, id, b"CropBox")
        .or_else(|| edit::inherited(doc, id, b"MediaBox"))
        .ok_or("Ukuran halaman tidak ditemukan")?;
    let list = doc
        .dereference(&value)
        .map_err(err)?
        .1
        .as_array()
        .map_err(err)?;
    let mut n = [0.0; 4];
    for (slot, entry) in n.iter_mut().zip(list) {
        let entry = doc.dereference(entry).map_err(err)?.1;
        *slot = entry.as_float().map_err(err)? as f64;
    }
    let area = [
        n[0].min(n[2]),
        n[1].min(n[3]),
        n[0].max(n[2]),
        n[1].max(n[3]),
    ];
    let rotate = edit::inherited(doc, id, b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    Ok((area, rotate.rem_euclid(360)))
}

fn real(v: f64) -> Object {
    Object::Real(v as f32)
}

/// Cerminkan isi halaman menurut tampilan. Anotasi dan isian formulir tidak ikut.
fn mirror(doc: &mut Document, number: u32, horizontal: bool) -> Result<(), String> {
    let id = *doc
        .get_pages()
        .get(&number)
        .ok_or_else(|| format!("halaman {number} tidak ada"))?;
    let ([x0, y0, x1, y1], rotate) = view_box(doc, id)?;
    // Pada halaman terputar 90 atau 270, mendatar di layar = tegak di PDF.
    let flip_x = horizontal != (rotate % 180 == 90);
    let matrix = if flip_x {
        format!("q -1 0 0 1 {} 0 cm\n", x0 + x1)
    } else {
        format!("q 1 0 0 -1 0 {} cm\n", y0 + y1)
    };
    let before = doc.add_object(Stream::new(dictionary! {}, matrix.into_bytes()));
    let after = doc.add_object(Stream::new(dictionary! {}, b"\nQ".to_vec()));
    let mut contents: Vec<Object> = vec![before.into()];
    contents.extend(doc.get_page_contents(id).into_iter().map(Object::from));
    contents.push(after.into());
    doc.get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Contents", contents);
    Ok(())
}

/// Putar isi halaman `degrees` searah jarum jam mengelilingi pusat; ukuran halaman tetap.
fn level(doc: &mut Document, number: u32, degrees: f64) -> Result<(), String> {
    let id = *doc
        .get_pages()
        .get(&number)
        .ok_or_else(|| format!("halaman {number} tidak ada"))?;
    let ([x0, y0, x1, y1], _) = view_box(doc, id)?;
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    // Searah jarum jam di layar = sudut negatif di ruang PDF (y ke atas).
    let (s, c) = (-degrees).to_radians().sin_cos();
    let matrix = format!(
        "q {c} {s} {} {c} {} {} cm
",
        -s,
        cx - (cx * c - cy * s),
        cy - (cx * s + cy * c)
    );
    let before = doc.add_object(Stream::new(dictionary! {}, matrix.into_bytes()));
    let after = doc.add_object(Stream::new(
        dictionary! {},
        b"
Q"
        .to_vec(),
    ));
    let mut contents: Vec<Object> = vec![before.into()];
    contents.extend(doc.get_page_contents(id).into_iter().map(Object::from));
    contents.push(after.into());
    doc.get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Contents", contents);
    Ok(())
}

fn parse_size(text: &str) -> Result<(f64, f64), String> {
    let bad = || "Isi lebar dan tinggi nyata dalam meter, mis. 12,5 8".to_owned();
    let parts: Vec<f64> = text
        .split([';', ' ', 'x', 'X'])
        .filter(|p| !p.trim().is_empty())
        .map(|p| p.trim().replace(',', ".").parse::<f64>().ok())
        .collect::<Option<_>>()
        .ok_or_else(bad)?;
    match parts[..] {
        [w, h] if w > 0.0 && h > 0.0 => Ok((w, h)),
        _ => Err(bad()),
    }
}

/// Render halaman, koreksi perspektifnya, dan buat halaman gambar pengganti.
fn rectify_page(
    doc: &mut Document,
    number: u32,
    pts: &[[f64; 2]; 4],
    width_m: f64,
    height_m: f64,
) -> Result<ObjectId, String> {
    let bytes = bytes_of(doc.clone())?;
    let scale_for = |w: f32, h: f32| 1800.0 / w.max(h);
    let (pic, scale) = crate::render::page_to_pic_with(
        std::sync::Arc::new(bytes),
        number as usize - 1,
        scale_for,
    )?;
    let page = (
        pic.w as f64 / f64::from(scale),
        pic.h as f64 / f64::from(scale),
    );
    let plan = rectify::plan(pts, width_m, height_m, page)?;
    let mut out_scale = f64::from(scale);
    let pixels = |s: f64| (plan.out_w * s).ceil() * (plan.out_h * s).ceil();
    while pixels(out_scale) > 16e6 {
        out_scale *= 0.9;
    }
    let (ow, oh) = (
        (plan.out_w * out_scale).ceil() as usize,
        (plan.out_h * out_scale).ceil() as usize,
    );
    let rgb = rectify::warp(
        &pic.data,
        (pic.w, pic.h),
        f64::from(scale),
        &plan.h,
        (ow, oh),
        out_scale,
    )?;
    rectify::image_page(doc, rgb, (ow, oh), (plan.out_w, plan.out_h))
}

fn parse_angle(text: &str) -> Result<f64, String> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|d| d.is_finite() && d.abs() <= 45.0 && *d != 0.0)
        .ok_or_else(|| "Isi sudut antara -45 dan 45 derajat (bukan 0), mis. -1,5".to_owned())
}

/// Pangkas menurut tampilan: `margins` = kiri, atas, kanan, bawah dalam satuan PDF.
fn crop(doc: &mut Document, number: u32, margins: [f64; 4]) -> Result<(), String> {
    let id = *doc
        .get_pages()
        .get(&number)
        .ok_or_else(|| format!("halaman {number} tidak ada"))?;
    let ([x0, y0, x1, y1], rotate) = view_box(doc, id)?;
    let turns = (rotate / 90) as usize;
    // Sisi PDF (kiri, atas, kanan, bawah) yang tampil di sisi layar tertentu.
    let side = |i: usize| margins[(i + turns) % 4];
    let area = [x0 + side(0), y0 + side(3), x1 - side(2), y1 - side(1)];
    if area[2] - area[0] < 36.0 || area[3] - area[1] < 36.0 {
        return Err(format!("Pangkasan terlalu besar untuk halaman {number}"));
    }
    doc.get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("CropBox", area.map(real).to_vec());
    Ok(())
}

/// Jalankan operasi. Hasil: PDF baru dan asal tiap halamannya.
pub fn apply(pdf: &[u8], form: &PageForm) -> Result<(Vec<u8>, Vec<Source>), String> {
    let mut doc = load(pdf)?;
    let count = doc.get_pages().len();
    let kept: Vec<Source> = (0..count).map(Source::kept).collect();
    let mut map = kept.clone();
    let selected = || parse_pages(&form.pages, count);
    match form.op {
        PageOp::Rotate => {
            for n in selected()? {
                edit::rotate(&mut doc, n, form.degrees)?;
                map[n as usize - 1].change = Move::Turn(form.degrees);
            }
        }
        PageOp::Delete => {
            let pages = selected()?;
            edit::delete(&mut doc, &pages)?;
            map.retain(|s| !pages.contains(&(s.old.unwrap_or(0) as u32 + 1)));
        }
        PageOp::Extract => {
            let pages = selected()?;
            let others: Vec<u32> = (1..=count as u32).filter(|n| !pages.contains(n)).collect();
            if !others.is_empty() {
                edit::delete(&mut doc, &others)?;
            }
            map = pages.iter().map(|&n| kept[n as usize - 1]).collect();
        }
        PageOp::Duplicate => {
            // Dari belakang agar nomor yang belum diproses tidak bergeser.
            for n in selected()?.into_iter().rev() {
                duplicate(&mut doc, n)?;
                let copy = Source {
                    copy: true,
                    ..kept[n as usize - 1]
                };
                map.insert(n as usize, copy);
            }
        }
        PageOp::Reorder => {
            let order = parse_order(&form.pages, count)?;
            let ids = page_ids(&doc);
            let ids: Vec<ObjectId> = order.iter().map(|&n| ids[n as usize - 1]).collect();
            arrange(&mut doc, &ids)?;
            map = order.iter().map(|&n| kept[n as usize - 1]).collect();
        }
        PageOp::Blank => {
            let after = selected()?;
            let mut ids = page_ids(&doc);
            for &n in after.iter().rev() {
                let (area, rotate) = view_box(&doc, ids[n as usize - 1])?;
                let blank = doc.add_object(dictionary! {
                    "Type" => "Page",
                    "MediaBox" => area.map(real).to_vec(),
                    "Rotate" => rotate,
                    "Resources" => dictionary! {},
                });
                ids.insert(n as usize, blank);
                map.insert(n as usize, Source::default());
            }
            arrange(&mut doc, &ids)?;
        }
        PageOp::InsertPdf => {
            let after: usize = form
                .pages
                .trim()
                .parse()
                .ok()
                .filter(|&n| n <= count)
                .ok_or_else(|| format!("Isi nomor halaman 0 sampai {count}; 0 = di awal"))?;
            if form.others.is_empty() {
                return Err("Tambahkan minimal satu PDF".into());
            }
            doc = load(&merge_files(pdf, &form.others)?)?;
            let mut ids = page_ids(&doc);
            let added: Vec<ObjectId> = ids.split_off(count);
            map.splice(after..after, added.iter().map(|_| Source::default()));
            ids.splice(after..after, added);
            arrange(&mut doc, &ids)?;
        }
        PageOp::MirrorX | PageOp::MirrorY => {
            let horizontal = form.op == PageOp::MirrorX;
            for n in selected()? {
                mirror(&mut doc, n, horizontal)?;
                map[n as usize - 1].change = if horizontal {
                    Move::MirrorX
                } else {
                    Move::MirrorY
                };
            }
        }
        PageOp::Bookmarks => {
            if form.bookmarks.is_empty() {
                return Err(
                    "Belum ada nomor atau judul lembar. Buka tab Lembar lalu Baca otomatis.".into(),
                );
            }
            crate::outline::write(&mut doc, &form.bookmarks)?;
        }
        PageOp::Rectify => {
            let [number] = selected()?[..] else {
                return Err("Isi satu nomor halaman".into());
            };
            let pts = form
                .rect
                .ok_or("Klik empat sudut dengan alat Koreksi perspektif")?;
            let (w, h) = parse_size(&form.text)?;
            let new = rectify_page(&mut doc, number, &pts, w, h)?;
            let mut ids = page_ids(&doc);
            let at = number as usize - 1;
            edit::retarget(&mut doc, &[(ids[at], Some(new))].into());
            ids[at] = new;
            arrange(&mut doc, &ids)?;
            doc.prune_objects();
            map[at] = Source::default();
        }
        PageOp::Level => {
            let degrees = parse_angle(&form.text)?;
            for n in selected()? {
                level(&mut doc, n, degrees)?;
                map[n as usize - 1].change = Move::Level(degrees);
            }
        }
        PageOp::Slice => {
            let margins = parse_margins(&form.margins)?;
            // Dari belakang agar nomor yang belum diproses tidak bergeser.
            for n in selected()?.into_iter().rev() {
                duplicate(&mut doc, n)?;
                crop(&mut doc, n + 1, margins)?;
                let copy = Source {
                    copy: true,
                    change: Move::Shift(margins[0], margins[1]),
                    ..kept[n as usize - 1]
                };
                map.insert(n as usize, copy);
            }
        }
        PageOp::Crop => {
            let margins = parse_margins(&form.margins)?;
            for n in selected()? {
                crop(&mut doc, n, margins)?;
                map[n as usize - 1].change = Move::Shift(margins[0], margins[1]);
            }
        }
        PageOp::Number | PageOp::Header | PageOp::Watermark => {
            let blank = form.text.trim().is_empty()
                && (form.op != PageOp::Header || form.footer.trim().is_empty());
            if blank {
                return Err("Isi tulisannya dulu".into());
            }
            for n in selected()? {
                let id = page_ids(&doc)[n as usize - 1];
                let (area, rotate) = view_box(&doc, id)?;
                let write = |pattern: &str| overlay_text::fill(pattern.trim(), n, count);
                let lines = match form.op {
                    PageOp::Number => vec![(Place::BottomRight, write(&form.text), 10.0)],
                    PageOp::Header => vec![
                        (Place::TopCenter, write(&form.text), 10.0),
                        (Place::BottomCenter, write(&form.footer), 10.0),
                    ],
                    _ => vec![(Place::Diagonal, write(&form.text), 72.0)],
                };
                overlay_text::stamp(&mut doc, n, area, rotate, &lines)?;
            }
        }
        PageOp::Replace => {
            let number = parse_pages(&form.pages, count)?;
            let &[number] = number.as_slice() else {
                return Err("Isi satu nomor halaman".into());
            };
            let [file] = form.others.as_slice() else {
                return Err("Pilih satu PDF revisi".into());
            };
            doc = load(&merge_files(pdf, std::slice::from_ref(file))?)?;
            let mut ids = page_ids(&doc);
            let added = ids.split_off(count);
            // Nomor yang sama dari berkas revisi; bila lebih pendek, halaman pertamanya.
            let at = number as usize - 1;
            let new = *added
                .get(at)
                .or_else(|| added.first())
                .ok_or("PDF revisi tidak punya halaman")?;
            edit::retarget(&mut doc, &[(ids[at], Some(new))].into());
            ids[at] = new;
            arrange(&mut doc, &ids)?;
            doc.prune_objects();
        }
        PageOp::Merge => {
            let bytes = merge_files(pdf, &form.others)?;
            let total = load(&bytes)?.get_pages().len();
            map.resize(total, Source::default());
            return Ok((bytes, map));
        }
    }
    crate::page_labels::shift(&mut doc, &map);
    Ok((bytes_of(doc)?, map))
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

impl Viewer {
    pub(crate) fn open_page_tool(&mut self, op: PageOp) {
        // Centang di kisi, atau pilihan di thumbnail, dipakai bila ada.
        let grid = self.page_grid.as_ref().map(|g| &g.selected);
        // Di kisi halaman yang tampil tidak kelihatan, jadi jangan ditebak.
        let needs_choice = matches!(
            op,
            PageOp::Extract | PageOp::Duplicate | PageOp::Delete | PageOp::Rotate
        );
        if needs_choice && grid.is_some_and(|g| g.is_empty()) {
            self.toast("Centang halaman dulu".into(), false);
            return;
        }
        let chosen: Vec<String> = grid
            .unwrap_or(&self.sidebar.selected)
            .iter()
            .map(|p| (p + 1).to_string())
            .collect();
        let text = match op {
            PageOp::Reorder | PageOp::Number | PageOp::Header | PageOp::Watermark => {
                format!("1-{}", self.sizes.len())
            }
            _ if !chosen.is_empty() => chosen.join(","),
            _ => (self.page_at(self.center.1) + 1).to_string(),
        };
        self.open_page_tool_with(op, text);
    }

    pub(crate) fn open_page_tool_with(&mut self, op: PageOp, pages: String) {
        if self.project.is_none() || self.sizes.is_empty() {
            return;
        }
        let mut form = PageForm::new(op);
        form.pages = pages;
        self.dialogs.pages = Some(form);
    }

    /// Ganti dokumen yang terbuka dengan `opened` (hasil operasi halaman atau urungkannya),
    /// tanpa berkas baru. Mode, tab, dan panel samping dipertahankan; posisi dipulihkan
    /// lewat catatan posisi terakhir.
    fn replace_document(&mut self, opened: crate::project::Opened) {
        self.remember_position();
        let (tab, other) = (self.tab, self.ribbon.other);
        let (side_tab, side_shown) = (self.sidebar.tab, self.sidebar.shown);
        let history = std::mem::take(&mut self.page_history);
        let grid = self.page_grid.take();
        let text_edit = self.text_edit.take();
        let name = PathBuf::from(&self.name);
        self.open_bytes(opened, &name);
        self.page_history = history;
        self.page_grid = grid;
        self.keep_text_tool(text_edit);
        self.tab = tab;
        self.ribbon.other = other;
        self.sidebar.tab = side_tab;
        self.sidebar.shown = side_shown;
    }

    /// Terapkan operasi halaman langsung ke dokumen yang terbuka. Berkas sumber tidak
    /// disentuh; hasilnya dianggap belum disimpan dan bisa diurungkan (Ctrl+Z).
    pub(crate) fn apply_in_place(&mut self, form: &PageForm) -> Result<(), String> {
        let current = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let (bytes, map) = apply(&current.pdf, form)?;
        let next = current.replaced(
            bytes,
            remap::apply(&current.takeoff.data, &map, &self.sizes)?,
            remap::apply(&current.progress.data, &map, &self.sizes)?,
            remap::apply(&current.markup.data, &map, &self.sizes)?,
            remap::apply(&current.mapping.data, &map, &self.sizes)?,
            remap::apply(&current.sheets, &map, &self.sizes)?,
        );
        self.commit_document(next);
        Ok(())
    }

    /// Ganti isi dokumen dengan `bytes` yang jumlah dan urutan halamannya sama (sisipan,
    /// isian, tanda, lapisan teks). Data per halaman ikut apa adanya; bisa diurungkan.
    pub(crate) fn apply_bytes(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        let current = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let next = current.replaced(
            bytes,
            current.takeoff.data.clone(),
            current.progress.data.clone(),
            current.markup.data.clone(),
            current.mapping.data.clone(),
            current.sheets.clone(),
        );
        self.commit_document(next);
        Ok(())
    }

    /// Pasang `next` sebagai dokumen yang terbuka; yang lama masuk riwayat urungkan.
    pub(crate) fn commit_document(&mut self, next: crate::project::Opened) {
        // Memori: satu salinan PDF per langkah, jadi riwayat dibatasi.
        const KEEP: usize = 5;
        self.remember_position();
        if let Some(old) = self.project.take() {
            self.page_history.push(old);
            if self.page_history.len() > KEEP {
                // Isi saat kisi halaman dibuka tidak dibuang: "Batal" kembali ke sana.
                match &mut self.page_grid {
                    Some(grid) if grid.base == 0 => drop(self.page_history.remove(1)),
                    Some(grid) => {
                        grid.base -= 1;
                        self.page_history.remove(0);
                    }
                    None => drop(self.page_history.remove(0)),
                }
            }
        }
        self.replace_document(next);
    }

    /// Ganti isi satu baris pindaian (hasil OCR) di halaman `page` (mulai 0): kotak `rect`
    /// ditutup warna kertas lalu `text` ditulis warna tinta. Nomor halaman tidak berubah,
    /// jadi takeoff dan sebangsanya ikut apa adanya. Bisa diurungkan.
    pub(crate) fn rewrite_scan_line(
        &mut self,
        page: usize,
        rect: [f64; 4],
        text: &str,
    ) -> Result<(), String> {
        let current = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let bytes = overlay_text::rewrite_scan_line(&current.pdf, page, rect, text)?;
        let next = current.replaced(
            bytes,
            current.takeoff.data.clone(),
            current.progress.data.clone(),
            current.markup.data.clone(),
            current.mapping.data.clone(),
            current.sheets.clone(),
        );
        self.commit_document(next);
        Ok(())
    }

    /// Operasi halaman dari panel samping pada `pages` (mulai 0), langsung dengan urungkan.
    pub(crate) fn pages_now(&mut self, op: PageOp, pages: &[usize], degrees: i64) {
        if pages.is_empty() {
            return;
        }
        let mut form = PageForm::new(op);
        form.pages = pages
            .iter()
            .map(|p| (p + 1).to_string())
            .collect::<Vec<_>>()
            .join(",");
        form.degrees = degrees;
        match self.apply_in_place(&form) {
            Ok(()) => self.toast(format!("{} selesai", op.title()), true),
            Err(error) => self.toast(error, false),
        }
    }

    /// Kembalikan dokumen sebelum operasi halaman terakhir.
    pub(crate) fn restore_pages(&mut self, old: crate::project::Opened) {
        self.replace_document(old);
        self.toast("Diurungkan: operasi halaman".into(), false);
    }

    /// Dialog Bookmark dari lembar: judul dari nomor dan judul di tab Lembar.
    pub(crate) fn open_bookmarks(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let list: Vec<(usize, String)> = (0..self.sizes.len())
            .filter(|&p| project.sheets.get(p).is_some())
            .map(|p| (p, project.sheets.label(p)))
            .collect();
        if list.is_empty() {
            self.toast(
                "Belum ada nomor atau judul lembar; isi di tab Lembar".into(),
                false,
            );
            return;
        }
        self.open_page_tool_with(PageOp::Bookmarks, "1".into());
        if let Some(form) = &mut self.dialogs.pages {
            form.bookmarks = list;
        }
    }

    pub(crate) fn has_page_data(&self) -> bool {
        self.project.as_ref().is_some_and(|p| {
            !p.takeoff.data.measures.is_empty()
                || !p.takeoff.data.scales.is_empty()
                || !p.progress.is_empty()
                || !p.markup.data.items.is_empty()
                || !p.mapping.data.items.is_empty()
        })
    }

    /// Susun hasil dan tulis ke `target` (`.pdf`, atau `.pkp` agar datanya ikut).
    /// Dipakai dialog dan perintah.
    pub(crate) fn write_pages(&mut self, form: &PageForm, target: &Path) -> Result<(), String> {
        let current = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let same =
            |a: &Path| target.exists() && a.canonicalize().ok() == target.canonicalize().ok();
        if same(&current.source_path) || form.others.iter().any(|o| same(o)) {
            return Err("Pilih nama lain; berkas sumber tidak boleh ditimpa".into());
        }
        let (mut bytes, map) = apply(&current.pdf, form)?;
        if project::is_project(target) {
            let takeoff = remap::apply(&current.takeoff.data, &map, &self.sizes)?;
            let progress = remap::apply(&current.progress.data, &map, &self.sizes)?;
            let notes = remap::apply(&current.markup.data, &map, &self.sizes)?;
            let spots = remap::apply(&current.mapping.data, &map, &self.sizes)?;
            let sheets = remap::apply(&current.sheets, &map, &self.sizes)?;
            let name = target.with_extension("pdf");
            let name = name.file_name().unwrap_or_default().to_string_lossy();
            bytes = current.variant(
                bytes,
                takeoff,
                progress,
                notes,
                spots,
                sheets,
                &name,
                map.len(),
            )?;
        }
        std::fs::write(target, bytes)
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka di pembaca PDF): {e}"))
    }

    pub(crate) fn page_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.dialogs.pages.take() else {
            return;
        };
        let count = self.sizes.len();
        let (mut run, mut cancel) = (false, false);
        // Operasi inti halaman jadi satu dialog "Kelola halaman" dengan pilihan operasi.
        const MANAGE: [(PageOp, &str); 7] = [
            (PageOp::Delete, "Hapus"),
            (PageOp::Extract, "Ekstrak"),
            (PageOp::Duplicate, "Duplikat"),
            (PageOp::Reorder, "Susun ulang"),
            (PageOp::Rotate, "Putar"),
            (PageOp::Merge, "Gabung"),
            (PageOp::Crop, "Pangkas"),
        ];
        let managed = MANAGE.iter().any(|(op, _)| *op == form.op);
        let current = (self.page_at(self.center.1) + 1).to_string();
        let title = if managed {
            "Kelola halaman"
        } else {
            form.op.title()
        };
        let response = dialog::show(ctx, "alat-halaman", Size::Medium, title, |ui| {
            if managed {
                let before = form.op;
                for row in MANAGE.chunks(4) {
                    dialog::choices(ui, &mut form.op, row);
                }
                if before != form.op {
                    form.error.clear();
                    form.pages = match form.op {
                        PageOp::Reorder => format!("1-{count}"),
                        _ if before == PageOp::Reorder => current.clone(),
                        _ => form.pages.clone(),
                    };
                }
            }
            dialog::text(
                ui,
                "Diterapkan di dokumen yang terbuka dan bisa diurungkan. Berkas baru ditulis saat Anda menyimpan.",
            );
            if matches!(form.op, PageOp::MirrorX | PageOp::MirrorY) {
                dialog::warning(ui, "Anotasi dan isian formulir tidak ikut dicerminkan.");
            }
            if form.op.takes_files() {
                if form.op == PageOp::Replace {
                    dialog::text(
                        ui,
                        "Takeoff dan progres di lembar itu dipertahankan; periksa posisinya.",
                    );
                    dialog::text(ui, &format!("Lembar yang diganti (1 sampai {count})"));
                    dialog::wide_field(ui, &mut form.pages, "1");
                } else if form.op == PageOp::InsertPdf {
                    dialog::text(ui, &format!("Sisipkan sesudah halaman (0 sampai {count})"));
                    dialog::wide_field(ui, &mut form.pages, "0 = di awal");
                } else {
                    dialog::text(ui, "Dokumen ini, lalu:");
                }
                let mut remove = None;
                for (i, path) in form.others.iter().enumerate() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let row = vec2(ui.available_width(), tokens::CONTROL_MD);
                    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                        if dialog::row_button(ui, "Buang", true).clicked() {
                            remove = Some(i);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(format!("{}. {name}", i + 1)).truncate());
                        });
                    });
                }
                if let Some(i) = remove {
                    form.others.remove(i);
                }
                let width = ui.available_width();
                if dialog::wide_button(ui, Button::Plain, "Tambah PDF…", width).clicked()
                    && let Some(files) = rfd::FileDialog::new()
                        .add_filter("PDF", &["pdf"])
                        .pick_files()
                {
                    form.others.extend(files);
                }
            } else if form.op == PageOp::Bookmarks {
                dialog::text(
                    ui,
                    &format!(
                        "{} bookmark dari tab Lembar akan ditulis; bookmark lama diganti.",
                        form.bookmarks.len()
                    ),
                );
                for (page, title) in form.bookmarks.iter().take(8) {
                    dialog::text(ui, &format!("Hal. {}: {title}", page + 1));
                }
            } else {
                dialog::text(
                    ui,
                    &match form.op {
                        PageOp::Reorder => format!("Urutan baru ({count} halaman), mis. 3, 1, 2"),
                        PageOp::Blank => {
                            format!("Sisipkan sesudah halaman (dokumen punya {count})")
                        }
                        _ => format!("Halaman (dokumen punya {count}), mis. 1-3, 5"),
                    },
                );
                dialog::wide_field(ui, &mut form.pages, "1-3, 5");
                if form.op == PageOp::Rotate {
                    let turns = [(90, "Kanan 90°"), (-90, "Kiri 90°"), (180, "180°")];
                    dialog::choices(ui, &mut form.degrees, &turns);
                }
                match form.op {
                    PageOp::Number => {
                        dialog::text(ui, "Pola: {n} = halaman, {N} = jumlah halaman");
                        dialog::wide_field(ui, &mut form.text, "{n} / {N}");
                    }
                    PageOp::Header => {
                        dialog::text(ui, "Header (atas tengah)");
                        dialog::wide_field(ui, &mut form.text, "mis. Proyek Gedung A");
                        dialog::text(ui, "Footer (bawah tengah)");
                        dialog::wide_field(ui, &mut form.footer, "mis. Halaman {n}");
                    }
                    PageOp::Watermark => {
                        dialog::text(ui, "Tulisan watermark");
                        dialog::wide_field(ui, &mut form.text, "mis. DRAF");
                    }
                    _ => {}
                }
                if form.op == PageOp::Rectify {
                    dialog::text(ui, "Ukuran nyata persegi panjang (meter): lebar tinggi");
                    dialog::wide_field(ui, &mut form.text, "12,5 8");
                    dialog::warning(
                        ui,
                        "Halaman diganti gambar hasil koreksi (teks tidak bisa dipilih); takeoff di halaman itu tidak ikut. Skala baru dihitung dari ukuran yang diisi.",
                    );
                }
                if form.op == PageOp::Level {
                    dialog::text(
                        ui,
                        "Sudut putar searah jarum jam (derajat, negatif = berlawanan)",
                    );
                    dialog::wide_field(ui, &mut form.text, "-1,5");
                    dialog::warning(
                        ui,
                        "Sudut gambar yang terpotong hilang; anotasi tidak ikut.",
                    );
                }
                if matches!(form.op, PageOp::Crop | PageOp::Slice) {
                    dialog::text(
                        ui,
                        if form.op == PageOp::Slice {
                            "Area (mm dari tepi): kiri, atas, kanan, bawah"
                        } else {
                            "Pangkas (mm): kiri, atas, kanan, bawah"
                        },
                    );
                    dialog::wide_field(ui, &mut form.margins, "10, 10, 10, 10");
                }
            }
            dialog::error(ui, &form.error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    run = dialog::button(ui, Button::Primary, "Terapkan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
            run |= !cancel && dialog::enter(ui);
        });
        cancel |= response.should_close();
        if cancel {
            return;
        }
        if run {
            match self.apply_in_place(&form) {
                Ok(()) => {
                    self.toast(format!("{} selesai", form.op.title()), true);
                    return;
                }
                Err(error) => form.error = error,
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
                    .as_float()
                    .unwrap() as i64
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

    fn run(pdf: &[u8], op: PageOp, pages: &str, degrees: i64) -> Result<Vec<u8>, String> {
        let mut form = PageForm::new(op);
        form.pages = pages.into();
        form.degrees = degrees;
        apply(pdf, &form).map(|(bytes, _)| bytes)
    }

    #[test]
    fn bookmarks_and_level_and_slice_work() {
        let source = sample(3);
        let mut form = PageForm::new(PageOp::Bookmarks);
        form.bookmarks = vec![(0, "A-101 Denah".into()), (2, "A-103 Tampak é".into())];
        let (out, _) = apply(&source, &form).unwrap();
        let entries = crate::outline::load(&out).unwrap();
        let titles: Vec<_> = entries.iter().map(|e| (e.title.clone(), e.page)).collect();
        assert_eq!(
            titles,
            [
                ("A-101 Denah".into(), Some(0)),
                ("A-103 Tampak é".into(), Some(2))
            ]
        );
        assert!(apply(&source, &PageForm::new(PageOp::Bookmarks)).is_err());

        let out = run_text(&source, PageOp::Level, "2", "1,5").unwrap();
        assert_eq!(widths(&out), [101, 102, 103]);
        assert!(run_text(&source, PageOp::Level, "2", "abc").is_err());

        let mut form = PageForm::new(PageOp::Slice);
        form.pages = "1".into();
        form.margins = "10, 10, 10, 10".into();
        let (out, map) = apply(&source, &form).unwrap();
        assert_eq!(widths(&out).len(), 4);
        assert!(map[1].copy);
    }

    fn run_text(pdf: &[u8], op: PageOp, pages: &str, text: &str) -> Result<Vec<u8>, String> {
        let mut form = PageForm::new(op);
        form.pages = pages.into();
        form.text = text.into();
        apply(pdf, &form).map(|(bytes, _)| bytes)
    }

    #[test]
    fn extract_delete_duplicate_rotate_merge() {
        let source = sample(4);
        let out = run(&source, PageOp::Extract, "2,4", 0).unwrap();
        assert_eq!(widths(&out), [102, 104]);
        let out = run(&source, PageOp::Delete, "1-2", 0).unwrap();
        assert_eq!(widths(&out), [103, 104]);
        assert!(run(&source, PageOp::Delete, "1-4", 0).is_err());

        let out = run(&source, PageOp::Duplicate, "1,3", 0).unwrap();
        assert_eq!(widths(&out), [101, 101, 102, 103, 103, 104]);
        let doc = Document::load_mem(&out).unwrap();
        let ids: Vec<_> = doc.get_pages().values().copied().collect();
        assert_ne!(ids[0], ids[1]);
        // Salinan membawa catatan tetapi bukan isian formulir.
        assert_eq!(doc.get_page_annotations(ids[1]).unwrap().len(), 1);
        assert_eq!(doc.get_page_annotations(ids[0]).unwrap().len(), 2);

        let out = run(&source, PageOp::Rotate, "2", -90).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let second = doc.get_pages()[&2];
        let turn = doc.get_dictionary(second).unwrap().get(b"Rotate").unwrap();
        assert_eq!(turn.as_i64().unwrap(), 270);

        let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-gabung-b.pdf");
        std::fs::write(&other, sample(2)).unwrap();
        let out = merge_files(&source, std::slice::from_ref(&other)).unwrap();
        assert_eq!(widths(&out), [101, 102, 103, 104, 101, 102]);
        assert!(merge_files(&source, &[]).is_err());

        let mut form = PageForm::new(PageOp::InsertPdf);
        form.pages = "1".into();
        form.others = vec![other];
        let (out, map) = apply(&source, &form).unwrap();
        assert_eq!(widths(&out), [101, 101, 102, 102, 103, 104]);
        assert_eq!(map[1].old, None);
        assert_eq!(map[3].old, Some(1));
    }

    #[test]
    fn reorder_blank_mirror_crop() {
        let source = sample(3);
        let out = run(&source, PageOp::Reorder, "3,1,2", 0).unwrap();
        assert_eq!(widths(&out), [103, 101, 102]);
        assert!(run(&source, PageOp::Reorder, "1,2", 0).is_err());
        assert!(run(&source, PageOp::Reorder, "1,1,2,3", 0).is_err());

        let out = run(&source, PageOp::Blank, "1", 0).unwrap();
        assert_eq!(widths(&out), [101, 101, 102, 103]);

        let out = run(&source, PageOp::MirrorX, "2", 0).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let content = doc.get_page_content(doc.get_pages()[&2]);
        assert!(String::from_utf8_lossy(&content).starts_with("q -1 0 0 1 102 0 cm"));

        let mut form = PageForm::new(PageOp::Crop);
        form.pages = "1".into();
        form.margins = "2, 4, 0, 0".into();
        let (out, map) = apply(&source, &form).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let page = doc.get_dictionary(doc.get_pages()[&1]).unwrap();
        let area = page.get(b"CropBox").unwrap().as_array().unwrap();
        assert!((area[0].as_float().unwrap() - 5.669).abs() < 0.01);
        assert!(matches!(map[0].change, Move::Shift(..)));
        assert!(parse_margins("1,2,3").is_err());
        assert!(parse_margins("0,0,0,0").is_err());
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
            let out = run(&pdf, op, "2,3", 90).unwrap();
            std::fs::write(folder.join(format!("{name}.pdf")), out).unwrap();
        }
    }
}
