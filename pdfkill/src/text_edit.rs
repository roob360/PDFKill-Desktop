//! Edit teks asli: satu "potongan" = satu operator tampil di aliran isi halaman, ditulis
//! ulang dengan fon yang sama. Teks di dalam Form XObject belum dijangkau.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::{Affine, Point as At};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};

use crate::edit::err;

// shortcut: huruf fon subset dicari paling jauh di sekian halaman; naikkan bila ada
// dokumen panjang yang menolak huruf yang sebenarnya ada.
const SCAN_PAGES: usize = 200;

/// Satu potongan teks, kotaknya dalam koordinat tampilan (asal kiri atas halaman).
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
    let mut glyphs = BTreeMap::new();
    for (&code, text) in &codes {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            glyphs.entry(c).or_insert(code);
        }
    }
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

/// Kode yang terpakai oleh fon bernama `name` di seluruh dokumen.
fn used_codes(doc: &Document, name: &str) -> BTreeSet<u32> {
    let mut used = BTreeSet::new();
    for (_, page) in doc.get_pages().into_iter().take(SCAN_PAGES) {
        let resources = doc.get_page_fonts(page).unwrap_or_default();
        let wanted: Vec<&Vec<u8>> = resources
            .iter()
            .filter(|(_, f)| name_of(f, b"BaseFont") == name)
            .map(|(key, _)| key)
            .collect();
        if wanted.is_empty() {
            continue;
        }
        let Ok(content) = Content::decode(&doc.get_page_content(page)) else {
            continue;
        };
        let mut on = false;
        for op in &content.operations {
            if op.operator == "Tf" {
                on = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .is_some_and(|n| wanted.iter().any(|w| w.as_slice() == n));
            }
            if on {
                for part in pieces(op) {
                    used.extend(
                        part.as_str()
                            .unwrap_or_default()
                            .iter()
                            .map(|&b| u32::from(b)),
                    );
                }
            }
        }
    }
    used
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
        let doc = Document::load_mem(pdf).map_err(err)?;
        if doc.is_encrypted() {
            return Err("PDF terkunci sandi belum bisa diedit".into());
        }
        let page = *doc
            .get_pages()
            .get(&(index as u32 + 1))
            .ok_or("Halaman tidak ada")?;
        let content = content_of(&doc, page)?;
        let mut fonts: BTreeMap<Vec<u8>, Font> = doc
            .get_page_fonts(page)
            .map_err(err)?
            .into_iter()
            .filter_map(|(key, dict)| Some((key, font(&doc, dict)?)))
            .collect();
        for f in fonts.values_mut() {
            // Fon dua byte: `ToUnicode`-nya sudah hanya memuat huruf yang disimpan.
            if !f.wide && is_subset(&f.name) {
                let used = used_codes(&doc, &f.name);
                f.glyphs.retain(|_, code| used.contains(code));
            }
        }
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

    /// Huruf di `text` yang tidak punya glif di fon potongan `id`.
    pub fn missing(&self, id: usize, text: &str) -> Vec<char> {
        let Some(font) = self.run(id).and_then(|r| self.fonts.get(&r.resource)) else {
            return Vec::new();
        };
        let mut out: Vec<char> = Vec::new();
        for c in text.chars() {
            if !font.glyphs.contains_key(&c) && !out.contains(&c) {
                out.push(c);
            }
        }
        out
    }

    /// Salinan PDF dengan potongan `id` berisi `text`; `None` menghapusnya tanpa menggeser
    /// teks sesudahnya.
    pub fn write(mut self, id: usize, text: Option<&str>) -> Result<Vec<u8>, String> {
        let run = self.run(id).ok_or("Teks tidak ditemukan")?;
        let font = self.fonts.get(&run.resource).ok_or("Fon tidak terbaca")?;
        let old = self.content.operations[id].clone();
        let new = match text {
            Some(text) => {
                let missing = self.missing(id, text);
                if let Some(c) = missing.first() {
                    return Err(format!("Huruf “{c}” tidak ada di fon ini"));
                }
                let bytes: Vec<u8> = text
                    .chars()
                    .flat_map(|c| {
                        let code = font.glyphs[&c];
                        let all = code.to_be_bytes();
                        all[if font.wide { 2 } else { 3 }..].to_vec()
                    })
                    .collect();
                let string = Object::String(bytes, StringFormat::Hexadecimal);
                vec![match old.operator.as_str() {
                    "'" => Operation::new("'", vec![string]),
                    "\"" => {
                        let mut operands = old.operands.clone();
                        operands[2] = string;
                        Operation::new("\"", operands)
                    }
                    _ => Operation::new("Tj", vec![string]),
                }]
            }
            None => {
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
        };
        self.content.operations.splice(id..=id, new);
        let bytes = self.content.encode().map_err(err)?;
        // Aliran baru, bukan mengubah yang lama: aliran isi bisa dipakai bersama halaman lain.
        let mut stream = Stream::new(Dictionary::new(), bytes);
        let _ = stream.compress();
        let stream = self.doc.add_object(stream);
        self.doc
            .get_object_mut(self.page)
            .and_then(Object::as_dict_mut)
            .map_err(err)?
            .set("Contents", stream);
        self.doc.prune_objects();
        let mut out = Vec::new();
        self.doc.save_to(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use lopdf::dictionary;

    /// Satu halaman 300 x 200 dengan dua potongan sebaris, Helvetica WinAnsi.
    pub(crate) fn sample() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let content = Stream::new(
            Dictionary::new(),
            b"BT /F1 20 Tf 40 100 Td (Mutu beton) Tj ( K-350) Tj ET".to_vec(),
        );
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

        let changed = page.write(first, Some("Mutu baja")).unwrap();
        assert_eq!(open(&changed).runs[0].text, "Mutu baja");

        let removed = open(&sample()).write(first, None).unwrap();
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
        assert!(page.write(id, Some("漢")).is_err());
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
}
