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

/// Kesamaan bentuk (geser, skala seragam, putar) dari dua pasang titik: p' = a (p - o) + n,
/// a = bilangan kompleks [skala cos, skala sin].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sim {
    pub a: [f64; 2],
    pub o: crate::takeoff::Point,
    pub n: crate::takeoff::Point,
}

impl Sim {
    pub fn map(&self, p: crate::takeoff::Point) -> crate::takeoff::Point {
        let (x, y) = (p[0] - self.o[0], p[1] - self.o[1]);
        [
            self.a[0] * x - self.a[1] * y + self.n[0],
            self.a[0] * y + self.a[1] * x + self.n[1],
        ]
    }

    pub fn scale(&self) -> f64 {
        self.a[0].hypot(self.a[1])
    }

    pub fn degrees(&self) -> f64 {
        self.a[1].atan2(self.a[0]).to_degrees()
    }
}

/// Pasangan (lama -> baru): titik pertama menentukan geseran, titik kedua skala dan putaran.
pub fn similarity(old: [crate::takeoff::Point; 2], new: [crate::takeoff::Point; 2]) -> Option<Sim> {
    let (dx, dy) = (old[1][0] - old[0][0], old[1][1] - old[0][1]);
    let (ex, ey) = (new[1][0] - new[0][0], new[1][1] - new[0][1]);
    let d2 = dx * dx + dy * dy;
    if d2 < 1.0 || ex.hypot(ey) < 1.0 {
        return None;
    }
    Some(Sim {
        a: [(ex * dx + ey * dy) / d2, (ey * dx - ex * dy) / d2],
        o: old[0],
        n: new[0],
    })
}

/// Salin takeoff halaman `from` revisi lama ke halaman `to`, titiknya dipetakan lewat `map`.
/// Item bernama dan berjenis sama dipakai kembali. `zoom` = pembesaran gambar baru terhadap lama;
/// skala halaman yang ikut dibagi dengannya. Mengembalikan id ukuran baru.
pub fn carry_with(
    target: &mut Takeoff,
    old: &Data,
    from: usize,
    to: usize,
    map: impl Fn(crate::takeoff::Point) -> crate::takeoff::Point,
    zoom: f64,
) -> Vec<u64> {
    let mut made = std::collections::HashMap::new();
    let mut ids = Vec::new();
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
        let pts = m.pts.iter().map(|p| map(*p)).collect();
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
        ids.push(new);
    }
    // Skala ikut bila halaman tujuan belum punya.
    if target.scale_of(to).is_none()
        && let Some(&scale) = old.scales.get(&from.to_string())
        && zoom > 0.0
    {
        let mut scales = target.data.scales.clone();
        scales.insert(to.to_string(), scale / zoom);
        target.data.scales = scales;
        target.revision += 1;
    }
    ids
}

/// Ukuran yang berada di bagian gambar yang berubah antara revisi lama dan baru: tinta di
/// kotak sekitar titiknya berbeda. Memakai render 1 piksel per titik; hanya geseran.
/// shortcut: lama dan baru dianggap sama skala dan arah, kalau tidak dilewati; render di utas utama.
pub fn changed_measures(
    new_pdf: &Arc<Vec<u8>>,
    page: usize,
    old_pdf: &Arc<Vec<u8>>,
    old_page: usize,
    shift: (i32, i32),
    shapes: &[(u64, Vec<crate::takeoff::Point>)],
) -> Vec<u64> {
    let (Some(new), Some(old)) = (
        render_gray(new_pdf, page, 1.0),
        render_gray(old_pdf, old_page, 1.0),
    ) else {
        return Vec::new();
    };
    let at = |g: &Gray, x: i64, y: i64| -> Option<u8> {
        (x >= 0 && y >= 0 && (x as usize) < g.1 && (y as usize) < g.2)
            .then(|| g.0[y as usize * g.1 + x as usize])
    };
    shapes
        .iter()
        .filter(|(_, pts)| !pts.is_empty())
        .filter(|(_, pts)| {
            let (min_x, max_x) = pts
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
            let (min_y, max_y) = pts
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
            let (mut ink, mut diff) = (0u32, 0u32);
            for y in (min_y as i64 - 10)..=(max_y as i64 + 10) {
                for x in (min_x as i64 - 10)..=(max_x as i64 + 10) {
                    let a = at(&new, x, y).unwrap_or(255);
                    let b = at(&old, x - i64::from(shift.0), y - i64::from(shift.1)).unwrap_or(255);
                    if a < 128 || b < 128 {
                        ink += 1;
                        diff += u32::from(a.abs_diff(b) > 80);
                    }
                }
            }
            ink >= 20 && f64::from(diff) / f64::from(ink) > 0.25
        })
        .map(|(id, _)| *id)
        .collect()
}

