//! Tumpuk halaman berkas lain di atas halaman aktif: bandingkan revisi (merah = hanya di
//! revisi baru, sian = hanya di revisi lama, hitam = sama) atau overlay disiplin. Geseran
//! diatur sendiri; takeoff revisi lama bisa dibawa ke halaman ini.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use eframe::egui::{self, Align2, Color32, ColorImage, Key, Painter, Rect, Ui, pos2};
use hayro::RenderCache;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;

use crate::project::Opened;
use crate::render::{Region, render_region};
use crate::takeoff::{Data, Takeoff};
use crate::viewer::Viewer;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Overlay {
    Compare,
    Discipline,
}

/// (halaman aktif, halaman lain, geseran x, geseran y)
type Wanted = (usize, usize, i32, i32);

pub struct Stack {
    pub kind: Overlay,
    name: String,
    other: Arc<Vec<u8>>,
    other_pages: usize,
    /// Takeoff revisi lama, bila berkasnya `.pkp`.
    takeoff: Option<Data>,
    pub other_page: usize,
    /// Geseran halaman lain dalam satuan PDF.
    pub shift: (i32, i32),
    shown: Option<(Wanted, egui::TextureHandle)>,
    pending: Option<(Wanted, Receiver<Option<ColorImage>>)>,
}

/// Terang piksel 0..255.
fn light(p: &[u8]) -> u8 {
    ((u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000) as u8
}

/// Warna gabungan dari terang halaman aktif dan halaman lain.
pub fn mix(kind: Overlay, new: u8, old: u8) -> [u8; 3] {
    match kind {
        // Hanya di baru = merah, hanya di lama = sian, di keduanya = hitam.
        Overlay::Compare => [old, new, new],
        // Disiplin lain diwarnai biru di atas gambar aktif.
        Overlay::Discipline => {
            let ink = 255 - old;
            [new.saturating_sub(ink), new.saturating_sub(ink / 2), new]
        }
    }
}

type Gray = (Vec<u8>, usize, usize);

fn render_gray(bytes: &Arc<Vec<u8>>, page: usize, scale: f32) -> Option<Gray> {
    let pdf = Pdf::new(bytes.clone()).ok()?;
    let page = pdf.pages().get(page)?;
    let (w, h) = page.render_dimensions();
    let region = Region {
        x: 0,
        y: 0,
        w: (w * scale).floor().max(1.0) as u16,
        h: (h * scale).floor().max(1.0) as u16,
    };
    let cache = RenderCache::new();
    let image = render_region(page, &cache, &InterpreterSettings::default(), scale, region).ok()?;
    let gray = image
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| light(p))
        .collect();
    Some((gray, region.w as usize, region.h as usize))
}

fn composite(kind: Overlay, new: &Gray, old: &Gray, dx: i64, dy: i64) -> ColorImage {
    let (pixels, width, height) = new;
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..*height {
        for x in 0..*width {
            let (ox, oy) = (x as i64 - dx, y as i64 - dy);
            let inside = ox >= 0 && oy >= 0 && (ox as usize) < old.1 && (oy as usize) < old.2;
            let behind = if inside {
                old.0[oy as usize * old.1 + ox as usize]
            } else {
                255
            };
            let [r, g, b] = mix(kind, pixels[y * width + x], behind);
            out.extend_from_slice(&[r, g, b, 255]);
        }
    }
    ColorImage::from_rgba_unmultiplied([*width, *height], &out)
}

/// Salin takeoff halaman `from` revisi lama ke halaman `to`, digeser (dx, dy). Item
/// bernama dan berjenis sama dipakai kembali. Mengembalikan jumlah ukuran.
pub fn carry(target: &mut Takeoff, old: &Data, from: usize, to: usize, dx: f64, dy: f64) -> usize {
    let mut made = std::collections::HashMap::new();
    let mut count = 0;
    for m in old.measures.iter().filter(|m| m.page == from) {
        let Some(source) = old.items.iter().find(|i| i.id == m.item_id) else {
            continue;
        };
        let id = *made.entry(source.id).or_insert_with(|| {
            let same = target.data.items.iter().find(|i| {
                i.kind == source.kind
                    && i.name.trim().to_lowercase() == source.name.trim().to_lowercase()
            });
            if let Some(item) = same {
                return item.id;
            }
            let id = target.add_item(source.kind);
            target.update_item(id, |item| {
                *item = crate::takeoff::Item {
                    id,
                    group_id: item.group_id,
                    ..source.clone()
                };
            });
            id
        });
        let pts = m.pts.iter().map(|p| [p[0] + dx, p[1] + dy]).collect();
        let Some(new) = target.add_measure(id, to, pts, m.deduct) else {
            continue;
        };
        let (height, depth, extra) = (m.height, m.depth, m.extra.clone());
        if height.is_some() || depth.is_some() || !extra.is_empty() {
            target.edit_measure(new, |copy| {
                copy.height = height;
                copy.depth = depth;
                copy.extra = extra;
            });
        }
        count += 1;
    }
    // Skala ikut bila halaman tujuan belum punya.
    if target.scale_of(to).is_none()
        && let Some(&scale) = old.scales.get(&from.to_string())
    {
        let mut scales = target.data.scales.clone();
        scales.insert(to.to_string(), scale);
        target.data.scales = scales;
        target.revision += 1;
    }
    count
}

