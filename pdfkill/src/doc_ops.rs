//! Operasi dokumen murni: kompres, kata sandi, buka sandi, formulir, gambar ke PDF,
//! halaman ke PNG, serta sisipan gambar dan tautan. Hasil selalu byte PDF baru.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use hayro::RenderCache;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::Pixmap;
use lopdf::content::{Content, Operation};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{
    Dictionary, Document, EncryptionState, EncryptionVersion, Object, ObjectId, Permissions,
    Stream, dictionary,
};

use crate::edit::{err, inherited};
use crate::render::{Region, render_region};

fn bytes_of(mut doc: Document) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn load(pdf: &[u8]) -> Result<Document, String> {
    let doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diubah".into());
    }
    Ok(doc)
}

/// Mampatkan aliran yang belum dimampatkan dan buang objek yang tidak dipakai.
pub fn compress(pdf: &[u8]) -> Result<Vec<u8>, String> {
    let mut doc = load(pdf)?;
    doc.prune_objects();
    doc.compress();
    bytes_of(doc)
}

/// Kunci dengan sandi (AES-256). Tanpa sandi ini isi tidak bisa dibuka.
pub fn protect(pdf: &[u8], password: &str) -> Result<Vec<u8>, String> {
    if password.chars().count() < 4 {
        return Err("Sandi minimal 4 karakter".into());
    }
    let mut doc = load(pdf)?;
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| format!("Angka acak tidak tersedia: {e}"))?;
    let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: password,
        user_password: password,
        permissions: Permissions::all(),
    })
    .map_err(err)?;
    doc.encrypt(&state).map_err(err)?;
    bytes_of(doc)
}

