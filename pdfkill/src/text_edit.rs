//! Edit teks asli: satu "potongan" = satu operator tampil di aliran isi halaman, ditulis
//! ulang dengan fon yang sama. Teks di dalam Form XObject belum dijangkau.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::{Affine, Point as At};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};

use crate::edit::err;

/// Satu potongan teks, kotaknya dalam koordinat tampilan (asal kiri atas halaman).
#[derive(Clone)]
pub struct Run {
    /// Urutan operator di isi halaman.
    pub id: usize,
    pub text: String,
    pub font: String,
    /// Tinggi huruf dalam poin.
    pub size: f64,
    pub rect: [f64; 4],
    resource: Vec<u8>,
    /// Geseran TJ yang menggantikan lebar potongan ini bila dihapus.
    gap: f64,
    /// Ukuran di `Tf` (satuan teks) dan operator warna isi yang sedang berlaku.
    tf: f64,
    paint: Vec<Operation>,
    /// Untuk menggeser: matriks tampilan dari ruang pengguna, matriks teks sebelum potongan
    /// dan matriks awal barisnya, serta jarak mendatar dari awal baris ke ujung potongan.
    vc: Affine,
    tm: Affine,
    lm: Affine,
    reach: f64,
    stretch: f64,
    /// Operator tampil biasa (`Tj` atau `TJ`), satu-satunya yang bisa digeser.
    movable: bool,
}

impl Run {
    /// Bisa digeser: ditampilkan oleh `Tj` atau `TJ`.
    pub fn movable(&self) -> bool {
        self.movable
    }
}

/// Ubahan tampilan satu potongan; `None` = seperti aslinya.
#[derive(Clone, Copy, Default)]
pub struct Format {
    /// Ukuran huruf dalam poin.
    pub size: Option<f64>,
    pub color: Option<[u8; 3]>,
    /// Tebal semu: huruf diberi garis tepi sewarna isinya.
    pub bold: bool,
    /// Miring semu: huruf dimiringkan 11 derajat.
    pub italic: bool,
    /// Font sistem (indeks `sysfont`) menggantikan font dokumen; huruf apa pun yang ada di
    /// font itu boleh diketik.
    pub font: Option<usize>,
}

/// Hasil cari dan ganti satu dokumen.
#[derive(Default)]
pub struct Replaced {
    /// PDF baru; kosong bila tidak ada yang diganti.
    pub bytes: Vec<u8>,
    pub replaced: usize,
    /// Ditemukan tetapi hurufnya tidak ada di fon.
    pub skipped: usize,
    /// Halaman yang berubah.
    pub pages: usize,
    /// Halaman yang isinya tidak bisa diperiksa.
    pub unread: usize,
}

struct Font {
    name: String,
    /// Kode dua byte (`Identity-H`).
    wide: bool,
    codes: BTreeMap<u32, String>,
    widths: BTreeMap<u32, f64>,
    default_width: f64,
    /// Huruf yang punya glif. Fon subset hanya menyimpan yang terpakai.
    glyphs: BTreeMap<char, u32>,
}

pub struct PageText {
    doc: Document,
    page: ObjectId,
    content: Content,
    fonts: BTreeMap<Vec<u8>, Font>,
    pub runs: Vec<Run>,
}

fn number(o: &Object) -> f64 {
    o.as_float().map_or(0.0, f64::from)
}

fn name_of(dict: &Dictionary, key: &[u8]) -> String {
    dict.get(key)
        .and_then(Object::as_name)
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default()
}

/// "ABCDEF+Arial" berarti subset.
fn is_subset(name: &str) -> bool {
    name.as_bytes().get(6) == Some(&b'+') && name.bytes().take(6).all(|b| b.is_ascii_uppercase())
}

fn code_of(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |v, &b| v << 8 | u32::from(b))
}

