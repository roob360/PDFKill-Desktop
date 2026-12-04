//! Tanda tangan dan paraf: digambar, diketik, atau dari berkas gambar; disimpan di pustaka
//! perangkat dan ditempel ke halaman sebagai markup `sign` (gambar PNG di `img`, ukuran `w`, `h`).
//! Bentuk simpan sama dengan aplikasi lama. Layar: desain bab 22 "Tanda tangan".

use std::io::Cursor;
use std::path::PathBuf;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use eframe::egui::{self, Pos2, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};

use crate::dialog::{self, Kind as Button, Size};
use crate::markup_view::MarkupTool;
use crate::takeoff::Point;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

const PREFIX: &str = "data:image/png;base64,";
pub const MAX_LIBRARY: usize = 20;
/// Batas data URL per gambar (skema aplikasi lama menerima sampai 900000).
const MAX_CHARS: usize = 400_000;
/// Lebar tanda tangan baru di halaman, satuan PDF.
const PLACE_WIDTH: f64 = 120.0;
const INK: [u8; 3] = [0x11, 0x11, 0x11];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Sig {
    pub name: String,
    pub png: String,
    pub w: f64,
    pub h: f64,
}

/// Gambar RGBA mentah.
pub struct Raster {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Raster {
    fn blank(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            rgba: vec![0; (w * h * 4) as usize],
        }
    }

    fn put(&mut self, x: i32, y: i32, alpha: u8) {
        if x < 0 || y < 0 || x as u32 >= self.w || y as u32 >= self.h {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        if alpha > self.rgba[i + 3] {
            self.rgba[i..i + 4].copy_from_slice(&[INK[0], INK[1], INK[2], alpha]);
        }
    }

    /// Potong ke kotak yang berisi tinta, dengan ruang `pad` piksel; `None` bila kosong.
    fn trim(&self, pad: u32) -> Option<Raster> {
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.rgba[((y * self.w + x) * 4 + 3) as usize] > 8 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
        if x1 < x0 {
            return None;
        }
        let (x0, y0) = (x0.saturating_sub(pad), y0.saturating_sub(pad));
        let (x1, y1) = ((x1 + pad).min(self.w - 1), (y1 + pad).min(self.h - 1));
        let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut out = Raster::blank(w, h);
        for y in 0..h {
            let from = (((y + y0) * self.w + x0) * 4) as usize;
            out.rgba[(y * w * 4) as usize..((y + 1) * w * 4) as usize]
                .copy_from_slice(&self.rgba[from..from + (w * 4) as usize]);
        }
        Some(out)
    }
}

/// Goresan tangan (titik kanvas) menjadi gambar bertinta hitam, tebal `width` piksel.
pub fn from_strokes(strokes: &[Vec<[f32; 2]>], canvas: [u32; 2], width: f32) -> Option<Raster> {
    let mut r = Raster::blank(canvas[0], canvas[1]);
    let radius = width / 2.0;
    for stroke in strokes {
        let single = [stroke.first().copied().unwrap_or([0.0; 2]); 2];
        let pairs: Vec<_> = if stroke.len() == 1 {
            vec![&single[..]]
        } else {
            stroke.windows(2).collect()
        };
        for seg in pairs {
            let (a, b) = (seg[0], seg[1]);
            let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) * 2.0).ceil().max(1.0) as i32;
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let (cx, cy) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                let reach = radius.ceil() as i32 + 1;
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let (px, py) = (cx.floor() as i32 + dx, cy.floor() as i32 + dy);
                        let d = ((px as f32 + 0.5 - cx).hypot(py as f32 + 0.5 - cy) - radius)
                            .clamp(-0.5, 0.5);
                        let alpha = ((0.5 - d) * 255.0) as u8;
                        if alpha > 0 {
                            r.put(px, py, alpha);
                        }
                    }
                }
            }
        }
    }
    r.trim(4)
}

