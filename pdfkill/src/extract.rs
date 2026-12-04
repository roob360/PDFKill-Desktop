//! Ambil garis vektor dan teks beserta posisinya dari halaman.
//! Koordinat: satuan PDF, asal kiri atas, sudah mengikuti putaran halaman.
//! Aturan geometri berasal dari `PDFKill/src/pdf/snap.js` (`extractGeometry`), dengan beda:
//! batas ruas jauh lebih tinggi dan ruas sepanjang nol dibuang.

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use hayro::kurbo::{Affine, BezPath, PathEl, Point, Rect};

/// Batas pengaman untuk gambar CAD sangat padat.
/// Aplikasi lama berhenti di 400.000 sehingga snap tidak lengkap pada gambar padat.
const MAX_SEGS: usize = 3_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Char {
    pub text: String,
    /// Titik awal pada garis dasar.
    pub origin: Point,
    /// Titik akhir pada garis dasar (awal + lebar maju).
    pub end: Point,
    /// Tinggi em.
    pub size: f64,
}

#[derive(Default)]
pub struct Content {
    pub verts: Vec<Point>,
    pub segs: Vec<[Point; 2]>,
    pub chars: Vec<Char>,
    /// Kotak gambar raster di halaman, urut gambar (yang terakhir paling atas).
    pub images: Vec<[f64; 4]>,
    /// Awal (sudut, ruas) jalur terakhir.
    last_path: (usize, usize),
}

impl Content {
    /// `hayro` mengirim jalur "isi + garis" dua kali; salinan yang sama persis dibuang.
    fn path(&mut self, path: impl Iterator<Item = PathEl>, transform: Affine) {
        let (vert, seg) = (self.verts.len(), self.segs.len());
        self.append(path, transform);
        let (last_vert, last_seg) = self.last_path;
        if self.verts[last_vert..vert] == self.verts[vert..]
            && self.segs[last_seg..seg] == self.segs[seg..]
        {
            self.verts.truncate(vert);
            self.segs.truncate(seg);
        } else {
            self.last_path = (vert, seg);
        }
    }

    fn append(&mut self, path: impl Iterator<Item = PathEl>, transform: Affine) {
        let mut current = None;
        let mut start = None;
        for element in path {
            if self.segs.len() >= MAX_SEGS {
                return;
            }
            match element {
                PathEl::MoveTo(p) => {
                    let p = transform * p;
                    self.verts.push(p);
                    current = Some(p);
                    start = Some(p);
                }
                PathEl::LineTo(p) => {
                    let p = transform * p;
                    if let Some(c) = current.filter(|&c| c != p) {
                        self.segs.push([c, p]);
                    }
                    self.verts.push(p);
                    current = Some(p);
                }
                // Kurva hanya menyumbang titik ujung.
                PathEl::CurveTo(_, _, p) | PathEl::QuadTo(_, p) => {
                    let p = transform * p;
                    self.verts.push(p);
                    current = Some(p);
                }
                PathEl::ClosePath => {
                    if let (Some(c), Some(s)) = (current, start)
                        && c != s
                    {
                        self.segs.push([c, s]);
                    }
                    current = start;
                }
            }
        }
    }
}

impl<'a> Device<'a> for Content {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, _: &DrawMode) {
        self.path(path.iter(), props.transform);
    }

    fn draw_rect(&mut self, r: &Rect, props: DrawProps<'a>, _: &DrawMode) {
        let corners = [
            PathEl::MoveTo(Point::new(r.x0, r.y0)),
            PathEl::LineTo(Point::new(r.x1, r.y0)),
            PathEl::LineTo(Point::new(r.x1, r.y1)),
            PathEl::LineTo(Point::new(r.x0, r.y1)),
            PathEl::ClosePath,
        ];
        self.path(corners.into_iter(), props.transform);
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => continue,
            };
            let advance = match &**glyph {
                Glyph::Outline(g) => g.advance_width(),
                Glyph::Type3(g) => g.advance_width(),
            }
            .unwrap_or(500.0) as f64;
            let t = props.transform * glyph.transform();
            let origin = t * Point::ZERO;
            self.chars.push(Char {
                text,
                origin,
                end: t * Point::new(advance, 0.0),
                size: (t * Point::new(0.0, 1000.0)).distance(origin),
            });
        }
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        // Ruang gambar = piksel gambar; kotaknya adalah sudut-sudut yang ditransformasi.
        let (w, h) = (f64::from(image.width()), f64::from(image.height()));
        let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]
            .map(|(x, y)| props.transform * Point::new(x, y));
        let b = corners
            .iter()
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
                [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]
            });
        if matches!(image, Image::Raster(_)) && b[2] - b[0] > 2.0 && b[3] - b[1] > 2.0 {
            self.images.push(b);
        }
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