/// PDF tanpa sandi dari PDF terkunci.
pub fn unlock(pdf: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let wrong = |_| "Sandi salah atau jenis kuncinya belum didukung".to_owned();
    let doc = Document::load_mem_with_options(pdf, lopdf::LoadOptions::with_password(password))
        .map_err(wrong)?;
    if doc.is_encrypted() {
        return Err("Sandi salah atau jenis kuncinya belum didukung".into());
    }
    bytes_of(doc)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FieldKind {
    Text,
    Check,
    Choice,
    /// Pilihan tunggal; `Field::options` memuat nama keadaan tiap tombol.
    Radio,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub id: ObjectId,
    pub name: String,
    pub kind: FieldKind,
    /// Teks isian; untuk kotak centang "ya" atau kosong.
    pub value: String,
    /// Pilihan radio (nama keadaan "hidup" tiap tombol); kosong untuk jenis lain.
    pub options: Vec<String>,
}

fn text_of(object: &Object) -> String {
    match object {
        Object::Name(name) => String::from_utf8_lossy(name).into_owned(),
        other => lopdf::decode_text_string(other).unwrap_or_default(),
    }
}

fn walk(
    doc: &Document,
    id: ObjectId,
    prefix: &str,
    seen: &mut HashSet<ObjectId>,
    out: &mut Vec<Field>,
) {
    if !seen.insert(id) {
        return;
    }
    let Ok(node) = doc.get_dictionary(id) else {
        return;
    };
    let part = node.get(b"T").map(text_of).unwrap_or_default();
    let name = match (prefix.is_empty(), part.is_empty()) {
        (true, _) => part,
        (false, true) => prefix.to_owned(),
        (false, false) => format!("{prefix}.{part}"),
    };
    let kids: Vec<ObjectId> = node
        .get(b"Kids")
        .ok()
        .and_then(|k| doc.dereference(k).ok())
        .and_then(|(_, k)| k.as_array().ok())
        .map(|list| list.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default();
    // Anak yang bernama adalah isian sendiri; anak tanpa nama hanya tampilannya.
    let named = kids
        .iter()
        .any(|&k| doc.get_dictionary(k).is_ok_and(|d| d.has(b"T")));
    if named {
        for kid in kids {
            walk(doc, kid, &name, seen, out);
        }
        return;
    }
    let Some(kind) = inherited(doc, id, b"FT").and_then(|o| o.as_name().ok().map(<[u8]>::to_vec))
    else {
        return;
    };
    let flags = inherited(doc, id, b"Ff")
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0);
    let kind = match kind.as_slice() {
        b"Tx" => FieldKind::Text,
        // Tombol tekan tidak ditawarkan.
        b"Btn" if flags & (1 << 16) != 0 => return,
        b"Btn" if flags & (1 << 15) != 0 => FieldKind::Radio,
        b"Btn" => FieldKind::Check,
        b"Ch" => FieldKind::Choice,
        _ => return,
    };
    // Hanya-baca tidak ditawarkan.
    if flags & 1 != 0 {
        return;
    }
    let mut value = inherited(doc, id, b"V")
        .map(|v| text_of(&v))
        .unwrap_or_default();
    if kind == FieldKind::Check {
        value = if value.is_empty() || value == "Off" {
            String::new()
        } else {
            "ya".into()
        };
    }
    let mut options = Vec::new();
    if kind == FieldKind::Radio {
        for &kid in &kids {
            if let Some(state) = on_state(doc, kid) {
                let state = String::from_utf8_lossy(&state).into_owned();
                if !options.contains(&state) {
                    options.push(state);
                }
            }
        }
        if value == "Off" {
            value.clear();
        }
    }
    out.push(Field {
        id,
        name,
        kind,
        value,
        options,
    });
}

fn form_dictionary(doc: &Document) -> Option<Dictionary> {
    let value = doc.catalog().ok()?.get(b"AcroForm").ok()?;
    doc.dereference(value).ok()?.1.as_dict().ok().cloned()
}

pub fn fields(pdf: &[u8]) -> Result<Vec<Field>, String> {
    let doc = load(pdf)?;
    let mut out = Vec::new();
    let Some(form) = form_dictionary(&doc) else {
        return Ok(out);
    };
    let list = form
        .get(b"Fields")
        .ok()
        .and_then(|f| doc.dereference(f).ok())
        .and_then(|(_, f)| f.as_array().ok().cloned())
        .unwrap_or_default();
    let mut seen = HashSet::new();
    for entry in list {
        if let Ok(id) = entry.as_reference() {
            walk(&doc, id, "", &mut seen, &mut out);
        }
    }
    Ok(out)
}

/// Nama keadaan "tercentang" sebuah kotak, dari tampilan miliknya.
fn on_state(doc: &Document, widget: ObjectId) -> Option<Vec<u8>> {
    let appearance = doc.get_dictionary(widget).ok()?.get(b"AP").ok()?;
    let appearance = doc.dereference(appearance).ok()?.1.as_dict().ok()?;
    let normal = doc.dereference(appearance.get(b"N").ok()?).ok()?.1;
    let states = normal.as_dict().ok()?;
    states
        .iter()
        .map(|(key, _)| key.clone())
        .find(|key| key != b"Off")
}

/// Tulis isian. Tampilan teks dibuat ulang oleh pembaca PDF (`NeedAppearances`).
pub fn fill(pdf: &[u8], values: &[Field]) -> Result<Vec<u8>, String> {
    let mut doc = load(pdf)?;
    let existing = fields(pdf)?;
    for field in values {
        let Some(old) = existing.iter().find(|f| f.id == field.id) else {
            return Err(format!("Isian {} tidak ada", field.name));
        };
        if old.value == field.value {
            continue;
        }
        let widgets: Vec<ObjectId> = doc
            .get_dictionary(field.id)
            .ok()
            .and_then(|d| d.get(b"Kids").ok())
            .and_then(|k| doc.dereference(k).ok())
            .and_then(|(_, k)| k.as_array().ok())
            .map(|list| list.iter().filter_map(|o| o.as_reference().ok()).collect())
            .unwrap_or_else(|| vec![field.id]);
        match old.kind {
            FieldKind::Check => {
                let on = widgets
                    .iter()
                    .find_map(|&w| on_state(&doc, w))
                    .unwrap_or_else(|| b"Yes".to_vec());
                let state = if field.value.is_empty() {
                    b"Off".to_vec()
                } else {
                    on
                };
                for &widget in &widgets {
                    if let Ok(d) = doc.get_object_mut(widget).and_then(Object::as_dict_mut) {
                        d.set("AS", Object::Name(state.clone()));
                    }
                }
                doc.get_object_mut(field.id)
                    .and_then(Object::as_dict_mut)
                    .map_err(err)?
                    .set("V", Object::Name(state));
            }
            FieldKind::Radio => {
                let chosen = if field.value.is_empty() {
                    b"Off".to_vec()
                } else {
                    field.value.clone().into_bytes()
                };
                for &widget in &widgets {
                    let mine = on_state(&doc, widget).unwrap_or_default();
                    let state = if mine == chosen {
                        chosen.clone()
                    } else {
                        b"Off".to_vec()
                    };
                    if let Ok(d) = doc.get_object_mut(widget).and_then(Object::as_dict_mut) {
                        d.set("AS", Object::Name(state));
                    }
                }
                doc.get_object_mut(field.id)
                    .and_then(Object::as_dict_mut)
                    .map_err(err)?
                    .set("V", Object::Name(chosen));
            }
            FieldKind::Text | FieldKind::Choice => {
                doc.get_object_mut(field.id)
                    .and_then(Object::as_dict_mut)
                    .map_err(err)?
                    .set("V", lopdf::text_string(&field.value));
                // Tampilan lama menunjukkan isi lama.
                for &widget in &widgets {
                    if let Ok(d) = doc.get_object_mut(widget).and_then(Object::as_dict_mut) {
                        d.remove(b"AP");
                    }
                }
            }
        }
    }
    let mut form = form_dictionary(&doc).ok_or("Dokumen tidak punya formulir")?;
    form.set("NeedAppearances", true);
    let root = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(err)?;
    doc.get_object_mut(root)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("AcroForm", form);
    bytes_of(doc)
}

/// Ukuran dan jumlah kanal JPEG dari penanda SOF.
fn jpeg_size(data: &[u8]) -> Option<(u32, u32, u8)> {
    let mut at = 2;
    while at + 9 < data.len() {
        if data[at] != 0xFF {
            return None;
        }
        let marker = data[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let length = u16::from_be_bytes([data[at + 2], data[at + 3]]) as usize;
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            let height = u16::from_be_bytes([data[at + 5], data[at + 6]]);
            let width = u16::from_be_bytes([data[at + 7], data[at + 8]]);
            return Some((width.into(), height.into(), data[at + 9]));
        }
        at += 2 + length;
    }
    None
}

/// Objek gambar PDF dari berkas JPEG atau PNG. Mengembalikan (id, lebar, tinggi) piksel.
/// Lebar dan tinggi gambar PNG atau JPEG.
pub fn image_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.starts_with(&[0xFF, 0xD8]) {
        return jpeg_size(data).map(|(w, h, _)| (w, h));
    }
    let image = Pixmap::from_png(std::io::Cursor::new(data)).ok()?;
    Some((u32::from(image.width()), u32::from(image.height())))
}