/// Teks diketik menjadi gambar miring (kesan tulisan tangan). `None` bila kosong.
pub fn from_text(text: &str) -> Option<Raster> {
    let fonts = egui::FontDefinitions::default();
    let data = fonts.font_data.get("Ubuntu-Light")?;
    let font = FontRef::try_from_slice((*data.font).as_ref()).ok()?;
    let scale = PxScale::from(72.0);
    let scaled = font.as_scaled(scale);
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let width: f32 = text
        .chars()
        .map(|c| scaled.h_advance(scaled.glyph_id(c)))
        .sum();
    let (w, h) = (width.ceil() as u32 + 80, 130);
    let mut r = Raster::blank(w, h);
    let baseline = 90.0;
    let mut x = 20.0;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(x, baseline));
        x += scaled.h_advance(id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, cover| {
                let (px, py) = (
                    bounds.min.x as i32 + gx as i32,
                    bounds.min.y as i32 + gy as i32,
                );
                // Miring ke kanan makin ke atas.
                r.put(
                    px + ((baseline - py as f32) * 0.25) as i32,
                    py,
                    (cover * 255.0) as u8,
                );
            });
        }
    }
    r.trim(4)
}

/// Gambar dari berkas PNG atau JPG: putih jadi bening agar tinta saja yang tertinggal.
pub fn from_image_bytes(bytes: &[u8]) -> Result<Raster, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|_| "Gambar tidak terbaca (pakai PNG)".to_owned())?;
    let mut img = img.to_rgba8();
    for p in img.pixels_mut() {
        if p[3] == 255 {
            let lum =
                (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
            *p = image::Rgba([INK[0], INK[1], INK[2], (255 - lum.min(255)) as u8]);
        }
    }
    let raster = Raster {
        w: img.width(),
        h: img.height(),
        rgba: img.into_raw(),
    };
    raster.trim(2).ok_or_else(|| "Gambar kosong".to_owned())
}

/// Tanda tangan dari berkas gambar (untuk perintah CLI dan MCP).
pub fn from_file(path: &std::path::Path) -> Result<Sig, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Berkas tidak terbaca: {e}"))?;
    let raster = from_image_bytes(&bytes)?;
    let (png, w, h) = to_data_url(&raster)?;
    Ok(Sig {
        name: String::new(),
        png,
        w: f64::from(w),
        h: f64::from(h),
    })
}

/// PNG berbentuk data URL; diperkecil bertahap sampai muat batas.
pub fn to_data_url(raster: &Raster) -> Result<(String, u32, u32), String> {
    let mut img = image::RgbaImage::from_raw(raster.w, raster.h, raster.rgba.clone())
        .ok_or("Gambar rusak")?;
    for _ in 0..6 {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img.clone())
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let url = format!("{PREFIX}{}", STANDARD.encode(&png));
        if url.len() <= MAX_CHARS {
            return Ok((url, img.width(), img.height()));
        }
        img = image::imageops::resize(
            &img,
            img.width() * 3 / 4,
            img.height() * 3 / 4,
            image::imageops::FilterType::Triangle,
        );
    }
    Err("Gambar terlalu besar untuk disimpan".into())
}

/// Piksel dari data URL; `None` bila bukan PNG yang sah.
pub fn decode_url(url: &str) -> Option<egui::ColorImage> {
    let bytes = STANDARD.decode(url.strip_prefix(PREFIX)?).ok()?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}

fn library_file() -> Option<PathBuf> {
    let base = (!cfg!(test))
        .then(|| std::env::var_os("LOCALAPPDATA"))
        .flatten()?;
    Some(
        PathBuf::from(base)
            .join("PDFKill-Rust")
            .join("tanda-tangan.json"),
    )
}

pub fn load_library() -> Vec<Sig> {
    let list: Vec<Sig> = library_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    list.into_iter()
        .filter(|s| s.png.starts_with(PREFIX) && s.w > 0.0 && s.h > 0.0)
        .take(MAX_LIBRARY)
        .collect()
}

fn save_library(list: &[Sig]) {
    let Some(file) = library_file() else { return };
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if let Ok(text) = serde_json::to_string(list) {
        let _ = std::fs::write(file, text);
    }
}

/// Tambah di depan; yang terlama dibuang bila penuh.
pub fn add_to_library(list: &mut Vec<Sig>, sig: Sig) {
    list.insert(0, sig);
    list.truncate(MAX_LIBRARY);
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Draw,
    Type,
    File,
}

