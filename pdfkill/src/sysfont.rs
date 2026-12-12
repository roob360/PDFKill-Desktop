//! Font sistem untuk teks edit: huruf yang tidak ada di subset font dokumen ditulis dengan
//! font Windows yang ditanam (hanya glif yang dipakai) sebagai Type0/CIDFontType2.

use crate::edit;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use std::path::PathBuf;
use subsetter::GlyphRemapper;

/// Nama tampil dan berkas di folder font Windows.
const FONTS: [(&str, &str); 7] = [
    ("Arial", "arial.ttf"),
    ("Times New Roman", "times.ttf"),
    ("Calibri", "calibri.ttf"),
    ("Courier New", "cour.ttf"),
    ("Segoe UI", "segoeui.ttf"),
    ("Verdana", "verdana.ttf"),
    ("Tahoma", "tahoma.ttf"),
];

fn path(font: usize) -> Option<PathBuf> {
    let dir =
        std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    Some(dir.join("Fonts").join(FONTS.get(font)?.1))
}

/// Indeks dan nama font yang ada di komputer ini.
pub fn available() -> Vec<(usize, &'static str)> {
    (0..FONTS.len())
        .filter(|&i| path(i).is_some_and(|p| p.is_file()))
        .map(|i| (i, FONTS[i].0))
        .collect()
}

pub fn name(font: usize) -> &'static str {
    FONTS.get(font).map_or("", |f| f.0)
}

fn load(font: usize) -> Result<Vec<u8>, String> {
    let file = path(font).ok_or("Font tidak dikenal")?;
    std::fs::read(&file).map_err(|e| format!("Font {}: {e}", name(font)))
}

/// Lebar `text` dalam poin pada ukuran `size`; huruf yang tidak ada dihitung nol.
pub fn width(font: usize, text: &str, size: f64) -> Option<f64> {
    let data = load(font).ok()?;
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    let unit = f64::from(face.units_per_em());
    let sum: f64 = text
        .chars()
        .filter_map(|c| face.glyph_index(c))
        .map(|g| f64::from(face.glyph_hor_advance(g).unwrap_or(0)))
        .sum();
    Some(sum / unit * size)
}

/// Huruf di `text` yang tidak ada di font itu.
pub fn lacking(font: usize, text: &str) -> Vec<char> {
    let Ok(data) = load(font) else {
        return text.chars().collect();
    };
    let Ok(face) = ttf_parser::Face::parse(&data, 0) else {
        return text.chars().collect();
    };
    let mut out: Vec<char> = Vec::new();
    for c in text.chars() {
        if face.glyph_index(c).is_none() && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// Tanam font itu (hanya glif `text`) ke `page` dan kembalikan nama sumber dayanya serta
/// string glif untuk `Tj`.
pub fn embed(
    doc: &mut Document,
    page: ObjectId,
    font: usize,
    text: &str,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let data = load(font)?;
    let face = ttf_parser::Face::parse(&data, 0).map_err(|e| e.to_string())?;
    let unit = f64::from(face.units_per_em());
    let mut chars: Vec<(char, u16)> = Vec::new();
    for c in text.chars() {
        let gid = face
            .glyph_index(c)
            .ok_or_else(|| format!("Huruf “{c}” tidak ada di font {}", name(font)))?;
        if !chars.iter().any(|(k, _)| *k == c) {
            chars.push((c, gid.0));
        }
    }
    let old: Vec<u16> = std::iter::once(0)
        .chain(chars.iter().map(|(_, g)| *g))
        .collect();
    let mut map = GlyphRemapper::new_from_glyphs_sorted(&old);
    let subset = subsetter::subset(&data, 0, &map).map_err(|e| format!("Font: {e:?}"))?;
    let mut bytes = Vec::new();
    let mut w_array: Vec<Object> = Vec::new();
    let mut unicode = String::new();
    let mut seen: Vec<u16> = Vec::new();
    for c in text.chars() {
        let old_gid = chars.iter().find(|(k, _)| *k == c).map_or(0, |(_, g)| *g);
        let new = map.remap(old_gid);
        bytes.extend(new.to_be_bytes());
        if !seen.contains(&new) {
            seen.push(new);
            let advance = face
                .glyph_hor_advance(ttf_parser::GlyphId(old_gid))
                .unwrap_or(0);
            w_array.push(i64::from(new).into());
            w_array.push(vec![Object::Real((f64::from(advance) * 1000.0 / unit) as f32)].into());
            let mut utf16 = [0u16; 2];
            let hex: String = c
                .encode_utf16(&mut utf16)
                .iter()
                .map(|u| format!("{u:04X}"))
                .collect();
            unicode.push_str(&format!("<{new:04X}> <{hex}>\n"));
        }
    }
    let base = format!("PKSYS+{}", name(font).replace(' ', ""));
    let mut file = Stream::new(dictionary! { "Length1" => subset.len() as i64 }, subset);
    let _ = file.compress();
    let file = doc.add_object(file);
    let b = face.global_bounding_box();
    let scale = |v: i16| Object::Real((f64::from(v) * 1000.0 / unit) as f32);
    let descriptor = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => Object::Name(base.clone().into_bytes()),
        "Flags" => 4, "ItalicAngle" => 0, "StemV" => 80,
        "Ascent" => scale(face.ascender()), "Descent" => scale(face.descender()),
        "CapHeight" => scale(face.capital_height().unwrap_or(face.ascender())),
        "FontBBox" => vec![scale(b.x_min), scale(b.y_min), scale(b.x_max), scale(b.y_max)],
        "FontFile2" => file,
    });
    let cid = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2",
        "BaseFont" => Object::Name(base.clone().into_bytes()),
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"), "Supplement" => 0,
        },
        "FontDescriptor" => descriptor, "DW" => 1000,
        "W" => w_array, "CIDToGIDMap" => "Identity",
    });
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
         /CMapName /Adobe-Identity-UCS def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange\n\
         {} beginbfchar\n{unicode}endbfchar\nendcmap end end",
        seen.len()
    );
    let mut to_unicode = Stream::new(Dictionary::new(), cmap.into_bytes());
    let _ = to_unicode.compress();
    let to_unicode = doc.add_object(to_unicode);
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => Object::Name(base.into_bytes()),
        "Encoding" => "Identity-H", "DescendantFonts" => vec![cid.into()],
        "ToUnicode" => to_unicode,
    });
    let name = format!("PKSys{}", font_id.0);
    add_font(doc, page, &name, font_id)?;
    Ok((name.into_bytes(), bytes))
}

fn add_font(doc: &mut Document, page: ObjectId, name: &str, font: ObjectId) -> Result<(), String> {
    let owned = |doc: &Document, value: Option<Object>| -> Dictionary {
        value
            .and_then(|v| {
                doc.dereference(&v)
                    .ok()
                    .and_then(|(_, o)| o.as_dict().ok().cloned())
            })
            .unwrap_or_default()
    };
    let mut resources = owned(doc, edit::inherited(doc, page, b"Resources"));
    let mut fonts = owned(doc, resources.get(b"Font").ok().cloned());
    fonts.set(name, font);
    resources.set("Font", fonts);
    doc.get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .map_err(|e| e.to_string())?
        .set("Resources", resources);
    Ok(())
}