fn image_object(doc: &mut Document, data: &[u8]) -> Result<(ObjectId, u32, u32), String> {
    let base = |width: u32, height: u32, space: &str| {
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => width as i64, "Height" => height as i64,
            "ColorSpace" => space, "BitsPerComponent" => 8,
        }
    };
    if data.starts_with(&[0xFF, 0xD8]) {
        let (w, h, channels) = jpeg_size(data).ok_or("JPEG tidak terbaca")?;
        let space = match channels {
            1 => "DeviceGray",
            3 => "DeviceRGB",
            _ => return Err("JPEG CMYK belum didukung".into()),
        };
        let mut dict = base(w, h, space);
        dict.set("Filter", "DCTDecode");
        let stream = Stream::new(dict, data.to_vec()).with_compression(false);
        return Ok((doc.add_object(stream), w, h));
    }
    if data.starts_with(b"\x89PNG") {
        let image = Pixmap::from_png(std::io::Cursor::new(data))
            .map_err(|e| format!("PNG tidak terbaca: {e}"))?;
        let (w, h) = (u32::from(image.width()), u32::from(image.height()));
        // Piksel sudah dikalikan alfa; bagian tembus pandang diisi putih.
        let rgb: Vec<u8> = image
            .data_as_u8_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let white = 255 - p[3];
                [
                    p[0].saturating_add(white),
                    p[1].saturating_add(white),
                    p[2].saturating_add(white),
                ]
            })
            .collect();
        let mut stream = Stream::new(base(w, h, "DeviceRGB"), rgb);
        stream.compress().map_err(err)?;
        return Ok((doc.add_object(stream), w, h));
    }
    Err("Hanya JPEG dan PNG yang didukung".into())
}

/// Satu halaman per gambar, seukuran gambar pada 96 titik per inci.
pub fn images_to_pdf(images: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    if images.is_empty() {
        return Err("Pilih minimal satu gambar".into());
    }
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for data in images {
        let (image, w, h) = image_object(&mut doc, data)?;
        let (w, h) = (w as f32 * 0.75, h as f32 * 0.75);
        let content = format!("q {w} 0 0 {h} 0 0 cm /Gb Do Q");
        let content = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(w), Object::Real(h)],
            "Resources" => dictionary! { "XObject" => dictionary! { "Gb" => image } },
        });
        kids.push(page.into());
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    bytes_of(doc)
}

/// Dari kotak layar (asal kiri atas, satuan PDF) ke kotak ruang halaman.
fn page_rect(
    pdf: &Arc<Vec<u8>>,
    page: usize,
    rect: [f64; 4],
) -> Result<([f64; 6], [f64; 4]), String> {
    use hayro::hayro_interpret::util::TransformExt;
    let view = Pdf::new(pdf.clone()).map_err(|e| format!("{e:?}"))?;
    let page = view.pages().get(page).ok_or("Halaman tidak ada")?;
    let back = page.initial_transform(true).to_kurbo().inverse();
    let [a, b, c, d, e, f] = back.as_coeffs();
    let at = |x: f64, y: f64| [a * x + c * y + e, b * x + d * y + f];
    let [p, q] = [at(rect[0], rect[1]), at(rect[2], rect[3])];
    Ok((
        [a, b, c, d, e, f],
        [
            p[0].min(q[0]),
            p[1].min(q[1]),
            p[0].max(q[0]),
            p[1].max(q[1]),
        ],
    ))
}

fn push_annotation(doc: &mut Document, page: ObjectId, note: Dictionary) -> Result<(), String> {
    let note = doc.add_object(note);
    let mut list = match doc.get_dictionary(page).map_err(err)?.get(b"Annots") {
        Ok(value) => doc
            .dereference(value)
            .and_then(|(_, v)| v.as_array())
            .map_err(err)?
            .clone(),
        Err(_) => Vec::new(),
    };
    list.push(note.into());
    doc.get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Annots", list);
    Ok(())
}

fn page_id(doc: &Document, page: usize) -> Result<ObjectId, String> {
    doc.get_pages()
        .get(&(page as u32 + 1))
        .copied()
        .ok_or_else(|| "Halaman tidak ada".into())
}

/// Tautan web di kotak `rect` (koordinat layar) halaman `page` (mulai 0).
pub fn add_link(
    pdf: &Arc<Vec<u8>>,
    page: usize,
    rect: [f64; 4],
    url: &str,
) -> Result<Vec<u8>, String> {
    let url = url.trim();
    // Skema lain (file:, javascript:) bisa menjalankan hal di komputer pembaca.
    let safe = ["http://", "https://", "mailto:"]
        .iter()
        .any(|s| url.len() > s.len() && url.to_ascii_lowercase().starts_with(s));
    if !safe || url.chars().any(char::is_whitespace) {
        return Err("Tautan harus diawali http://, https://, atau mailto:".into());
    }
    let (_, area) = page_rect(pdf, page, rect)?;
    let mut doc = load(pdf)?;
    let id = page_id(&doc, page)?;
    let note = dictionary! {
        "Type" => "Annot", "Subtype" => "Link",
        "Rect" => area.iter().map(|&v| Object::Real(v as f32)).collect::<Vec<_>>(),
        "Border" => vec![0.into(), 0.into(), 0.into()],
        "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal(url) },
    };
    push_annotation(&mut doc, id, note)?;
    bytes_of(doc)
}