pub struct SignForm {
    tab: Tab,
    strokes: Vec<Vec<[f32; 2]>>,
    typed: String,
    imported: Option<Raster>,
    library: Vec<Sig>,
    /// Tekstur thumbnail pustaka, sejajar dengan `library`.
    thumbs: Vec<Option<egui::TextureHandle>>,
    message: String,
}

const CANVAS: Vec2 = Vec2::new(392.0, 130.0);

impl SignForm {
    fn current(&self) -> Option<Raster> {
        match self.tab {
            Tab::Draw => from_strokes(&self.strokes, [CANVAS.x as u32, CANVAS.y as u32], 2.5),
            Tab::Type => from_text(&self.typed),
            Tab::File => self.imported.as_ref().map(|r| Raster {
                w: r.w,
                h: r.h,
                rgba: r.rgba.clone(),
            }),
        }
    }
}

impl Viewer {
    pub(crate) fn open_sign(&mut self) {
        self.open_sign_with(load_library());
    }

    fn open_sign_with(&mut self, library: Vec<Sig>) {
        self.open_app_form(crate::app_extra::AppForm::Sign(Box::new(SignForm {
            tab: Tab::Draw,
            strokes: Vec::new(),
            typed: String::new(),
            imported: None,
            library,
            thumbs: Vec::new(),
            message: String::new(),
        })));
    }

    /// Siapkan `sig` agar bisa ditempel dengan satu klik di halaman.
    fn arm_sign(&mut self, sig: Sig) {
        self.markup_state.pending_sign = Some(sig);
        self.set_markup_tool(MarkupTool::Sign);
        self.toast("Klik di halaman untuk menempel tanda tangan".into(), true);
    }