pub fn page_content<'a>(
    page: &'a Page<'a>,
    cache: &InterpreterCache<'a>,
    settings: &InterpreterSettings,
) -> Content {
    let (w, h) = page.render_dimensions();
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, w as f64, h as f64),
        cache,
        page.xref(),
        settings.clone(),
    );
    let mut content = Content::default();
    interpret_page(page, &mut context, &mut content);
    content
}

/// Teks halaman menurut urutan gambar. Spasi dan baris baru disisipkan dari jarak antar huruf.
/// `map[i]` = indeks huruf asal untuk karakter ke-i (`None` bila sisipan).
pub fn plain_text(chars: &[Char]) -> (Vec<char>, Vec<Option<usize>>) {
    let mut text = Vec::new();
    let mut map = Vec::new();
    let mut previous: Option<&Char> = None;
    for (index, c) in chars.iter().enumerate() {
        if let Some(p) = previous {
            let size = p.size.max(c.size).max(0.1);
            let along = p.end - p.origin;
            let (ux, uy) = if along.hypot() > 1e-6 {
                (along.x / along.hypot(), along.y / along.hypot())
            } else {
                (1.0, 0.0)
            };
            let step = c.origin - p.end;
            let gap = step.x * ux + step.y * uy;
            let off = (step.y * ux - step.x * uy).abs();
            let separator = if off > size * 0.5 || gap < -size {
                Some('\n')
            } else if gap > size * 0.2 && !p.text.ends_with(' ') && c.text != " " {
                Some(' ')
            } else {
                None
            };
            if let Some(s) = separator {
                text.push(s);
                map.push(None);
            }
        }
        for ch in c.text.chars() {
            text.push(ch);
            map.push(Some(index));
        }
        previous = Some(c);
    }
    (text, map)
}