/// Gambar (JPEG atau PNG) mengisi lebar `rect` dengan perbandingan aslinya.
pub fn add_image(
    pdf: &Arc<Vec<u8>>,
    page: usize,
    rect: [f64; 4],
    data: &[u8],
) -> Result<Vec<u8>, String> {
    let (back, _) = page_rect(pdf, page, rect)?;
    let mut doc = load(pdf)?;
    let id = page_id(&doc, page)?;
    let (image, w, h) = image_object(&mut doc, data)?;
    let width = rect[2] - rect[0];
    let height = width * f64::from(h) / f64::from(w.max(1));
    let [a, b, c, d, e, f] = back;
    let owned = |doc: &Document, value: Option<Object>| -> Dictionary {
        value
            .and_then(|v| {
                doc.dereference(&v)
                    .ok()
                    .and_then(|(_, o)| o.as_dict().ok().cloned())
            })
            .unwrap_or_default()
    };
    let mut resources = owned(&doc, inherited(&doc, id, b"Resources"));
    let mut objects = owned(&doc, resources.get(b"XObject").ok().cloned());
    // Nama harus belum terpakai: nama yang sama membuat gambar lama tampil sebagai yang baru.
    let name = (0..)
        .map(|n| format!("PKGb{n}"))
        .find(|n| !objects.has(n.as_bytes()))
        .unwrap_or_default();
    // Satuan gambar (0..1, y ke atas) menjadi kotak layar (y ke bawah), lalu ke halaman.
    let content = format!(
        "Q\nq {a:.6} {b:.6} {c:.6} {d:.6} {e:.4} {f:.4} cm q {width:.3} 0 0 {:.3} {:.3} {:.3} cm /{name} Do Q Q\n",
        -height,
        rect[0],
        rect[1] + height,
    );
    let open = doc.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
    let ours = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
    let mut contents: Vec<Object> = vec![open.into()];
    contents.extend(doc.get_page_contents(id).into_iter().map(Object::from));
    contents.push(ours.into());

    objects.set(name, image);
    resources.set("XObject", objects);
    let page = doc
        .get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?;
    page.set("Contents", contents);
    page.set("Resources", resources);
    bytes_of(doc)
}

type Matrix = [f64; 6];

/// `a` lalu `b` (urutan vektor baris seperti operator `cm`).
fn then(a: Matrix, b: Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn inverse(m: Matrix) -> Option<Matrix> {
    let det = m[0] * m[3] - m[1] * m[2];
    (det.abs() > 1e-9).then(|| {
        [
            m[3] / det,
            -m[1] / det,
            -m[2] / det,
            m[0] / det,
            (m[2] * m[5] - m[3] * m[4]) / det,
            (m[1] * m[4] - m[0] * m[5]) / det,
        ]
    })
}

/// Kotak pembungkus `rect` sesudah dikenai `m`.
fn bounds_of(m: Matrix, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]]
        .map(|[x, y]| [x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]]);
    corners
        .iter()
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, c| {
            [
                b[0].min(c[0]),
                b[1].min(c[1]),
                b[2].max(c[0]),
                b[3].max(c[1]),
            ]
        })
}