    pub(crate) fn sign_form(&mut self, ctx: &egui::Context, form: &mut SignForm) -> bool {
        let (mut close, mut place) = (false, false);
        let mut picked: Option<usize> = None;
        let mut removed: Option<usize> = None;
        let response = dialog::show(ctx, "tanda-tangan", Size::Medium, "Tanda tangan", |ui| {
            let before = form.tab;
            dialog::choices(
                ui,
                &mut form.tab,
                &[
                    (Tab::Draw, "Gambar"),
                    (Tab::Type, "Ketik"),
                    (Tab::File, "Dari berkas"),
                ],
            );
            if before != form.tab {
                form.message.clear();
            }
            match form.tab {
                Tab::Draw => {
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), CANVAS.y),
                        Sense::drag(),
                    );
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 8.0, egui::Color32::WHITE);
                    painter.rect_stroke(
                        rect,
                        8.0,
                        Stroke::new(1.0, egui::Color32::from_gray(0xd8)),
                        egui::StrokeKind::Inside,
                    );
                    if let Some(p) = response.interact_pointer_pos() {
                        let at = [p.x - rect.min.x, p.y - rect.min.y];
                        if response.drag_started() {
                            form.strokes.push(vec![at]);
                        } else if let Some(s) = form.strokes.last_mut()
                            && response.dragged()
                        {
                            s.push(at);
                        }
                    }
                    for s in &form.strokes {
                        let pts: Vec<Pos2> =
                            s.iter().map(|p| rect.min + Vec2::new(p[0], p[1])).collect();
                        painter.add(egui::Shape::line(
                            pts,
                            Stroke::new(2.5, egui::Color32::from_rgb(0x11, 0x11, 0x11)),
                        ));
                    }
                    if !form.strokes.is_empty()
                        && dialog::button(ui, Button::Text, "Hapus gambar").clicked()
                    {
                        form.strokes.clear();
                    }
                }
                Tab::Type => {
                    dialog::wide_field(ui, &mut form.typed, "Ketik nama atau paraf");
                    if let Some(r) = from_text(&form.typed)
                        && let Some(img) = to_color(&r)
                    {
                        let tex = ctx.load_texture("sign-ketik", img, egui::TextureOptions::LINEAR);
                        let size = fit(r.w as f32, r.h as f32, CANVAS.x, 60.0);
                        ui.add(egui::Image::new((tex.id(), size)).tint(egui::Color32::BLACK));
                    }
                }
                Tab::File => {
                    if dialog::wide_button(ui, Button::Plain, "Pilih gambar…", ui.available_width())
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("Gambar", &["png", "jpg", "jpeg"])
                            .pick_file()
                    {
                        match std::fs::read(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|b| from_image_bytes(&b))
                        {
                            Ok(r) => {
                                form.imported = Some(r);
                                form.message.clear();
                            }
                            Err(e) => form.message = e,
                        }
                    }
                    if let Some(r) = &form.imported {
                        dialog::caption(ui, &format!("Gambar {}×{} siap.", r.w, r.h));
                    }
                }
            }
            dialog::caption(
                ui,
                "Latar putih dihapus otomatis untuk gambar PNG atau JPG.",
            );
            if !form.message.is_empty() {
                dialog::error(ui, &form.message);
            }
            if !form.library.is_empty() {
                dialog::caption(ui, "Pustaka: klik untuk memakai, × untuk menghapus");
                form.thumbs.resize_with(form.library.len(), || None);
                for (i, s) in form.library.iter().enumerate() {
                    if form.thumbs[i].is_none()
                        && let Some(img) = decode_url(&s.png)
                    {
                        form.thumbs[i] = Some(ctx.load_texture(
                            format!("pustaka-{i}-{}", s.png.len()),
                            img,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
                let t = palette(ui.ctx());
                let row = egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true);
                ui.with_layout(row, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(tokens::SPACE_2);
                    for (i, s) in form.library.iter().enumerate() {
                        let (rect, card) =
                            ui.allocate_exact_size(Vec2::new(116.0, 84.0), Sense::click());
                        let hover = card.hovered();
                        ui.painter().rect(
                            rect,
                            10.0,
                            color(t.surface_2),
                            Stroke::new(1.0, color(if hover { t.accent } else { t.line })),
                            egui::StrokeKind::Inside,
                        );
                        let area = rect
                            .shrink2(Vec2::new(10.0, 8.0))
                            .with_max_y(rect.bottom() - 22.0);
                        if let Some(tex) = &form.thumbs[i] {
                            let size = fit(s.w as f32, s.h as f32, area.width(), area.height());
                            let uv = egui::Rect::from_min_max(
                                egui::pos2(0.0, 0.0),
                                egui::pos2(1.0, 1.0),
                            );
                            ui.painter().image(
                                tex.id(),
                                egui::Rect::from_center_size(area.center(), size),
                                uv,
                                color(t.text),
                            );
                        }
                        let name = theme::ellipsize(ui.ctx(), &s.name, theme::body(12.0), 100.0);
                        ui.painter().text(
                            egui::pos2(rect.center().x, rect.bottom() - 11.0),
                            egui::Align2::CENTER_CENTER,
                            name,
                            theme::body(12.0),
                            color(t.text_2),
                        );
                        let cross = egui::Rect::from_center_size(
                            rect.right_top() + Vec2::new(-14.0, 14.0),
                            Vec2::splat(22.0),
                        );
                        let over_cross = ui
                            .input(|i| i.pointer.hover_pos())
                            .is_some_and(|p| cross.contains(p));
                        if hover {
                            let fill = if over_cross { t.danger } else { t.text_2 };
                            ui.painter().circle_filled(cross.center(), 9.0, color(fill));
                            let k = 3.5;
                            let c = cross.center();
                            let stroke = Stroke::new(1.6, egui::Color32::WHITE);
                            ui.painter()
                                .line_segment([c + Vec2::new(-k, -k), c + Vec2::new(k, k)], stroke);
                            ui.painter()
                                .line_segment([c + Vec2::new(-k, k), c + Vec2::new(k, -k)], stroke);
                        }
                        if card.clicked() {
                            if over_cross {
                                removed = Some(i);
                            } else {
                                picked = Some(i);
                            }
                        }
                    }
                });
            }
            let (no, yes) = dialog::actions(ui, "Batal", ("Tempel di halaman", true));
            close = no;
            place = yes;
        });
        if let Some(i) = removed {
            let gone = form.library.remove(i);
            form.thumbs.clear();
            save_library(&form.library);
            self.toast(format!("\"{}\" dihapus dari pustaka", gone.name), false);
        }
        if let Some(i) = picked {
            let sig = form.library[i].clone();
            self.arm_sign(sig);
            return false;
        }
        if place {
            match form
                .current()
                .ok_or("Belum ada tanda tangan".to_owned())
                .and_then(|r| to_data_url(&r))
            {
                Ok((png, w, h)) => {
                    // Yang ditempel ikut tersimpan di pustaka (kecuali sudah ada).
                    let name = format!("Tanda tangan {}", form.library.len() + 1);
                    let sig = Sig {
                        name,
                        png,
                        w: f64::from(w),
                        h: f64::from(h),
                    };
                    if !form.library.iter().any(|s| s.png == sig.png) {
                        add_to_library(&mut form.library, sig.clone());
                        save_library(&form.library);
                    }
                    self.arm_sign(sig);
                    return false;
                }
                Err(e) => form.message = e,
            }
        }
        !(close || response.should_close())
    }

    /// Tempel `sig` (titik tengah `at`) di halaman; lebar `PLACE_WIDTH`.
    pub(crate) fn place_sign(&mut self, page: usize, at: Point) {
        let Some(sig) = self.markup_state.pending_sign.clone() else {
            return;
        };
        let w = PLACE_WIDTH;
        let h = w * sig.h / sig.w;
        let placed = self.project.as_mut().and_then(|project| {
            project
                .markup
                .add_sign(page, [at[0] - w / 2.0, at[1] - h / 2.0], &sig.png, w, h)
        });
        if let Some(id) = placed {
            // Langsung terpilih: seret untuk memindah, tarik sudut untuk ukuran, Enter selesai.
            self.markup_state.tool = Some(MarkupTool::Select);
            self.markup_state.selected = Some(id);
            self.toast(
                "Seret untuk memindah, tarik sudut untuk ukuran, Enter selesai".into(),
                true,
            );
        }
    }
}