impl Viewer {
    pub(crate) fn open_overlay(&mut self, kind: Overlay, path: &Path) -> Result<(), String> {
        let current = self.page_at(self.center.1);
        let other = Opened::load(path)?;
        let pdf = Pdf::new(other.pdf.clone()).map_err(|_| "PDF itu tidak terbaca".to_owned())?;
        let pages = pdf.pages().len();
        if pages == 0 {
            return Err("PDF itu tidak punya halaman".into());
        }
        let takeoff = (!other.takeoff.data.measures.is_empty()).then(|| other.takeoff.data.clone());
        self.overlay = Some(Box::new(Stack {
            kind,
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            other_page: current.min(pages - 1),
            other_pages: pages,
            other: other.pdf,
            takeoff,
            shift: (0, 0),
            shown: None,
            pending: None,
        }));
        Ok(())
    }

    pub(crate) fn ask_overlay(&mut self, kind: Overlay) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF atau proyek PDFKill", &["pdf", "pkp"])
            .pick_file()
        else {
            return;
        };
        if let Err(error) = self.open_overlay(kind, &path) {
            self.toast(error, false);
        }
    }

    /// Gambar tumpukan di atas halaman aktif; disusun di utas lain agar jendela tidak macet.
    pub(crate) fn draw_overlay(
        &mut self,
        ctx: &egui::Context,
        painter: &Painter,
        page: usize,
        area: Rect,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let current = project.pdf.clone();
        let size = self.sizes[page];
        let Some(stack) = &mut self.overlay else {
            return;
        };
        let wanted = (page, stack.other_page, stack.shift.0, stack.shift.1);
        if let Some((job, receiver)) = &stack.pending
            && let Ok(image) = receiver.try_recv()
        {
            let job = *job;
            stack.pending = None;
            if let Some(image) = image {
                let texture = ctx.load_texture("tumpukan", image, egui::TextureOptions::LINEAR);
                stack.shown = Some((job, texture));
            }
        }
        let fresh = stack.shown.as_ref().is_some_and(|(job, _)| *job == wanted);
        if !fresh && stack.pending.is_none() {
            let (sender, receiver) = channel();
            let (other, kind, ctx) = (stack.other.clone(), stack.kind, ctx.clone());
            // Dua piksel per satuan, sisi terpanjang paling banyak 3200.
            let scale = 2.0_f32.min(3200.0 / size.0.max(size.1).max(1.0));
            thread::spawn(move || {
                let image = render_gray(&current, wanted.0, scale)
                    .zip(render_gray(&other, wanted.1, scale))
                    .map(|(new, old)| {
                        let shift = |v: i32| (v as f32 * scale).round() as i64;
                        composite(kind, &new, &old, shift(wanted.2), shift(wanted.3))
                    });
                let _ = sender.send(image);
                ctx.request_repaint();
            });
            stack.pending = Some((wanted, receiver));
        }
        if let Some((job, texture)) = &stack.shown
            && job.0 == page
        {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), area, uv, Color32::WHITE);
        }
    }

    /// Bilah pengatur di atas kanvas; tombol panah menggeser (Shift = 10 kali).
    pub(crate) fn overlay_bar(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.overlay.is_none() {
            return;
        }
        let page = self.page_at(self.center.1);
        let at = pos2(canvas.center().x, canvas.top() + 10.0);
        let (mut close, mut take, mut align) = (false, false, false);
        let mut nudge = (0, 0);
        let mut turn = 0_i64;
        if !ui.ctx().egui_wants_keyboard_input() && !self.dialogs.any_open() {
            ui.input(|i| {
                let step = if i.modifiers.shift { 10 } else { 1 };
                for (key, delta) in [
                    (Key::ArrowLeft, (-1, 0)),
                    (Key::ArrowRight, (1, 0)),
                    (Key::ArrowUp, (0, -1)),
                    (Key::ArrowDown, (0, 1)),
                ] {
                    if i.key_pressed(key) {
                        nudge = (delta.0 * step, delta.1 * step);
                    }
                }
            });
        }
        let Some(stack) = &mut self.overlay else {
            return;
        };
        egui::Area::new(egui::Id::unique("bilah-tumpukan"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let what = match stack.kind {
                            Overlay::Compare => "Lama",
                            Overlay::Discipline => "Tumpukan",
                        };
                        ui.label(format!(
                            "{what}: {} hal {}/{}",
                            stack.name,
                            stack.other_page + 1,
                            stack.other_pages
                        ));
                        if ui.button("‹").clicked() {
                            turn = -1;
                        }
                        if ui.button("›").clicked() {
                            turn = 1;
                        }
                        ui.separator();
                        ui.label(format!("Geser {}, {}", stack.shift.0, stack.shift.1))
                            .on_hover_text("Tombol panah; Shift = 10 kali");
                        align = ui
                            .button("Titik acuan")
                            .on_hover_text("Klik satu titik di gambar lama, lalu titik yang sama di gambar baru")
                            .clicked();
                        if stack.takeoff.is_some() {
                            take = ui.button("Bawa pengukuran").clicked();
                        }
                        close = ui.button("Tutup").clicked();
                    });
                });
            });
        stack.shift = (stack.shift.0 + nudge.0, stack.shift.1 + nudge.1);
        stack.other_page =
            (stack.other_page as i64 + turn).clamp(0, stack.other_pages as i64 - 1) as usize;
        if take
            && let Some(old) = &stack.takeoff
            && let Some(project) = &mut self.project
        {
            let (dx, dy) = (f64::from(stack.shift.0), f64::from(stack.shift.1));
            let count = carry(&mut project.takeoff, old, stack.other_page, page, dx, dy);
            let text = match count {
                0 => "Tidak ada ukuran di halaman revisi lama itu".to_owned(),
                n => format!("{n} ukuran dibawa ke halaman {}", page + 1),
            };
            self.toast(text, count > 0);
        }
        if align {
            self.toast(
                "Klik satu titik di gambar LAMA, lalu titik yang sama di gambar BARU".into(),
                false,
            );
            self.set_tool(crate::measure::Tool::Align);
        }
        if close {
            self.overlay = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Kind;

    #[test]
    fn colors_and_carry() {
        assert_eq!(mix(Overlay::Compare, 0, 255), [255, 0, 0]);
        assert_eq!(mix(Overlay::Compare, 255, 0), [0, 255, 255]);
        assert_eq!(mix(Overlay::Compare, 0, 0), [0, 0, 0]);
        assert_eq!(mix(Overlay::Discipline, 255, 255), [255, 255, 255]);

        let new: Gray = (vec![255, 255], 2, 1);
        let old: Gray = (vec![0, 255], 2, 1);
        // Digeser satu piksel ke kanan: titik hitam lama pindah ke piksel kedua.
        let image = composite(Overlay::Compare, &new, &old, 1, 0);
        assert_eq!(image.pixels[0], Color32::WHITE);
        assert_eq!(image.pixels[1], Color32::from_rgb(0, 255, 255));

        let mut before = Takeoff::default();
        let c = before.add_item(Kind::Count);
        let m = before.add_measure(c, 2, vec![[10., 10.]], false).unwrap();
        before.edit_measure(m, |m| m.depth = Some(1.0));
        before.set_scale(2, 0.5, 3);

        let mut after = Takeoff::default();
        assert_eq!(carry(&mut after, &before.data, 2, 0, 5.0, -2.0), 1);
        assert_eq!(after.data.measures[0].pts, [[15., 8.]]);
        assert_eq!(after.data.measures[0].depth, Some(1.0));
        assert_eq!(after.scale_of(0), Some(0.5));
        // Item yang sama dipakai kembali.
        carry(&mut after, &before.data, 2, 0, 0.0, 0.0);
        assert_eq!(after.data.items.len(), 1);
    }
}