/// Dialog "Titik acuan revisi: dua pasang".
pub struct AlignForm {
    /// (titik di gambar lama, titik di gambar baru) dalam koordinat halaman PDF lama dan baru.
    pairs: [(crate::takeoff::Point, crate::takeoff::Point); 2],
    sim: Option<Sim>,
}

impl Viewer {
    /// Pasangan pertama selesai (dua klik): geser bilah. Klik berikutnya melengkapi pasangan kedua.
    pub(crate) fn align_first_pair(&mut self) {
        let (old, new) = (self.drawing.points[0], self.drawing.points[1]);
        if let Some(stack) = &mut self.overlay {
            stack.shift = (
                (new[0] - old[0]).round() as i32,
                (new[1] - old[1]).round() as i32,
            );
            let note = format!("Geser {}, {}", stack.shift.0, stack.shift.1);
            self.toast(
                format!(
                    "Disejajarkan: {note}. Klik pasangan kedua untuk skala dan putaran, atau Esc"
                ),
                false,
            );
        }
    }

    /// Empat klik selesai: buka dialog dua pasang.
    pub(crate) fn open_align_pairs(&mut self) {
        let p = self.drawing.points.clone();
        self.drawing.points.clear();
        let Some(stack) = &self.overlay else {
            return;
        };
        // Titik di gambar lama dibaca sesudah dikurangi geseran bilah.
        let (sx, sy) = (f64::from(stack.shift.0), f64::from(stack.shift.1));
        let first = ([p[0][0] - sx, p[0][1] - sy], p[1]);
        let second = ([p[2][0] - sx, p[2][1] - sy], p[3]);
        let sim = similarity([first.0, second.0], [first.1, second.1]);
        self.open_app_form(crate::app_extra::AppForm::Align(Box::new(AlignForm {
            pairs: [first, second],
            sim,
        })));
        self.set_tool(crate::measure::Tool::Select);
    }

    pub(crate) fn align_form(&mut self, ctx: &egui::Context, form: &mut AlignForm) -> bool {
        use crate::dialog::{self, Size};
        let (mut close, mut apply) = (false, false);
        let can = form.sim.is_some() && self.overlay.as_ref().is_some_and(|s| s.takeoff.is_some());
        let response = dialog::show(
            ctx,
            "titik-acuan-revisi",
            Size::Medium,
            "Titik acuan revisi: dua pasang",
            |ui| {
                dialog::text(
                    ui,
                    "Klik titik yang sama di gambar lama lalu di gambar baru, dua kali. Skala dan putaran ikut dihitung.",
                );
                for (n, (old, new)) in form.pairs.iter().enumerate() {
                    dialog::caption(
                        ui,
                        &format!(
                            "Pasangan {}: ✓ {:.0}, {:.0} → {:.0}, {:.0}",
                            n + 1,
                            old[0],
                            old[1],
                            new[0],
                            new[1]
                        ),
                    );
                }
                match form.sim {
                    Some(s) => dialog::text(
                        ui,
                        &format!(
                            "Geser {:.0}, {:.0} · skala {:.1}% · putar {:.1}°",
                            s.n[0] - s.o[0],
                            s.n[1] - s.o[1],
                            s.scale() * 100.0,
                            s.degrees()
                        ),
                    ),
                    None => {
                        dialog::error(ui, "Kedua titik terlalu dekat; pilih titik yang berjauhan")
                    }
                }
                if !can && form.sim.is_some() {
                    dialog::caption(
                        ui,
                        "Revisi lama tidak punya ukuran untuk dibawa (berkas .pkp dibutuhkan).",
                    );
                }
                let (c, a) = dialog::actions(ui, "Batal", ("Bawa pengukuran", can));
                close = c;
                apply = a;
            },
        );
        if apply {
            self.bring_measures(form.sim);
            return false;
        }
        !(close || response.should_close())
    }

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