fn to_color(r: &Raster) -> Option<egui::ColorImage> {
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [r.w as usize, r.h as usize],
        &r.rgba,
    ))
}

fn fit(w: f32, h: f32, max_w: f32, max_h: f32) -> Vec2 {
    let k = (max_w / w).min(max_h / h).min(1.0);
    Vec2::new(w * k, h * k)
}

/// Untuk foto tampilan: dialog dengan pustaka contoh.
#[cfg(test)]
impl Viewer {
    pub(crate) fn open_sign_demo(&mut self) {
        let wave = |k: f32| -> Vec<[f32; 2]> {
            (0..80)
                .map(|i| {
                    let x = i as f32 * 4.0;
                    [x + 8.0, 60.0 + (x * 0.06 * k).sin() * 26.0 - x * 0.05]
                })
                .collect()
        };
        let library = ["Tanda tangan utama", "Paraf", "Tanda tangan formal"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let raster = from_strokes(&[wave(1.0 + i as f32)], [392, 130], 2.5).unwrap();
                let (png, w, h) = to_data_url(&raster).unwrap();
                Sig {
                    name: (*name).to_owned(),
                    png,
                    w: f64::from(w),
                    h: f64::from(h),
                }
            })
            .collect();
        self.open_sign_with(library);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_become_trimmed_png_that_decodes_back() {
        let stroke = vec![[10.0, 10.0], [60.0, 40.0], [100.0, 12.0]];
        let r = from_strokes(&[stroke], [392, 130], 2.5).unwrap();
        assert!(
            r.w > 90 && r.w < 110 && r.h > 30 && r.h < 45,
            "{}x{}",
            r.w,
            r.h
        );
        let (url, w, h) = to_data_url(&r).unwrap();
        assert!(url.starts_with(PREFIX) && (w, h) == (r.w, r.h));
        let back = decode_url(&url).unwrap();
        assert_eq!(back.size, [r.w as usize, r.h as usize]);
        assert!(from_strokes(&[], [392, 130], 2.5).is_none());
        assert!(decode_url("data:image/png;base64,@@@").is_none());
    }

    #[test]
    fn typed_text_renders_and_library_is_capped() {
        let r = from_text("RB").unwrap();
        assert!(r.w > 20 && r.h > 20);
        assert!(from_text("  ").is_none());
        let mut list = Vec::new();
        for i in 0..25 {
            add_to_library(
                &mut list,
                Sig {
                    name: i.to_string(),
                    png: PREFIX.into(),
                    w: 1.0,
                    h: 1.0,
                },
            );
        }
        assert_eq!((list.len(), list[0].name.as_str()), (MAX_LIBRARY, "24"));
    }
}