fn fold(c: char) -> char {
    if c == '\n' {
        ' '
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

/// Cari tanpa membedakan huruf besar. Hasil: kotak (searah sumbu) tiap temuan.
pub fn find(chars: &[Char], query: &str) -> Vec<Rect> {
    let needle: Vec<char> = query.chars().map(fold).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let (text, map) = plain_text(chars);
    let text: Vec<char> = text.into_iter().map(fold).collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at + needle.len() <= text.len() {
        if text[at..at + needle.len()] != needle[..] {
            at += 1;
            continue;
        }
        let bounds = map[at..at + needle.len()]
            .iter()
            .flatten()
            .map(|&i| char_box(&chars[i]))
            .reduce(|a, b| a.union(b));
        found.extend(bounds);
        at += needle.len();
    }
    found
}

/// Kotak huruf: dari sedikit di bawah garis dasar sampai 0,8 em di atasnya, mengikuti arah teks.
fn char_box(c: &Char) -> Rect {
    let along = c.end - c.origin;
    let length = along.hypot();
    let up = if length > 1e-6 {
        hayro::kurbo::Vec2::new(along.y / length, -along.x / length) * c.size
    } else {
        hayro::kurbo::Vec2::new(0.0, -c.size)
    };
    Rect::from_points(c.origin - up * 0.2, c.end - up * 0.2)
        .union(Rect::from_points(c.origin + up * 0.8, c.end + up * 0.8))
}

/// Kotak tiap baris dari huruf-huruf yang dipilih: [x0, y0, x1, y1], koordinat tampilan.
/// Huruf sebaris (garis dasar berdekatan) digabung; spasi di ujung baris tidak ikut.
/// Huruf terdekat dengan titik `p` (titik tengah garis dasar yang dinaikkan setengah huruf).
fn nearest(chars: &[Char], p: [f64; 2]) -> Option<usize> {
    chars
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.text.is_empty())
        .map(|(i, c)| {
            let x = (c.origin.x + c.end.x) / 2.0;
            let y = c.origin.y - c.size * 0.3;
            // Baris lebih menentukan daripada jarak mendatar, seperti penyorotan di pengolah kata.
            (i, (x - p[0]).powi(2) + ((y - p[1]) * 4.0).powi(2))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Pilihan mengikuti aliran teks dari titik `a` ke titik `b` (urutan baca di berkas):
/// teksnya dan kotak baris yang tersorot. Seretan ke belakang sama dengan ke depan.
pub fn flow_between(chars: &[Char], a: [f64; 2], b: [f64; 2]) -> (String, Vec<[f64; 4]>) {
    let (Some(i), Some(j)) = (nearest(chars, a), nearest(chars, b)) else {
        return (String::new(), Vec::new());
    };
    let slice = &chars[i.min(j)..=i.max(j)];
    let (text, _) = plain_text(slice);
    (text.into_iter().collect(), line_boxes(slice))
}

pub fn line_boxes(chars: &[Char]) -> Vec<[f64; 4]> {
    let mut letters: Vec<&Char> = chars.iter().filter(|c| !c.text.trim().is_empty()).collect();
    letters.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    let mut lines: Vec<(f64, f64, f64, f64)> = Vec::new(); // (garis dasar, ukuran, kiri, kanan)
    for c in letters {
        let (left, right) = (c.origin.x.min(c.end.x), c.origin.x.max(c.end.x));
        match lines.last_mut() {
            Some(line) if (c.origin.y - line.0).abs() <= c.size * 0.5 => {
                line.1 = line.1.max(c.size);
                line.2 = line.2.min(left);
                line.3 = line.3.max(right);
            }
            _ => lines.push((c.origin.y, c.size, left, right)),
        }
    }
    lines
        .into_iter()
        .map(|(base, size, left, right)| [left, base - size * 0.85, right, base + size * 0.25])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f64, y: f64) -> Vec<Char> {
        text.chars()
            .enumerate()
            .map(|(i, c)| Char {
                text: c.to_string(),
                origin: Point::new(x + i as f64 * 6.0, y),
                end: Point::new(x + (i + 1) as f64 * 6.0, y),
                size: 10.0,
            })
            .collect()
    }

    #[test]
    fn spaces_and_lines_are_inserted() {
        let chars = [
            word("balok", 0.0, 10.0),
            word("B1", 36.0, 10.0),
            word("kolom", 0.0, 30.0),
        ]
        .concat();
        let (text, _) = plain_text(&chars);
        assert_eq!(text.iter().collect::<String>(), "balok B1\nkolom");
    }

    #[test]
    fn search_ignores_case_and_returns_box() {
        let chars = [word("Balok", 0.0, 10.0), word("B1", 36.0, 10.0)].concat();
        let hits = find(&chars, "LOK b1");
        assert_eq!(hits, vec![Rect::new(12.0, 2.0, 48.0, 12.0)]);
        assert!(find(&chars, "pelat").is_empty());
        assert!(find(&chars, "").is_empty());
    }

    #[test]
    fn repeated_path_is_stored_once() {
        let mut content = Content::default();
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 0.0));
        content.path(path.iter(), Affine::IDENTITY);
        content.path(path.iter(), Affine::IDENTITY);
        content.path(path.iter(), Affine::translate((0.0, 5.0)));
        assert_eq!((content.verts.len(), content.segs.len()), (4, 2));
    }

    #[test]
    fn closed_path_gives_four_segments() {
        let mut content = Content::default();
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 0.0));
        path.line_to((10.0, 5.0));
        path.line_to((0.0, 5.0));
        path.close_path();
        content.path(path.iter(), Affine::translate((1.0, 2.0)));
        assert_eq!(content.segs.len(), 4);
        assert_eq!(
            content.segs[3],
            [Point::new(1.0, 7.0), Point::new(1.0, 2.0)]
        );
        assert_eq!(content.verts.len(), 4);

        // Menutup jalur yang sudah kembali ke awal tidak menambah ruas nol.
        let mut closed = Content::default();
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((3.0, 0.0));
        path.line_to((0.0, 0.0));
        path.close_path();
        closed.path(path.iter(), Affine::IDENTITY);
        assert_eq!(closed.segs.len(), 2);
    }
}

#[cfg(test)]
mod flow_tests {
    use super::*;

    fn line(text: &str, y: f64) -> Vec<Char> {
        text.chars()
            .enumerate()
            .map(|(i, c)| Char {
                text: c.to_string(),
                origin: Point::new(i as f64 * 6.0, y),
                end: Point::new((i + 1) as f64 * 6.0, y),
                size: 10.0,
            })
            .collect()
    }

    #[test]
    fn flow_follows_reading_order_not_a_box() {
        let chars = [line("abcdef", 10.0), line("ghijkl", 30.0)].concat();
        // Dari "d" di baris 1 ke "h" di baris 2: sisa baris 1 lalu awal baris 2, bukan kotak.
        let (text, boxes) = flow_between(&chars, [21.0, 7.0], [9.0, 27.0]);
        assert_eq!(text, "def\ngh");
        assert_eq!(boxes.len(), 2);
        // Ke belakang sama saja.
        let back = flow_between(&chars, [9.0, 27.0], [21.0, 7.0]);
        assert_eq!(back.0, "def\ngh");
    }
}