    /// Bawa ukuran revisi lama ke halaman ini (geseran bilah, atau kesamaan dari dua pasang
    /// titik) dan tandai yang berada di bagian gambar yang berubah.
    pub(crate) fn bring_measures(&mut self, sim: Option<Sim>) {
        let page = self.page_at(self.center.1);
        let (Some(stack), Some(project)) = (&self.overlay, &mut self.project) else {
            return;
        };
        let Some(old) = &stack.takeoff else {
            return;
        };
        let shift = match sim {
            Some(s) => (
                (s.n[0] - s.o[0]).round() as i32,
                (s.n[1] - s.o[1]).round() as i32,
            ),
            None => stack.shift,
        };
        let (dx, dy) = (f64::from(shift.0), f64::from(shift.1));
        let (ids, zoom) = match sim {
            Some(s) => (
                carry_with(
                    &mut project.takeoff,
                    old,
                    stack.other_page,
                    page,
                    |p| s.map(p),
                    s.scale(),
                ),
                s.scale(),
            ),
            None => (
                carry_with(
                    &mut project.takeoff,
                    old,
                    stack.other_page,
                    page,
                    |p| [p[0] + dx, p[1] + dy],
                    1.0,
                ),
                1.0,
            ),
        };
        let comparable = sim.is_none_or(|s| (zoom - 1.0).abs() < 0.01 && s.degrees().abs() < 0.2);
        let shapes: Vec<(u64, Vec<crate::takeoff::Point>)> = project
            .takeoff
            .data
            .measures
            .iter()
            .filter(|m| ids.contains(&m.id))
            .map(|m| (m.id, m.pts.clone()))
            .collect();
        let changed = if comparable {
            changed_measures(
                &project.pdf,
                page,
                &stack.other,
                stack.other_page,
                shift,
                &shapes,
            )
        } else {
            Vec::new()
        };
        self.revision_flags = shapes
            .iter()
            .filter(|(id, _)| changed.contains(id))
            .map(|(_, pts)| (page, pts[0]))
            .collect();
        let mut text = match ids.len() {
            0 => "Tidak ada ukuran di halaman revisi lama itu".to_owned(),
            n => format!("{n} ukuran dibawa ke halaman {}", page + 1),
        };
        if !ids.is_empty() && !comparable {
            text.push_str("; area berubah tidak diperiksa (skala atau putaran berbeda)");
        } else if !self.revision_flags.is_empty() {
            text.push_str(&format!(
                "; {} di area berubah (diberi tanda !)",
                self.revision_flags.len()
            ));
        }
        self.toast(text, !ids.is_empty());
    }

    /// Lencana oranye "!" di ukuran yang terbawa ke bagian gambar yang berubah.
    pub(crate) fn draw_revision_flags(
        &self,
        painter: &Painter,
        view: &crate::measure::Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let t = crate::theme::palette(painter.ctx());
        for (page, p) in &self.revision_flags {
            let Some(&(w, _)) = self.sizes.get(*page) else {
                continue;
            };
            if !pages.contains(page) {
                continue;
            }
            let at = view.screen(p[0] - f64::from(w) / 2.0, p[1] + self.tops[*page]);
            painter.circle_filled(at, 9.0, crate::theme::color(t.warning));
            painter.text(
                at,
                Align2::CENTER_CENTER,
                "!",
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
        }
    }

    /// Bilah pengatur di atas kanvas; tombol panah menggeser (Shift = 10 kali).
    pub(crate) fn overlay_bar(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.overlay.is_none() {
            return;
        }
        let at = pos2(self.focus_point(canvas).x, canvas.top() + 10.0);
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
                        if crate::dialog::button(ui, crate::dialog::Kind::Plain, "‹").clicked() {
                            turn = -1;
                        }
                        if crate::dialog::button(ui, crate::dialog::Kind::Plain, "›").clicked() {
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
                            take = crate::dialog::button(ui, crate::dialog::Kind::Plain, "Bawa pengukuran").clicked();
                        }
                        close = crate::dialog::button(ui, crate::dialog::Kind::Plain, "Tutup").clicked();
                    });
                });
            });
        stack.shift = (stack.shift.0 + nudge.0, stack.shift.1 + nudge.1);
        stack.other_page =
            (stack.other_page as i64 + turn).clamp(0, stack.other_pages as i64 - 1) as usize;
        if take {
            self.bring_measures(None);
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
            self.revision_flags.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Kind;

    #[test]
    fn two_pairs_give_shift_scale_and_rotation() {
        let sim = similarity([[0.0, 0.0], [100.0, 0.0]], [[10.0, 5.0], [10.0, 105.0]]).unwrap();
        assert!((sim.scale() - 1.0).abs() < 1e-9 && (sim.degrees() - 90.0).abs() < 1e-9);
        let p = sim.map([50.0, 0.0]);
        assert!((p[0] - 10.0).abs() < 1e-9 && (p[1] - 55.0).abs() < 1e-9);
        assert!(similarity([[0.0, 0.0], [0.5, 0.0]], [[0.0, 0.0], [5.0, 0.0]]).is_none());
        let big = similarity([[0.0, 0.0], [10.0, 0.0]], [[0.0, 0.0], [20.0, 0.0]]).unwrap();
        assert_eq!(big.map([3.0, 4.0]), [6.0, 8.0]);
    }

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
        assert_eq!(
            carry_with(
                &mut after,
                &before.data,
                2,
                0,
                |p| [p[0] + 5.0, p[1] - 2.0],
                1.0
            )
            .len(),
            1
        );
        assert_eq!(after.data.measures[0].pts, [[15., 8.]]);
        assert_eq!(after.data.measures[0].depth, Some(1.0));
        assert_eq!(after.scale_of(0), Some(0.5));
        // Item yang sama dipakai kembali.
        carry_with(&mut after, &before.data, 2, 0, |p| p, 1.0);
        assert_eq!(after.data.items.len(), 1);
    }
}