/// Pindah atau ubah ukuran (`to`), atau hapus (`to` kosong), gambar yang tampil di kotak `at`
/// (satuan layar halaman). Gambarnya tetap di urutan tumpukan semula, dengan putaran dan mutu
/// aslinya. Yang dihapus hanya tidak digambar lagi: datanya masih ada di berkas (bukan redaksi).
pub fn edit_image(
    pdf: &Arc<Vec<u8>>,
    page: usize,
    at: [f64; 4],
    to: Option<[f64; 4]>,
) -> Result<Vec<u8>, String> {
    let (back, _) = page_rect(pdf, page, at)?;
    let mut doc = load(pdf)?;
    let id = page_id(&doc, page)?;
    let resolve = |value: &Object| doc.dereference(value).ok().map(|(_, o)| o.clone());
    let images = inherited(&doc, id, b"Resources")
        .and_then(|r| resolve(&r))
        .and_then(|r| r.as_dict().ok()?.get(b"XObject").ok().cloned())
        .and_then(|x| resolve(&x))
        .and_then(|x| x.as_dict().ok().cloned())
        .unwrap_or_default();
    let is_image = |name: &[u8]| {
        images
            .get(name)
            .ok()
            .and_then(resolve)
            .and_then(|o| {
                let kind = o.as_stream().ok()?.dict.get(b"Subtype").ok()?;
                Some(kind.as_name().ok()? == b"Image")
            })
            .unwrap_or(false)
    };
    let mut content = Content::decode(&doc.get_page_content(id)).map_err(err)?;
    // shortcut: gambar sisipan dalam aliran (BI) dan di dalam Form belum ditangani.
    if content.operations.iter().any(|o| o.operator == "BI") {
        return Err("Halaman ini memuat gambar yang belum bisa diubah".into());
    }
    let target = bounds_of(back, at);
    let (mut matrix, mut saved): (Matrix, Vec<Matrix>) = ([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], vec![]);
    let mut found = None;
    for (index, op) in content.operations.iter().enumerate() {
        match op.operator.as_str() {
            "q" => saved.push(matrix),
            "Q" => matrix = saved.pop().unwrap_or(matrix),
            "cm" => {
                let n: Vec<f64> = op
                    .operands
                    .iter()
                    .filter_map(|o| o.as_float().ok().map(f64::from))
                    .collect();
                if let Ok(m) = Matrix::try_from(n) {
                    matrix = then(m, matrix);
                }
            }
            "Do" => {
                let name = op.operands.first().and_then(|o| o.as_name().ok());
                let drawn = bounds_of(matrix, [0.0, 0.0, 1.0, 1.0]);
                // Yang terakhir digambar adalah yang paling atas.
                if name.is_some_and(is_image)
                    && drawn.iter().zip(target).all(|(a, b)| (a - b).abs() < 1.5)
                {
                    found = Some((index, matrix, drawn));
                }
            }
            _ => {}
        }
    }
    let (index, matrix, old) =
        found.ok_or("Gambar ini bagian dari bentuk lain; tidak bisa diubah")?;
    match to {
        None => {
            content.operations.remove(index);
        }
        Some(to) => {
            let new = bounds_of(back, to);
            let (sx, sy) = (
                (new[2] - new[0]) / (old[2] - old[0]),
                (new[3] - new[1]) / (old[3] - old[1]),
            );
            let moved = [sx, 0.0, 0.0, sy, new[0] - old[0] * sx, new[1] - old[1] * sy];
            let undo = inverse(matrix).ok_or("Gambar ini tidak bisa diubah")?;
            let local = then(then(matrix, moved), undo);
            let draw = content.operations[index].clone();
            let numbers = local.iter().map(|&n| Object::Real(n as f32)).collect();
            content.operations.splice(
                index..=index,
                [
                    Operation::new("q", vec![]),
                    Operation::new("cm", numbers),
                    draw,
                    Operation::new("Q", vec![]),
                ],
            );
        }
    }
    let bytes = content.encode().map_err(err)?;
    let stream = doc.add_object(Stream::new(Dictionary::new(), bytes));
    doc.get_object_mut(id)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Contents", stream);
    bytes_of(doc)
}

/// Ratakan: tampilan (AP) anotasi dan isian formulir dilukis ke isi halaman lalu anotasinya
/// dibuang, jadi tak bisa diubah lagi dan tampil sama di semua pembaca. Tautan tetap.
/// Hasil: PDF baru dan jumlah anotasi yang diratakan.
pub fn flatten(pdf: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let mut doc = load(pdf)?;
    let pages: Vec<ObjectId> = doc.get_pages().values().copied().collect();
    let mut total = 0;
    for page in pages {
        let list = match doc.get_object(page).and_then(Object::as_dict) {
            Ok(d) => d.get(b"Annots").ok().cloned(),
            Err(_) => None,
        };
        let Some(list) = list.and_then(|o| doc.dereference(&o).ok().map(|(_, o)| o.clone())) else {
            continue;
        };
        let Ok(entries) = list.as_array() else {
            continue;
        };
        let mut keep: Vec<Object> = Vec::new();
        let mut draw = String::new();
        let mut names: Vec<(String, ObjectId)> = Vec::new();
        for entry in entries {
            let baked = flatten_one(&doc, entry, names.len());
            match baked {
                Some((cm, form)) => {
                    let name = format!("PKFl{}", total + names.len());
                    draw.push_str(&format!(
                        "q {cm} cm /{name} Do Q
"
                    ));
                    names.push((name, form));
                }
                None => keep.push(entry.clone()),
            }
        }
        if names.is_empty() {
            continue;
        }
        total += names.len();
        let open = doc.add_object(Stream::new(
            Dictionary::new(),
            b"q
"
            .to_vec(),
        ));
        let ours = doc.add_object(Stream::new(
            Dictionary::new(),
            format!(
                "Q
{draw}"
            )
            .into_bytes(),
        ));
        let mut contents: Vec<Object> = vec![open.into()];
        contents.extend(doc.get_page_contents(page).into_iter().map(Object::from));
        contents.push(ours.into());
        let owned = |doc: &Document, value: Option<Object>| -> Dictionary {
            value
                .and_then(|v| {
                    doc.dereference(&v)
                        .ok()
                        .and_then(|(_, o)| o.as_dict().ok().cloned())
                })
                .unwrap_or_default()
        };
        let mut resources = owned(&doc, inherited(&doc, page, b"Resources"));
        let mut objects = owned(&doc, resources.get(b"XObject").ok().cloned());
        for (name, form) in &names {
            objects.set(name.as_bytes().to_vec(), *form);
        }
        resources.set("XObject", objects);
        let dict = doc
            .get_object_mut(page)
            .and_then(Object::as_dict_mut)
            .map_err(err)?;
        dict.set("Contents", contents);
        dict.set("Resources", resources);
        if keep.is_empty() {
            dict.remove(b"Annots");
        } else {
            dict.set("Annots", keep);
        }
    }
    if total == 0 {
        return Err("Tidak ada anotasi atau isian yang bisa diratakan".into());
    }
    // Isian sudah menjadi gambar: formulirnya dibuang agar tidak ada isian hantu.
    let form = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok().cloned());
    if form.is_some()
        && let Ok(root) = doc.catalog_mut()
    {
        root.remove(b"AcroForm");
    }
    Ok((bytes_of(doc)?, total))
}