/// Isi `ToUnicode` (`bfchar` dan `bfrange`). Pembaca CMap lopdf salah untuk kode dua byte.
fn to_unicode(data: &[u8]) -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    let text = String::from_utf8_lossy(data)
        .replace('<', " <")
        .replace('>', "> ")
        .replace('[', " [ ")
        .replace(']', " ] ");
    let hex = |t: &str| -> Option<Vec<u16>> {
        let digits = t.strip_prefix('<')?.strip_suffix('>')?;
        digits
            .as_bytes()
            .chunks(4)
            .map(|c| u16::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
            .collect()
    };
    let code = |units: &[u16]| units.iter().fold(0u32, |v, &u| v << 16 | u32::from(u));
    let mut tokens = text.split_whitespace();
    while let Some(token) = tokens.next() {
        match token {
            "beginbfchar" => {
                while let Some(from) = tokens.next().and_then(hex)
                    && let Some(to) = tokens.next().and_then(hex)
                {
                    map.insert(code(&from), String::from_utf16_lossy(&to));
                }
            }
            "beginbfrange" => {
                while let Some(low) = tokens.next().and_then(hex)
                    && let Some(high) = tokens.next().and_then(hex)
                    && let Some(next) = tokens.next()
                {
                    let (low, high) = (code(&low), code(&high).min(code(&low) + 0xffff));
                    if next == "[" {
                        let list = tokens.by_ref().take_while(|t| *t != "]");
                        for (at, to) in (low..).zip(list) {
                            if let Some(to) = hex(to) {
                                map.insert(at, String::from_utf16_lossy(&to));
                            }
                        }
                    } else if let Some(mut to) = hex(next) {
                        for at in low..=high {
                            map.insert(at, String::from_utf16_lossy(&to));
                            if let Some(last) = to.last_mut() {
                                *last = last.wrapping_add(1);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    map
}

fn array<'a>(doc: &'a Document, dict: &'a Dictionary, key: &[u8]) -> Option<&'a Vec<Object>> {
    let (_, value) = doc.dereference(dict.get(key).ok()?).ok()?;
    value.as_array().ok()
}

/// Huruf tunggal ke kode, hanya dari kode yang lolos `keep`.
fn glyphs_of(codes: &BTreeMap<u32, String>, keep: impl Fn(u32) -> bool) -> BTreeMap<char, u32> {
    let mut glyphs = BTreeMap::new();
    for (&code, text) in codes {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && keep(code)
        {
            glyphs.entry(c).or_insert(code);
        }
    }
    glyphs
}

/// `None` untuk fon yang tidak bisa ditulis ulang (Type3, CMap selain `Identity-H`).
fn font(doc: &Document, dict: &Dictionary) -> Option<Font> {
    let subtype = name_of(dict, b"Subtype");
    let name = name_of(dict, b"BaseFont");
    let unicode = dict
        .get(b"ToUnicode")
        .and_then(|o| doc.dereference(o))
        .ok()
        .and_then(|(_, o)| o.as_stream().ok())
        .map(|s| {
            to_unicode(
                &s.decompressed_content()
                    .unwrap_or_else(|_| s.content.clone()),
            )
        });
    let mut widths = BTreeMap::new();
    let mut default_width = 500.0;
    let (wide, codes) = if subtype == "Type0" {
        if name_of(dict, b"Encoding") != "Identity-H" {
            return None;
        }
        let first = array(doc, dict, b"DescendantFonts")?.first()?;
        let child = doc.dereference(first).ok()?.1.as_dict().ok()?;
        default_width = child.get(b"DW").map_or(1000.0, number);
        let list = array(doc, child, b"W").map_or(&[][..], Vec::as_slice);
        let mut i = 0;
        while i + 1 < list.len() {
            let from = number(&list[i]) as u32;
            let second = doc.dereference(&list[i + 1]).ok()?.1;
            if let Ok(each) = second.as_array() {
                widths.extend((from..).zip(each.iter().map(number)));
                i += 2;
            } else {
                let to = (number(second) as u32).min(from.saturating_add(0xffff));
                let width = list.get(i + 2).map_or(default_width, number);
                widths.extend((from..=to).map(|c| (c, width)));
                i += 3;
            }
        }
        (true, unicode?)
    } else {
        if subtype == "Type3" {
            return None;
        }
        let first = dict.get(b"FirstChar").map_or(0.0, number) as u32;
        if let Some(list) = array(doc, dict, b"Widths") {
            widths.extend((first..).zip(list.iter().map(number)));
        }
        let codes = match unicode {
            Some(map) if !map.is_empty() => map,
            _ => {
                let encoding = dict.get_font_encoding(doc).ok()?;
                (0..=255u8)
                    .filter_map(|b| {
                        let text = Document::decode_text(&encoding, &[b]).ok()?;
                        (!text.is_empty() && !text.contains('\u{fffd}'))
                            .then(|| (u32::from(b), text))
                    })
                    .collect()
            }
        };
        (false, codes)
    };
    let glyphs = glyphs_of(&codes, |_| true);
    Some(Font {
        name,
        wide,
        codes,
        widths,
        default_width,
        glyphs,
    })
}

/// Potongan string yang ditampilkan satu operator; angka di antara TJ ikut sebagai geseran.
fn pieces(op: &Operation) -> Vec<&Object> {
    match op.operator.as_str() {
        "Tj" | "'" => op.operands.first().into_iter().collect(),
        "\"" => op.operands.get(2).into_iter().collect(),
        "TJ" => op
            .operands
            .first()
            .and_then(|o| o.as_array().ok())
            .map(|a| a.iter().collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Parameter teks bagian dari keadaan grafis, jadi ikut `q` dan `Q`.
#[derive(Clone)]
struct State {
    ctm: Affine,
    font: Vec<u8>,
    size: f64,
    spacing: f64,
    word: f64,
    stretch: f64,
    leading: f64,
    rise: f64,
    paint: Vec<Operation>,
}

fn matrix(o: &[Object]) -> Option<Affine> {
    let v: Vec<f64> = o.iter().map(number).collect();
    Some(Affine::new(v.try_into().ok()?))
}

fn runs(content: &Content, fonts: &BTreeMap<Vec<u8>, Font>, view: Affine) -> Vec<Run> {
    let mut state = State {
        ctm: Affine::IDENTITY,
        font: Vec::new(),
        size: 0.0,
        spacing: 0.0,
        word: 0.0,
        stretch: 1.0,
        leading: 0.0,
        rise: 0.0,
        paint: Vec::new(),
    };
    let mut saved = Vec::new();
    let (mut line, mut at) = (Affine::IDENTITY, Affine::IDENTITY);
    let mut out = Vec::new();
    for (id, op) in content.operations.iter().enumerate() {
        let first = op.operands.first().map_or(0.0, number);
        let second = op.operands.get(1).map_or(0.0, number);
        let mut next_line = None;
        match op.operator.as_str() {
            "q" => saved.push(state.clone()),
            "Q" => {
                if let Some(old) = saved.pop() {
                    state = old;
                }
            }
            "cm" => {
                if let Some(m) = matrix(&op.operands) {
                    state.ctm *= m;
                }
            }
            "BT" => (line, at) = (Affine::IDENTITY, Affine::IDENTITY),
            "Tm" => {
                if let Some(m) = matrix(&op.operands) {
                    (line, at) = (m, m);
                }
            }
            "Td" => next_line = Some((first, second)),
            "TD" => {
                state.leading = -second;
                next_line = Some((first, second));
            }
            "T*" | "'" => next_line = Some((0.0, -state.leading)),
            "\"" => {
                (state.word, state.spacing) = (first, second);
                next_line = Some((0.0, -state.leading));
            }
            "TL" => state.leading = first,
            "Tc" => state.spacing = first,
            "Tw" => state.word = first,
            "Tz" => state.stretch = first / 100.0,
            "Ts" => state.rise = first,
            "g" | "rg" | "k" | "cs" => state.paint = vec![op.clone()],
            "sc" | "scn" => {
                state.paint.retain(|p| p.operator == "cs");
                state.paint.push(op.clone());
            }
            "Tf" => {
                state.font = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .unwrap_or_default()
                    .to_vec();
                state.size = second;
            }
            _ => {}
        }
        if let Some((x, y)) = next_line {
            line *= Affine::translate((x, y));
            at = line;
        }
        let parts = pieces(op);
        if parts.is_empty() {
            continue;
        }
        let Some(font) = fonts.get(&state.font) else {
            continue;
        };
        let (mut advance, mut text) = (0.0, String::new());
        for part in parts {
            let Ok(bytes) = part.as_str() else {
                advance -= number(part) / 1000.0 * state.size;
                continue;
            };
            for chunk in bytes.chunks(if font.wide { 2 } else { 1 }) {
                let code = code_of(chunk);
                let width = font.widths.get(&code).unwrap_or(&font.default_width);
                advance += width / 1000.0 * state.size + state.spacing;
                if !font.wide && code == 32 {
                    advance += state.word;
                }
                text.push_str(font.codes.get(&code).map_or("\u{fffd}", String::as_str));
            }
        }
        let width = advance * state.stretch;
        let start = at;
        let space = view * state.ctm * at;
        at *= Affine::translate((width, 0.0));
        if text.trim().is_empty() || text.contains('\u{fffd}') || state.size == 0.0 {
            continue;
        }
        let (low, high) = (
            state.rise - 0.22 * state.size,
            state.rise + 0.82 * state.size,
        );
        let corners = [(0.0, low), (width, low), (width, high), (0.0, high)]
            .map(|(x, y)| space * At::new(x, y));
        let rect = corners
            .iter()
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| {
                [r[0].min(p.x), r[1].min(p.y), r[2].max(p.x), r[3].max(p.y)]
            });
        let [_, _, c, d, ..] = space.as_coeffs();
        out.push(Run {
            id,
            text,
            font: font
                .name
                .split_once('+')
                .map_or_else(|| font.name.clone(), |(_, plain)| plain.to_owned()),
            size: state.size.abs() * c.hypot(d),
            rect,
            resource: state.font.clone(),
            gap: -advance * 1000.0 / state.size,
            tf: state.size,
            paint: state.paint.clone(),
            vc: view * state.ctm,
            tm: start,
            lm: line,
            reach: (line.inverse() * at).translation().x,
            stretch: state.stretch,
            movable: matches!(op.operator.as_str(), "Tj" | "TJ"),
        });
    }
    out
}

/// Isi halaman yang sudah diurai. Ditolak bila ada bagian yang bisa hilang saat ditulis ulang.
fn content_of(doc: &Document, page: ObjectId) -> Result<Content, String> {
    let raw = doc.get_page_content(page);
    let content = Content::decode(&raw).map_err(err)?;
    let tail = String::from_utf8_lossy(&raw[raw.len().saturating_sub(64)..]).into_owned();
    let whole = content
        .operations
        .last()
        .is_none_or(|op| tail.trim_end().ends_with(&op.operator));
    if !whole || content.operations.iter().any(|op| op.operator == "BI") {
        return Err("Isi halaman ini belum bisa diedit dengan aman".into());
    }
    Ok(content)
}

/// Kode yang terpakai per fon subset di seluruh dokumen, sekali lewat. `only` membatasi
/// ke nama fon tertentu agar halaman lain tidak perlu diurai.
fn used_codes(doc: &Document, only: Option<&BTreeSet<String>>) -> BTreeMap<String, BTreeSet<u32>> {
    let mut used: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    if only.is_some_and(BTreeSet::is_empty) {
        return used;
    }
    for page in doc.get_pages().into_values() {
        let wanted: BTreeMap<Vec<u8>, String> = doc
            .get_page_fonts(page)
            .unwrap_or_default()
            .into_iter()
            .map(|(key, font)| (key, name_of(font, b"BaseFont")))
            .filter(|(_, name)| match only {
                Some(names) => names.contains(name),
                None => is_subset(name),
            })
            .collect();
        if wanted.is_empty() {
            continue;
        }
        let Ok(content) = Content::decode(&doc.get_page_content(page)) else {
            continue;
        };
        let mut current = None;
        for op in &content.operations {
            if op.operator == "Tf" {
                current = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|key| wanted.get(key));
            }
            if let Some(name) = current {
                for part in pieces(op) {
                    let bytes = part.as_str().unwrap_or_default();
                    if !bytes.is_empty() {
                        let codes = used.entry(name.clone()).or_default();
                        codes.extend(bytes.iter().map(|&b| u32::from(b)));
                    }
                }
            }
        }
    }
    used
}

fn load(pdf: &[u8]) -> Result<Document, String> {
    let doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi belum bisa diedit".into());
    }
    Ok(doc)
}

/// Fon halaman yang bisa ditulis ulang, belum dibatasi ke huruf yang disimpan.
fn fonts_of(doc: &Document, page: ObjectId) -> Result<BTreeMap<Vec<u8>, Font>, String> {
    Ok(doc
        .get_page_fonts(page)
        .map_err(err)?
        .into_iter()
        .filter_map(|(key, dict)| Some((key, font(doc, dict)?)))
        .collect())
}

/// Fon subset satu byte hanya menyimpan huruf yang terpakai. Fon dua byte tidak perlu:
/// `ToUnicode`-nya sudah hanya memuat huruf yang disimpan.
fn limit(fonts: &mut BTreeMap<Vec<u8>, Font>, used: &BTreeMap<String, BTreeSet<u32>>) {
    for f in fonts.values_mut() {
        if !f.wide && is_subset(&f.name) {
            let codes = used.get(&f.name);
            f.glyphs = glyphs_of(&f.codes, |c| codes.is_some_and(|u| u.contains(&c)));
        }
    }
}

fn lacking(font: &Font, text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for c in text.chars() {
        if !font.glyphs.contains_key(&c) && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// Operator pengganti `old` yang menampilkan `text`; hurufnya sudah dipastikan ada.
fn show(font: &Font, old: &Operation, text: &str) -> Operation {
    let bytes: Vec<u8> = text
        .chars()
        .flat_map(|c| {
            let all = font.glyphs[&c].to_be_bytes();
            all[if font.wide { 2 } else { 3 }..].to_vec()
        })
        .collect();
    let string = Object::String(bytes, StringFormat::Hexadecimal);
    match old.operator.as_str() {
        "'" => Operation::new("'", vec![string]),
        "\"" => {
            let mut operands = old.operands.clone();
            operands[2] = string;
            Operation::new("\"", operands)
        }
        _ => Operation::new("Tj", vec![string]),
    }
}

/// Pengganti `old` tanpa huruf apa pun, tetapi selebar aslinya.
fn blank(run: &Run, old: &Operation) -> Vec<Operation> {
    let gap = Object::Array(vec![Object::Real(run.gap as f32)]);
    let shift = Operation::new("TJ", vec![gap]);
    match old.operator.as_str() {
        "'" => vec![Operation::new("T*", vec![]), shift],
        "\"" => vec![
            Operation::new("Tw", vec![old.operands[0].clone()]),
            Operation::new("Tc", vec![old.operands[1].clone()]),
            Operation::new("T*", vec![]),
            shift,
        ],
        _ => vec![shift],
    }
}

/// Ukuran dan warna baru dipasang sebelum teks lalu dikembalikan, agar tetangga tetap.
fn styled(run: &Run, shown: Vec<Operation>, format: Format) -> Vec<Operation> {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    if let Some(size) = format.size {
        let tf = |v: f64| {
            let name = Object::Name(run.resource.clone());
            Operation::new("Tf", vec![name, Object::Real(v as f32)])
        };
        before.push(tf(run.tf * size / run.size));
        after.push(tf(run.tf));
    }
    if let Some(color) = format.color {
        let parts = color.map(|v| Object::Real(f32::from(v) / 255.0)).to_vec();
        before.push(Operation::new("rg", parts));
        if run.paint.is_empty() {
            after.push(Operation::new("g", vec![0.into()]));
        } else {
            after.extend(run.paint.iter().cloned());
        }
    }
    if format.bold {
        // shortcut: tebal 0,03 x ukuran tampilan, tanpa skala `cm`; `w` kembali ke 1 sesudahnya.
        let stroke = match run.paint.first() {
            Some(p) if p.operator == "g" => Some(Operation::new("G", p.operands.clone())),
            Some(p) if p.operator == "rg" => Some(Operation::new("RG", p.operands.clone())),
            Some(p) if p.operator == "k" => Some(Operation::new("K", p.operands.clone())),
            _ => None,
        };
        let stroke = match format.color {
            Some(c) => Operation::new("RG", c.map(|v| Object::Real(f32::from(v) / 255.0)).to_vec()),
            None => stroke.unwrap_or_else(|| Operation::new("G", vec![0.into()])),
        };
        before.splice(
            0..0,
            [
                stroke,
                Operation::new("w", vec![Object::Real((run.size * 0.03) as f32)]),
                Operation::new("Tr", vec![2.into()]),
            ],
        );
        after.insert(0, Operation::new("Tr", vec![0.into()]));
        after.insert(1, Operation::new("w", vec![1.into()]));
    }
    if format.italic && run.tf != 0.0 && run.stretch != 0.0 {
        let skew = Affine::new([1.0, 0.0, 0.2, 1.0, 0.0, 0.0]);
        let tm = |m: Affine| {
            Operation::new("Tm", m.as_coeffs().map(|v| Object::Real(v as f32)).to_vec())
        };
        before.insert(0, tm(run.tm * skew));
        // Pena kembali ke ujung potongan lama: tetangga tetap di tempatnya.
        after.push(tm(run.lm));
        after.push(Operation::new(
            "TJ",
            vec![Object::Array(vec![Object::Real(
                (-run.reach * 1000.0 / (run.tf * run.stretch)) as f32,
            )])],
        ));
    }
    before.extend(shown);
    before.extend(after);
    before
}

fn set_content(doc: &mut Document, page: ObjectId, content: &Content) -> Result<(), String> {
    // Aliran baru, bukan mengubah yang lama: aliran isi bisa dipakai bersama halaman lain.
    let mut stream = Stream::new(Dictionary::new(), content.encode().map_err(err)?);
    let _ = stream.compress();
    let stream = doc.add_object(stream);
    doc.get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .map_err(err)?
        .set("Contents", stream);
    Ok(())
}

fn saved(mut doc: Document) -> Result<Vec<u8>, String> {
    doc.prune_objects();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Ganti `find` dengan `with` di seluruh halaman. Hanya yang utuh di dalam satu potongan.
pub fn replace_all(
    pdf: &[u8],
    find: &str,
    with: &str,
    stop: &AtomicBool,
) -> Result<Replaced, String> {
    if find.is_empty() {
        return Err("Isi kata yang dicari".into());
    }
    let mut doc = load(pdf)?;
    let used = used_codes(&doc, None);
    let mut out = Replaced::default();
    for page in doc.get_pages().into_values() {
        if stop.load(Ordering::Relaxed) {
            return Err("Dibatalkan".into());
        }
        let (Ok(mut content), Ok(mut fonts)) = (content_of(&doc, page), fonts_of(&doc, page))
        else {
            out.unread += 1;
            continue;
        };
        limit(&mut fonts, &used);
        let mut changed = false;
        // Dari belakang, agar nomor operator di depannya tidak bergeser.
        for run in runs(&content, &fonts, Affine::IDENTITY).into_iter().rev() {
            let count = run.text.matches(find).count();
            if count == 0 {
                continue;
            }
            let font = &fonts[&run.resource];
            let text = run.text.replace(find, with);
            // Hanya huruf pengganti yang diperiksa; huruf asli pasti punya glif.
            if !lacking(font, with).is_empty() || !lacking(font, &text).is_empty() {
                out.skipped += count;
                continue;
            }
            let old = content.operations[run.id].clone();
            let new = if text.is_empty() {
                blank(&run, &old)
            } else {
                vec![show(font, &old, &text)]
            };
            content.operations.splice(run.id..=run.id, new);
            out.replaced += count;
            changed = true;
        }
        if changed {
            set_content(&mut doc, page, &content)?;
            out.pages += 1;
        }
    }
    if out.replaced > 0 {
        out.bytes = saved(doc)?;
    }
    Ok(out)
}

impl PageText {
    pub fn open(pdf: &Arc<Vec<u8>>, index: usize) -> Result<Self, String> {
        let view = Pdf::new(pdf.clone()).map_err(|e| format!("{e:?}"))?;
        let transform = view
            .pages()
            .get(index)
            .ok_or("Halaman tidak ada")?
            .initial_transform(true)
            .to_kurbo();
        let doc = load(pdf)?;
        let page = *doc
            .get_pages()
            .get(&(index as u32 + 1))
            .ok_or("Halaman tidak ada")?;
        let content = content_of(&doc, page)?;
        let mut fonts = fonts_of(&doc, page)?;
        let subsets = fonts
            .values()
            .filter(|f| !f.wide && is_subset(&f.name))
            .map(|f| f.name.clone())
            .collect();
        limit(&mut fonts, &used_codes(&doc, Some(&subsets)));
        let runs = runs(&content, &fonts, transform);
        Ok(Self {
            doc,
            page,
            content,
            fonts,
            runs,
        })
    }

    pub fn run(&self, id: usize) -> Option<&Run> {
        self.runs.iter().find(|r| r.id == id)
    }

    /// Potongan teratas di titik tampilan itu.
    pub fn at(&self, [x, y]: [f64; 2]) -> Option<&Run> {
        self.runs.iter().rev().find(|r| {
            let [x0, y0, x1, y1] = r.rect;
            x >= x0 && x <= x1 && y >= y0 && y <= y1
        })
    }

    /// Salinan PDF dengan potongan `id` digeser `dx`, `dy` (satuan tampilan, y ke bawah).
    /// Matriks teks dipasang sebelum potongan lalu dikembalikan ke awal baris, dengan
    /// geseran `TJ` seukuran jarak tadi, agar potongan sesudahnya tidak ikut bergeser.
    pub fn moved(mut self, id: usize, dx: f64, dy: f64) -> Result<Vec<u8>, String> {
        let run = self.run(id).ok_or("Teks tidak ditemukan")?;
        if !run.movable {
            return Err("Teks jenis ini belum bisa digeser".into());
        }
        let inverse = run.vc.inverse();
        let [a, b, c, d, _, _] = inverse.as_coeffs();
        let (ux, uy) = (a * dx + c * dy, b * dx + d * dy);
        let mut m = run.tm.as_coeffs();
        m[4] += ux;
        m[5] += uy;
        let tm =
            |m: [f64; 6]| Operation::new("Tm", m.iter().map(|v| Object::Real(*v as f32)).collect());
        let size = run.tf * run.stretch;
        if size == 0.0 {
            return Err("Ukuran huruf nol".into());
        }
        let back = Operation::new(
            "TJ",
            vec![Object::Array(vec![Object::Real(
                (-run.reach * 1000.0 / size) as f32,
            )])],
        );
        let ops = vec![
            tm(m),
            self.content.operations[id].clone(),
            tm(run.lm.as_coeffs()),
            back,
        ];
        self.content.operations.splice(id..=id, ops);
        set_content(&mut self.doc, self.page, &self.content)?;
        saved(self.doc)
    }

    /// Lebar `text` bila ditulis dengan fon dan ukuran asli potongan `id`, dalam satuan
    /// tampilan. Huruf yang tidak ada di fon dihitung selebar lebar bawaan fon; kerning dan
    /// jarak huruf potongan asli tidak ikut, jadi ini perkiraan.
    pub fn width_of(&self, id: usize, text: &str) -> Option<f64> {
        let run = self.run(id)?;
        let font = self.fonts.get(&run.resource)?;
        let sum: f64 = text
            .chars()
            .map(|c| {
                font.glyphs
                    .get(&c)
                    .and_then(|code| font.widths.get(code))
                    .unwrap_or(&font.default_width)
            })
            .sum();
        Some(sum / 1000.0 * run.size)
    }

    /// Potongan lain di baris yang sama yang akan tertimpa bila potongan `id` selebar `width`.
    pub fn collides(&self, id: usize, width: f64) -> Option<&Run> {
        let me = self.run(id)?;
        let end = me.rect[0] + width;
        self.runs.iter().find(|r| {
            r.id != id
                && r.rect[0] >= me.rect[2] - 0.5
                && r.rect[0] < end
                && r.rect[1] < me.rect[3]
                && r.rect[3] > me.rect[1]
        })
    }

    /// Huruf di `text` yang tidak punya glif di fon potongan `id`. Teks yang tidak diubah
    /// dipakai apa adanya, jadi tidak diperiksa.
    pub fn missing(&self, id: usize, text: &str) -> Vec<char> {
        let Some(run) = self.run(id).filter(|r| r.text != text) else {
            return Vec::new();
        };
        self.fonts
            .get(&run.resource)
            .map_or_else(Vec::new, |font| lacking(font, text))
    }

    /// Salinan PDF dengan potongan `id` berisi `text` bergaya `format`; `None` menghapusnya
    /// tanpa menggeser teks sesudahnya.
    pub fn write(
        mut self,
        id: usize,
        text: Option<&str>,
        format: Format,
    ) -> Result<Vec<u8>, String> {
        let new = self.ops(id, text, format)?;
        self.content.operations.splice(id..=id, new);
        set_content(&mut self.doc, self.page, &self.content)?;
        saved(self.doc)
    }

    /// Operator pengganti potongan `id`; `None` mengosongkannya.
    fn ops(
        &mut self,
        id: usize,
        text: Option<&str>,
        format: Format,
    ) -> Result<Vec<Operation>, String> {
        let run = self.run(id).ok_or("Teks tidak ditemukan")?.clone();
        let font = self.fonts.get(&run.resource).ok_or("Fon tidak terbaca")?;
        let old = self.content.operations[id].clone();
        Ok(match (text, format.font) {
            (Some(text), Some(system)) => {
                let (name, glyphs) = crate::sysfont::embed(&mut self.doc, self.page, system, text)?;
                let size = format.size.map_or(run.tf, |s| run.tf * s / run.size);
                let tf = |name: Vec<u8>| {
                    Operation::new("Tf", vec![Object::Name(name), Object::Real(size as f32)])
                };
                let shown = vec![
                    tf(name),
                    Operation::new(
                        "Tj",
                        vec![Object::String(glyphs, StringFormat::Hexadecimal)],
                    ),
                    tf(run.resource.clone()),
                ];
                styled(&run, shown, format)
            }
            (Some(text), None) => {
                if let Some(c) = self.missing(id, text).first() {
                    return Err(format!("Huruf “{c}” tidak ada di fon ini"));
                }
                // Isi tetap: operator asli dipakai, kerning dan ligaturnya ikut.
                let shown = if text == run.text {
                    old
                } else {
                    show(font, &old, text)
                };
                styled(&run, vec![shown], format)
            }
            (None, _) => blank(&run, &old),
        })
    }

    /// Baris-baris satu paragraf yang memuat potongan `id`: baris berurutan, satu potongan
    /// per baris, fon dan ukuran sama, rata kiri, jarak baris seragam. Satu potongan saja
    /// bila tidak ada tetangga yang cocok.
    pub fn paragraph(&self, id: usize) -> Vec<usize> {
        let Some(at) = self.runs.iter().position(|r| r.id == id) else {
            return Vec::new();
        };
        let alone = |r: &Run| {
            self.runs
                .iter()
                .filter(|o| o.rect[1] < r.rect[3] - 1.0 && o.rect[3] > r.rect[1] + 1.0)
                .count()
                == 1
        };
        // Pasangan atas-bawah yang berurutan sebagai baris paragraf; jarak = pitch.
        let pitch = |a: &Run, b: &Run| {
            let gap = b.rect[1] - a.rect[1];
            (a.resource == b.resource
                && (a.size - b.size).abs() < 0.1
                && (a.rect[0] - b.rect[0]).abs() <= 1.5
                && gap > a.size * 0.8
                && gap < a.size * 2.0
                && alone(a)
                && alone(b))
            .then_some(gap)
        };
        let (mut lo, mut hi) = (at, at);
        let mut first: Option<f64> = None;
        let same = |gap: f64, first: &mut Option<f64>| {
            let f = *first.get_or_insert(gap);
            (gap - f).abs() <= f * 0.2
        };
        while hi + 1 < self.runs.len()
            && pitch(&self.runs[hi], &self.runs[hi + 1]).is_some_and(|g| same(g, &mut first))
        {
            hi += 1;
        }
        while lo > 0
            && pitch(&self.runs[lo - 1], &self.runs[lo]).is_some_and(|g| same(g, &mut first))
        {
            lo -= 1;
        }
        self.runs[lo..=hi].iter().map(|r| r.id).collect()
    }

    /// Isi paragraf `ids` sebagai satu teks mengalir (baris disambung dengan spasi).
    pub fn paragraph_text(&self, ids: &[usize]) -> String {
        ids.iter()
            .filter_map(|&i| self.run(i))
            .map(|r| r.text.trim())
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn text_width(&self, run: &Run, text: &str) -> f64 {
        let Some(font) = self.fonts.get(&run.resource) else {
            return 0.0;
        };
        let sum: f64 = text
            .chars()
            .map(|c| {
                font.glyphs
                    .get(&c)
                    .and_then(|code| font.widths.get(code))
                    .unwrap_or(&font.default_width)
            })
            .sum();
        sum / 1000.0 * run.size
    }

    /// Tulis ulang paragraf `ids` dengan `text`, dibungkus selebar baris terpanjang yang ada.
    /// Butuh baris lebih banyak daripada yang ada ditolak; baris lebih sedikit dikosongkan.
    pub fn write_paragraph(
        mut self,
        ids: &[usize],
        text: &str,
        format: Format,
    ) -> Result<Vec<u8>, String> {
        let first = self
            .run(*ids.first().ok_or("Paragraf kosong")?)
            .ok_or("Teks tidak ditemukan")?
            .clone();
        let room = ids
            .iter()
            .filter_map(|&i| self.run(i))
            .map(|r| r.rect[2] - r.rect[0])
            .fold(0.0, f64::max);
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            let joined = lines
                .last()
                .map(|l| format!("{l} {word}"))
                .filter(|l| self.text_width(&first, l) <= room + 0.5);
            match joined {
                Some(line) => {
                    if let Some(last) = lines.last_mut() {
                        *last = line;
                    }
                }
                None => lines.push(word.to_owned()),
            }
        }
        if lines.len() > ids.len() {
            return Err(format!(
                "Teks butuh {} baris, paragraf hanya punya {}; persingkat atau kecilkan huruf",
                lines.len(),
                ids.len()
            ));
        }
        // Dari bawah ke atas agar indeks operator yang belum diproses tetap berlaku.
        let mut all = Vec::new();
        for (k, &id) in ids.iter().enumerate().rev() {
            let shown = lines.get(k).map(String::as_str);
            all.push((id, self.ops(id, shown, format)?));
        }
        for (id, ops) in all {
            self.content.operations.splice(id..=id, ops);
        }
        set_content(&mut self.doc, self.page, &self.content)?;
        saved(self.doc)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use lopdf::dictionary;

    /// Satu halaman 300 x 200 dengan dua potongan sebaris, Helvetica WinAnsi.
    pub(crate) fn sample() -> Vec<u8> {
        sample_with(b"BT /F1 20 Tf 40 100 Td (Mutu beton) Tj ( K-350) Tj ET")
    }

    fn sample_with(body: &[u8]) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let content = Stream::new(Dictionary::new(), body.to_vec());
        let content = doc.add_object(content);
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        });
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
            }),
        );
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    fn open(bytes: &[u8]) -> PageText {
        PageText::open(&Arc::new(bytes.to_vec()), 0).unwrap()
    }

    #[test]
    fn reads_positions_then_replaces_and_deletes_without_moving_neighbours() {
        let page = open(&sample());
        let texts: Vec<&str> = page.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["Mutu beton", " K-350"]);
        let [x0, y0, x1, y1] = page.runs[0].rect;
        // Asal kiri atas: garis dasar y = 200 - 100.
        assert!((x0 - 40.0).abs() < 0.1 && y0 < 100.0 && y1 > 100.0 && x1 > x0);
        assert_eq!(page.runs[0].size, 20.0);
        let (first, second_x) = (page.runs[0].id, page.runs[1].rect[0]);
        assert_eq!(page.at([50.0, 95.0]).map(|r| r.id), Some(first));

        let changed = page
            .write(first, Some("Mutu baja"), Format::default())
            .unwrap();
        assert_eq!(open(&changed).runs[0].text, "Mutu baja");

        let removed = open(&sample())
            .write(first, None, Format::default())
            .unwrap();
        let after = open(&removed);
        assert_eq!(after.runs.len(), 1);
        assert!(
            (after.runs[0].rect[0] - second_x).abs() < 0.1,
            "tidak bergeser"
        );
    }

    #[test]
    fn refuses_letters_the_font_does_not_have() {
        let page = open(&sample());
        let id = page.runs[0].id;
        assert_eq!(page.missing(id, "ab漢漢"), ['漢']);
        assert!(page.write(id, Some("漢"), Format::default()).is_err());
    }

    #[test]
    fn format_applies_to_one_piece_only() {
        let page = open(&sample());
        let (id, second_size) = (page.runs[0].id, page.runs[1].size);
        let format = Format {
            size: Some(10.0),
            color: Some([255, 0, 0]),
            ..Format::default()
        };
        let out = open(&page.write(id, Some("Mutu beton"), format).unwrap());
        assert_eq!(out.runs[0].size, 10.0);
        assert_eq!(out.runs[1].size, second_size);
        assert_eq!(out.runs[0].paint[0].operator, "rg");
        assert_eq!(out.runs[1].paint[0].operator, "g", "warna dikembalikan");
    }

    #[test]
    fn replaces_everywhere_and_counts_what_the_font_cannot_show() {
        let go = |find, with| replace_all(&sample(), find, with, &AtomicBool::new(false)).unwrap();
        let done = go("t", "d");
        assert_eq!((done.replaced, done.skipped, done.pages), (2, 0, 1));
        assert_eq!(open(&done.bytes).runs[0].text, "Mudu bedon");
        let refused = go("t", "漢");
        assert_eq!((refused.replaced, refused.skipped), (0, 2));
        assert!(refused.bytes.is_empty());
    }

    #[test]
    fn subset_letters_come_from_every_page() {
        // Huruf "z" baru dipakai di halaman ke-250; halaman pertama tetap boleh memakainya.
        let mut doc = Document::load_mem(&sample()).unwrap();
        let first = *doc.get_pages().get(&1).unwrap();
        let (font, _) = {
            let fonts = doc.get_page_fonts(first).unwrap();
            let id = doc
                .get_dictionary(first)
                .and_then(|p| p.get(b"Resources"))
                .and_then(Object::as_dict)
                .and_then(|r| r.get(b"Font"))
                .and_then(Object::as_dict)
                .and_then(|f| f.get(b"F1"))
                .and_then(Object::as_reference)
                .unwrap();
            (id, fonts.len())
        };
        doc.get_object_mut(font)
            .and_then(Object::as_dict_mut)
            .unwrap()
            .set("BaseFont", "ABCDEF+Helvetica");
        let root = doc.get_dictionary(first).unwrap().get(b"Parent").unwrap();
        let root = root.as_reference().unwrap();
        let mut kids = vec![Object::Reference(first)];
        for n in 2..=250 {
            let text = if n == 250 { "(z)" } else { "(a)" };
            let body = format!("BT /F1 12 Tf 10 10 Td {text} Tj ET");
            let content = doc.add_object(Stream::new(Dictionary::new(), body.into_bytes()));
            let page = doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => root, "Contents" => content,
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            });
            kids.push(Object::Reference(page));
        }
        let pages = doc
            .get_object_mut(root)
            .and_then(Object::as_dict_mut)
            .unwrap();
        pages.set("Count", kids.len() as i64);
        pages.set("Kids", kids);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        let page = open(&out);
        assert_eq!(page.missing(page.runs[0].id, "z"), [] as [char; 0]);
        assert_eq!(page.missing(page.runs[0].id, "q"), ['q']);
    }

    #[test]
    fn reads_two_byte_tounicode_ranges() {
        let map = to_unicode(
            b"2 beginbfchar <0003> <0020> <0029> <0046> endbfchar \
              2 beginbfrange <0030> <0032> <004D> <0040> <0041> [<0058> <0059>] endbfrange",
        );
        let get = |c| map.get(&c).map(String::as_str);
        assert_eq!((get(3), get(0x29)), (Some(" "), Some("F")));
        assert_eq!((get(0x31), get(0x32)), (Some("N"), Some("O")));
        assert_eq!((get(0x40), get(0x41)), (Some("X"), Some("Y")));
    }

    #[test]
    fn width_and_collision_follow_the_font() {
        let pdf = Arc::new(sample());
        let page = PageText::open(&pdf, 0).unwrap();
        let first = page.runs[0].id;
        let own = page.width_of(first, &page.runs[0].text).unwrap();
        let shown = page.runs[0].rect[2] - page.runs[0].rect[0];
        assert!((own - shown).abs() < 0.5, "{own} vs {shown}");
        assert!(page.collides(first, own).is_none());
        assert_eq!(
            page.collides(first, own + 30.0).map(|r| r.id),
            Some(page.runs[1].id)
        );
    }

    #[test]
    fn moving_one_piece_leaves_the_others_where_they_were() {
        let pdf = Arc::new(sample());
        let page = PageText::open(&pdf, 0).unwrap();
        let (a, b) = (page.runs[0].rect, page.runs[1].rect);
        let second = page.runs[1].id;
        let bytes = page.moved(second, 30.0, 15.0).unwrap();
        let after = PageText::open(&Arc::new(bytes), 0).unwrap();
        assert_eq!(after.runs.len(), 2);
        let near = |x: f64, y: f64| (x - y).abs() < 0.2;
        assert!(near(after.runs[0].rect[0], a[0]) && near(after.runs[0].rect[1], a[1]));
        assert!(
            near(after.runs[1].rect[0], b[0] + 30.0),
            "{:?} {:?}",
            after.runs[1].rect,
            b
        );
        assert!(near(after.runs[1].rect[1], b[1] + 15.0));
    }

    #[test]
    fn fake_bold_and_italic_keep_the_neighbour_in_place() {
        let page = open(&sample());
        let (id, next) = (page.runs[0].id, page.runs[1].rect);
        let format = Format {
            bold: true,
            italic: true,
            ..Format::default()
        };
        let bytes = page.write(id, Some("Mutu beton"), format).unwrap();
        let out = open(&bytes);
        assert_eq!(out.runs.len(), 2);
        assert!(
            (out.runs[1].rect[0] - next[0]).abs() < 0.2,
            "{:?}",
            out.runs[1].rect
        );
        let raw = lopdf::Document::load_mem(&bytes).unwrap();
        let page_id = *raw.get_pages().get(&1).unwrap();
        let text = String::from_utf8_lossy(&raw.get_page_content(page_id)).into_owned();
        assert!(text.contains("2 Tr") && text.contains("0.2"), "{text}");
    }

    #[test]
    fn system_font_types_letters_the_document_font_lacks() {
        let Some((arial, _)) = crate::sysfont::available().into_iter().next() else {
            return;
        };
        let id = open(&sample()).runs[0].id;
        assert!(
            open(&sample())
                .write(id, Some("Жуков"), Format::default())
                .is_err()
        );
        let page = open(&sample());
        let format = Format {
            font: Some(arial),
            ..Format::default()
        };
        let bytes = page.write(id, Some("Жуков"), format).unwrap();
        let out = open(&bytes);
        assert_eq!(out.runs.len(), 2);
        assert_eq!(out.runs[0].text, "Жуков");
        assert!(
            bytes.len() < 200_000,
            "hanya glif yang dipakai: {}",
            bytes.len()
        );
    }

    #[test]
    fn paragraph_reflows_into_its_own_lines() {
        let bytes = sample_with(
            b"BT /F1 12 Tf 14 TL 40 150 Td (Satu dua tiga empat) Tj T* (lima enam tujuh) Tj T* (delapan) Tj ET",
        );
        let page = open(&bytes);
        let ids = page.paragraph(page.runs[1].id);
        assert_eq!(ids.len(), 3);
        assert_eq!(
            page.paragraph_text(&ids),
            "Satu dua tiga empat lima enam tujuh delapan"
        );
        // Lebih pendek: baris terakhir kosong, dua baris terisi.
        let short = page
            .write_paragraph(&ids, "Satu dua tiga empat lima enam", Format::default())
            .unwrap();
        let out = open(&short);
        let texts: Vec<_> = out.runs.iter().map(|r| r.text.trim().to_owned()).collect();
        assert_eq!(texts, ["Satu dua tiga empat", "lima enam"]);
        // Terlalu panjang: ditolak, bukan memotong diam-diam.
        let page = open(&bytes);
        let long = "Satu dua tiga empat lima enam tujuh delapan sembilan sepuluh sebelas dua belas";
        assert!(page.write_paragraph(&ids, long, Format::default()).is_err());
    }
}