/// Matriks `cm` dan objek tampilan satu anotasi, bila bisa diratakan.
fn flatten_one(doc: &Document, entry: &Object, _n: usize) -> Option<(String, ObjectId)> {
    let (_, annot) = doc.dereference(entry).ok()?;
    let annot = annot.as_dict().ok()?;
    let subtype = annot.get(b"Subtype").ok()?.as_name().ok()?;
    if matches!(subtype, b"Link" | b"Popup") {
        return None;
    }
    let flags = annot
        .get(b"F")
        .ok()
        .and_then(|f| f.as_i64().ok())
        .unwrap_or(0);
    if flags & (2 | 32) != 0 {
        return None; // tersembunyi atau tidak tampil
    }
    let numbers = |o: &Object| -> Option<Vec<f64>> {
        let (_, o) = doc.dereference(o).ok()?;
        o.as_array()
            .ok()?
            .iter()
            .map(|v| v.as_float().ok().map(f64::from))
            .collect()
    };
    let rect = numbers(annot.get(b"Rect").ok()?)?;
    let normal = doc
        .dereference(annot.get(b"AP").ok()?)
        .ok()?
        .1
        .as_dict()
        .ok()?
        .get(b"N")
        .ok()?
        .clone();
    let form_id = match &normal {
        Object::Reference(id) => match doc.get_object(*id).ok()? {
            Object::Stream(_) => *id,
            Object::Dictionary(states) => {
                let state = annot.get(b"AS").ok()?.as_name().ok()?;
                states.get(state).ok()?.as_reference().ok()?
            }
            _ => return None,
        },
        Object::Dictionary(states) => {
            let state = annot.get(b"AS").ok()?.as_name().ok()?;
            states.get(state).ok()?.as_reference().ok()?
        }
        _ => return None,
    };
    let Object::Stream(form) = doc.get_object(form_id).ok()? else {
        return None;
    };
    let bbox = numbers(form.dict.get(b"BBox").ok()?)?;
    let m = form
        .dict
        .get(b"Matrix")
        .ok()
        .and_then(numbers)
        .filter(|m| m.len() == 6)
        .unwrap_or_else(|| vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    if rect.len() < 4 || bbox.len() < 4 {
        return None;
    }
    // Kotak BBox setelah Matrix, lalu dipetakan ke Rect anotasi (PDF 32000 12.5.5).
    let corners = [
        (bbox[0], bbox[1]),
        (bbox[2], bbox[1]),
        (bbox[2], bbox[3]),
        (bbox[0], bbox[3]),
    ]
    .map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let (bx0, bx1) = corners
        .iter()
        .fold((f64::MAX, f64::MIN), |a, c| (a.0.min(c.0), a.1.max(c.0)));
    let (by0, by1) = corners
        .iter()
        .fold((f64::MAX, f64::MIN), |a, c| (a.0.min(c.1), a.1.max(c.1)));
    let (rx0, rx1) = (rect[0].min(rect[2]), rect[0].max(rect[2]));
    let (ry0, ry1) = (rect[1].min(rect[3]), rect[1].max(rect[3]));
    if bx1 - bx0 <= 0.0 || by1 - by0 <= 0.0 {
        return None;
    }
    let (sx, sy) = ((rx1 - rx0) / (bx1 - bx0), (ry1 - ry0) / (by1 - by0));
    let (tx, ty) = (rx0 - bx0 * sx, ry0 - by0 * sy);
    Some((format!("{sx:.6} 0 0 {sy:.6} {tx:.4} {ty:.4}"), form_id))
}

/// Satu halaman sebagai PNG pada `dpi`, sisi terpanjang dibatasi 6000 piksel.
pub fn page_png(pdf: &Pdf, page: usize, dpi: f32) -> Result<Vec<u8>, String> {
    let page = pdf.pages().get(page).ok_or("Halaman tidak ada")?;
    let (w, h) = page.render_dimensions();
    let scale = (dpi / 72.0).min(6000.0 / w.max(h).max(1.0));
    let region = Region {
        x: 0,
        y: 0,
        w: (w * scale).floor().max(1.0) as u16,
        h: (h * scale).floor().max(1.0) as u16,
    };
    let cache = RenderCache::new();
    let image = render_region(page, &cache, &InterpreterSettings::default(), scale, region)?;
    image.into_png().map_err(|e| e.to_string())
}

/// PNG menjadi JPG (kualitas bawaan, tanpa alfa: bening jadi hitam, jadi hanya untuk halaman).
pub fn png_to_jpg(png: &[u8]) -> Result<Vec<u8>, String> {
    let rgb = image::load_from_memory(png)
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(rgb)
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Satu halaman sebagai PNG atau JPG pada `dpi`.
pub fn page_image(pdf: &Pdf, page: usize, dpi: f32, jpg: bool) -> Result<Vec<u8>, String> {
    let png = page_png(pdf, page, dpi)?;
    if jpg { png_to_jpg(&png) } else { Ok(png) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Arc<Vec<u8>> {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let field = doc.new_object_id();
        let check = doc.new_object_id();
        let content = doc.add_object(Stream::new(Dictionary::new(), b"0 0 10 10 re f".to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            "Annots" => vec![field.into(), check.into()],
        });
        doc.objects.insert(
            field,
            dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx",
                "T" => Object::string_literal("nama"),
                "Rect" => vec![10.into(), 10.into(), 90.into(), 30.into()],
            }
            .into(),
        );
        doc.objects.insert(
            check,
            dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn",
                "T" => Object::string_literal("setuju"),
                "Rect" => vec![10.into(), 40.into(), 30.into(), 60.into()],
            }
            .into(),
        );
        doc.objects.insert(
            pages,
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
        );
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages,
            "AcroForm" => dictionary! { "Fields" => vec![field.into(), check.into()] },
        });
        doc.trailer.set("Root", catalog);
        Arc::new(bytes_of(doc).unwrap())
    }

    #[test]
    fn radio_group_lists_options_and_selects_one() {
        let mut doc = Document::with_version("1.5");
        let state = |name: &str| {
            dictionary! { "N" => dictionary! { name => Object::Null, "Off" => Object::Null } }
        };
        let group = doc.new_object_id();
        let a = doc.add_object(dictionary! { "Subtype" => "Widget", "Parent" => group, "AP" => state("Ya"), "AS" => "Off" });
        let b = doc.add_object(dictionary! { "Subtype" => "Widget", "Parent" => group, "AP" => state("Tidak"), "AS" => "Off" });
        doc.objects.insert(
            group,
            dictionary! {
                "FT" => "Btn", "Ff" => 1 << 15, "T" => Object::string_literal("setuju"),
                "Kids" => vec![a.into(), b.into()],
            }
            .into(),
        );
        let pages = doc.add_object(
            dictionary! { "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0 },
        );
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages,
            "AcroForm" => dictionary! { "Fields" => vec![group.into()] },
        });
        doc.trailer.set("Root", catalog);
        let bytes = bytes_of(doc).unwrap();
        let mut found = fields(&bytes).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, FieldKind::Radio);
        assert_eq!(found[0].options.len(), 2);
        found[0].value = "Tidak".into();
        let out = fill(&bytes, &found).unwrap();
        assert_eq!(fields(&out).unwrap()[0].value, "Tidak");
        let doc = Document::load_mem(&out).unwrap();
        let state_of = |id| {
            doc.get_dictionary(id)
                .unwrap()
                .get(b"AS")
                .unwrap()
                .as_name()
                .unwrap()
                .to_vec()
        };
        assert_eq!(state_of(a), b"Off");
        assert_eq!(state_of(b), b"Tidak");
    }

    #[test]
    fn protect_then_unlock_round_trip() {
        let source = sample();
        assert!(protect(&source, "abc").is_err());
        let locked = protect(&source, "rahasia-1").unwrap();
        assert!(
            Pdf::new(Arc::new(locked.clone())).is_err(),
            "pembaca meminta sandi"
        );
        assert!(unlock(&locked, "salah-sandi").is_err());
        let open = unlock(&locked, "rahasia-1").unwrap();
        let pdf = Pdf::new(Arc::new(open.clone())).unwrap();
        assert_eq!(pdf.pages().len(), 1);
        assert_eq!(fields(&open).unwrap().len(), 2);
    }

    #[test]
    fn form_values_are_written() {
        let source = sample();
        let mut found = fields(&source).unwrap();
        assert_eq!(found[0].name, "nama");
        found[0].value = "Budi é".into();
        found[1].value = "ya".into();
        let out = fill(&source, &found).unwrap();
        let again = fields(&out).unwrap();
        assert_eq!(again[0].value, "Budi é");
        assert_eq!(again[1].value, "ya");
    }

    #[test]
    fn flatten_paints_annotation_appearance_and_drops_the_annotation() {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let look = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 10.into(), 10.into()],
            },
            b"0 g 0 0 10 10 re f".to_vec(),
        ));
        let annot = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Square",
            "Rect" => vec![100.into(), 100.into(), 150.into(), 150.into()],
            "AP" => dictionary! { "N" => look },
        });
        let link = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Link",
            "Rect" => vec![0.into(), 0.into(), 20.into(), 20.into()],
        });
        let content = doc.add_object(Stream::new(Dictionary::new(), Vec::new()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            "Annots" => vec![annot.into(), link.into()],
        });
        doc.objects.insert(
            pages,
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();

        let (out, count) = flatten(&bytes).unwrap();
        assert_eq!(count, 1);
        let back = Document::load_mem(&out).unwrap();
        let id = back.get_pages()[&1];
        // Tinggal tautan; kotak hitam 50 x 50 sudah menjadi isi halaman.
        assert_eq!(back.get_page_annotations(id).unwrap().len(), 1);
        let shown = Pdf::new(Arc::new(out)).unwrap();
        let png = page_png(&shown, 0, 72.0).unwrap();
        let pixels = Pixmap::from_png(std::io::Cursor::new(png)).unwrap();
        let at = |x: usize, y: usize| pixels.data_as_u8_slice()[(y * 200 + x) * 4];
        assert_eq!(at(125, 75), 0, "kotak dilukis di tempat anotasi");
        assert_eq!(at(20, 20), 255);
        assert!(
            flatten(&sample()).is_err(),
            "tanpa tampilan tidak ada yang diratakan"
        );
    }

    #[test]
    fn inserted_image_is_found_at_its_box_for_the_context_menu() {
        let source = sample();
        let pdf = Pdf::new(source.clone()).unwrap();
        let png = page_png(&pdf, 0, 72.0).unwrap();
        assert_eq!(image_size(&png), Some((200, 200)));
        assert_eq!(image_size(b"bukan gambar"), None);
        let with = add_image(&source, 0, [50.0, 50.0, 150.0, 150.0], &png).unwrap();
        let shown = Pdf::new(Arc::new(with)).unwrap();
        let content = crate::extract::page_content(
            &shown.pages()[0],
            &hayro::hayro_interpret::InterpreterCache::new(),
            &hayro::hayro_interpret::InterpreterSettings::default(),
        );
        assert_eq!(content.images.len(), 1);
        let b = content.images[0];
        for (got, want) in b.iter().zip([50.0, 50.0, 150.0, 150.0]) {
            assert!((got - want).abs() < 0.5, "{b:?}");
        }
    }

    #[test]
    fn two_images_on_one_page_keep_their_own_pixels() {
        let source = sample();
        let colour = |rgb: [u8; 3]| {
            let mut png = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(4, 4, image::Rgb(rgb))
                .write_to(&mut png, image::ImageFormat::Png)
                .unwrap();
            png.into_inner()
        };
        let one = add_image(&source, 0, [20.0, 20.0, 60.0, 60.0], &colour([255, 0, 0])).unwrap();
        let two = add_image(
            &Arc::new(one),
            0,
            [100.0, 100.0, 140.0, 140.0],
            &colour([0, 0, 255]),
        )
        .unwrap();
        let out = page_png(&Pdf::new(Arc::new(two)).unwrap(), 0, 72.0).unwrap();
        let pixels = Pixmap::from_png(std::io::Cursor::new(out)).unwrap();
        let at = |x: usize, y: usize| &pixels.data_as_u8_slice()[(y * 200 + x) * 4..][..3];
        assert_eq!(at(40, 40), [255, 0, 0], "gambar pertama tetap merah");
        assert_eq!(at(120, 120), [0, 0, 255]);
    }

    #[test]
    fn placed_image_can_be_moved_and_removed() {
        let source = sample();
        let png = page_png(&Pdf::new(source.clone()).unwrap(), 0, 72.0).unwrap();
        let boxes = |bytes: &[u8]| {
            let shown = Pdf::new(Arc::new(bytes.to_vec())).unwrap();
            crate::extract::page_content(
                &shown.pages()[0],
                &hayro::hayro_interpret::InterpreterCache::new(),
                &hayro::hayro_interpret::InterpreterSettings::default(),
            )
            .images
        };
        let old = [50.0, 50.0, 150.0, 150.0];
        let with = Arc::new(add_image(&source, 0, old, &png).unwrap());
        let new = [10.0, 20.0, 60.0, 70.0];
        let moved = boxes(&edit_image(&with, 0, old, Some(new)).unwrap());
        assert_eq!(moved.len(), 1);
        for (got, want) in moved[0].iter().zip(new) {
            assert!((got - want).abs() < 0.5, "{moved:?}");
        }
        assert!(boxes(&edit_image(&with, 0, old, None).unwrap()).is_empty());
        assert!(
            edit_image(&with, 0, new, None).is_err(),
            "tidak ada gambar di situ"
        );
    }

    #[test]
    fn png_page_round_trip_images_link_and_compress() {
        let source = sample();
        let pdf = Pdf::new(source.clone()).unwrap();
        let png = page_png(&pdf, 0, 72.0).unwrap();
        let from_images = images_to_pdf(std::slice::from_ref(&png)).unwrap();
        let again = Pdf::new(Arc::new(from_images)).unwrap();
        assert_eq!(again.pages()[0].render_dimensions(), (150.0, 150.0));
        assert!(images_to_pdf(&[b"bukan gambar".to_vec()]).is_err());

        let with = add_image(&source, 0, [50.0, 50.0, 150.0, 150.0], &png).unwrap();
        let shown = Pdf::new(Arc::new(with)).unwrap();
        // Kotak hitam asal (kiri bawah) ikut tersalin ke kiri bawah gambar sisipan.
        let out = page_png(&shown, 0, 72.0).unwrap();
        let pixels = Pixmap::from_png(std::io::Cursor::new(out)).unwrap();
        let at = |x: usize, y: usize| pixels.data_as_u8_slice()[(y * 200 + x) * 4];
        assert_eq!(at(52, 147), 0, "gambar tegak di tempatnya");
        assert_eq!(at(52, 52), 255);

        let linked = add_link(&source, 0, [0.0, 0.0, 50.0, 20.0], "https://example.org").unwrap();
        let doc = Document::load_mem(&linked).unwrap();
        assert_eq!(
            doc.get_page_annotations(doc.get_pages()[&1]).unwrap().len(),
            3
        );
        assert!(add_link(&source, 0, [0.0, 0.0, 5.0, 5.0], "javascript:alert(1)").is_err());
        assert!(add_link(&source, 0, [0.0, 0.0, 5.0, 5.0], "file:///c:/x").is_err());

        let small = compress(&source).unwrap();
        assert!(Pdf::new(Arc::new(small)).is_ok());
    }
}
