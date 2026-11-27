//! Jendela uji render: gulir menerus, geser, zoom. Hanya bagian terlihat yang dirender.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2, pos2, vec2};

use crate::render::Region;
use crate::worker::{self, Job, Reply, Request};

const GAP: f64 = 12.0;
/// Jeda setelah zoom berubah sebelum render ulang tajam.
const SETTLE: Duration = Duration::from_millis(150);
/// Lebihan render di tiap sisi (piksel) agar geser kecil tidak kosong.
const MARGIN: f64 = 256.0;
const MAX_SIDE: f64 = 8192.0;

struct Tile {
    job: Job,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
}

pub struct Viewer {
    requests: Sender<Request>,
    replies: Receiver<Reply>,
    name: String,
    sizes: Vec<(f32, f32)>,
    tops: Vec<f64>,
    tiles: HashMap<usize, Tile>,
    /// Titik dokumen yang ada di tengah kanvas.
    center: (f64, f64),
    /// Titik layar per satuan PDF.
    zoom: f64,
    fit_pending: bool,
    zoomed_at: Instant,
    sent: Vec<Job>,
    status: String,
    opened_at: Option<Instant>,
    first_page: Option<Duration>,
    last_render: Option<Duration>,
}

impl Viewer {
    pub fn new(ctx: egui::Context, file: Option<PathBuf>) -> Self {
        let (requests, replies) = worker::spawn(ctx);
        let mut viewer = Self {
            requests,
            replies,
            name: String::new(),
            sizes: Vec::new(),
            tops: Vec::new(),
            tiles: HashMap::new(),
            center: (0.0, 0.0),
            zoom: 1.0,
            fit_pending: false,
            zoomed_at: Instant::now(),
            sent: Vec::new(),
            status: "Buka PDF (Ctrl+O)".into(),
            opened_at: None,
            first_page: None,
            last_render: None,
        };
        if let Some(file) = file {
            viewer.open(file);
        }
        viewer
    }

    fn open(&mut self, path: PathBuf) {
        self.name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.sizes.clear();
        self.tops.clear();
        self.tiles.clear();
        self.sent.clear();
        self.first_page = None;
        self.last_render = None;
        self.status = "Membuka...".into();
        self.opened_at = Some(Instant::now());
        let _ = self.requests.send(Request::Open(path));
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                Reply::Opened { sizes, elapsed } => {
                    let mut top = 0.0;
                    self.tops = sizes
                        .iter()
                        .map(|&(_, h)| {
                            let this = top;
                            top += h as f64 + GAP;
                            this
                        })
                        .collect();
                    self.status =
                        format!("{} halaman, dibaca {} ms", sizes.len(), elapsed.as_millis());
                    self.sizes = sizes;
                    self.fit_pending = true;
                }
                Reply::Failed(error) => self.status = format!("Gagal membuka: {error}"),
                Reply::Rendered {
                    job,
                    image,
                    elapsed,
                } => {
                    // Hasil dari dokumen sebelumnya tidak ada di daftar yang diminta.
                    if !self.sent.contains(&job) {
                        continue;
                    }
                    self.last_render = Some(elapsed);
                    if self.first_page.is_none() {
                        self.first_page = self.opened_at.map(|t| t.elapsed());
                    }
                    let (texture, error) = match image {
                        Ok(image) => (
                            Some(ctx.load_texture(
                                format!("hal-{}", job.page),
                                image,
                                egui::TextureOptions::LINEAR,
                            )),
                            None,
                        ),
                        Err(error) => (None, Some(error)),
                    };
                    self.tiles.insert(
                        job.page,
                        Tile {
                            job,
                            texture,
                            error,
                        },
                    );
                }
            }
        }
    }

    fn zoom_around(&mut self, anchor: Vec2, factor: f64) {
        let new = (self.zoom * factor).clamp(0.02, 40.0);
        let shift = 1.0 / self.zoom - 1.0 / new;
        self.center.0 += anchor.x as f64 * shift;
        self.center.1 += anchor.y as f64 * shift;
        self.zoom = new;
        self.zoomed_at = Instant::now();
    }

    /// Halaman yang menempati ketinggian `y` dokumen.
    fn page_at(&self, y: f64) -> usize {
        self.tops.partition_point(|&top| top <= y).saturating_sub(1)
    }

    fn fit(&mut self, page: usize, view: Vec2) {
        let (w, h) = self.sizes[page];
        self.zoom = ((view.x as f64 / w as f64).min(view.y as f64 / h as f64) * 0.96).max(0.02);
        self.center = (0.0, self.tops[page] + h as f64 / 2.0);
        self.zoomed_at = Instant::now() - SETTLE;
    }

    fn input(&mut self, ui: &egui::Ui, response: &egui::Response, view: Rect) {
        let (zoom_delta, scroll, pointer) = ui.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta(),
                i.pointer.hover_pos(),
            )
        });
        if response.hovered() {
            if zoom_delta != 1.0 {
                let anchor = pointer.unwrap_or(view.center()) - view.center();
                self.zoom_around(anchor, zoom_delta as f64);
            }
            self.center.0 -= scroll.x as f64 / self.zoom;
            self.center.1 -= scroll.y as f64 / self.zoom;
        }
        if response.dragged() {
            let drag = response.drag_delta();
            self.center.0 -= drag.x as f64 / self.zoom;
            self.center.1 -= drag.y as f64 / self.zoom;
        }

        let current = self.page_at(self.center.1);
        let last = self.sizes.len() - 1;
        let (previous, next, home, end, fit) = ui.input(|i| {
            use egui::Key;
            (
                i.key_pressed(Key::PageUp),
                i.key_pressed(Key::PageDown),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                i.modifiers.command && i.key_pressed(Key::Num0),
            )
        });
        let target = if previous {
            Some(current.saturating_sub(1))
        } else if next {
            Some((current + 1).min(last))
        } else if home {
            Some(0)
        } else if end {
            Some(last)
        } else if fit {
            Some(current)
        } else {
            None
        };
        if let Some(page) = target {
            self.fit(page, view.size());
        }

        let bottom = self.tops[last] + self.sizes[last].1 as f64;
        self.center.1 = self.center.1.clamp(0.0, bottom);
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (view, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if self.sizes.is_empty() {
            return;
        }
        if self.fit_pending {
            self.fit_pending = false;
            self.fit(0, view.size());
        }
        self.input(ui, &response, view);

        let painter = ui.painter_at(view);
        let ppp = ui.ctx().pixels_per_point() as f64;
        let scale = (self.zoom * ppp) as f32;
        let to_screen = |x: f64, y: f64| -> Pos2 {
            view.center()
                + vec2(
                    ((x - self.center.0) * self.zoom) as f32,
                    ((y - self.center.1) * self.zoom) as f32,
                )
        };

        let half = view.height() as f64 / 2.0 / self.zoom;
        let first = self.page_at(self.center.1 - half);
        let last = self.page_at(self.center.1 + half);
        let mut jobs = Vec::new();

        for page in first..=last {
            let (w, h) = self.sizes[page];
            let origin = (-(w as f64) / 2.0, self.tops[page]);
            let rect = Rect::from_min_max(
                to_screen(origin.0, origin.1),
                to_screen(origin.0 + w as f64, origin.1 + h as f64),
            );
            let visible = rect.intersect(view);
            if !visible.is_positive() {
                continue;
            }
            painter.rect_filled(rect, 0.0, Color32::WHITE);

            // Bagian terlihat dalam piksel halaman pada skala sekarang.
            let page_w = (w as f64 * scale as f64).floor();
            let page_h = (h as f64 * scale as f64).floor();
            let x0 = ((visible.min.x - rect.min.x) as f64 * ppp).floor().max(0.0);
            let y0 = ((visible.min.y - rect.min.y) as f64 * ppp).floor().max(0.0);
            let x1 = ((visible.max.x - rect.min.x) as f64 * ppp)
                .ceil()
                .min(page_w);
            let y1 = ((visible.max.y - rect.min.y) as f64 * ppp)
                .ceil()
                .min(page_h);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }

            let tile = self.tiles.get(&page);
            let covered = tile.is_some_and(|t| {
                let r = t.job.region;
                t.job.scale == scale
                    && r.x as f64 <= x0
                    && r.y as f64 <= y0
                    && (r.x + r.w as u32) as f64 >= x1
                    && (r.y + r.h as u32) as f64 >= y1
            });
            if !covered {
                let x = (x0 - MARGIN).max(0.0);
                let y = (y0 - MARGIN).max(0.0);
                jobs.push(Job {
                    page,
                    scale,
                    region: Region {
                        x: x as u32,
                        y: y as u32,
                        w: ((x1 + MARGIN).min(page_w) - x).min(MAX_SIDE) as u16,
                        h: ((y1 + MARGIN).min(page_h) - y).min(MAX_SIDE) as u16,
                    },
                });
            }

            // Potongan lama tetap digambar (diregangkan) sampai yang tajam datang.
            if let Some(tile) = tile {
                let r = tile.job.region;
                let s = tile.job.scale as f64;
                if let Some(texture) = &tile.texture {
                    let dest = Rect::from_min_max(
                        to_screen(origin.0 + r.x as f64 / s, origin.1 + r.y as f64 / s),
                        to_screen(
                            origin.0 + (r.x + r.w as u32) as f64 / s,
                            origin.1 + (r.y + r.h as u32) as f64 / s,
                        ),
                    );
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    painter.image(texture.id(), dest, uv, Color32::WHITE);
                }
                if let Some(error) = &tile.error {
                    painter.text(
                        visible.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("Gagal render: {error}"),
                        egui::FontId::proportional(14.0),
                        Color32::RED,
                    );
                }
            }
        }

        self.tiles.retain(|&page, _| (first..=last).contains(&page));

        let waiting = SETTLE.saturating_sub(self.zoomed_at.elapsed());
        if !jobs.is_empty() && !waiting.is_zero() {
            ui.ctx().request_repaint_after(waiting);
        } else if !jobs.is_empty() && jobs != self.sent {
            let _ = self.requests.send(Request::Want(jobs.clone()));
            self.sent = jobs;
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let shortcut = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::O));
            if (ui.button("Buka").clicked() || shortcut)
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .pick_file()
            {
                self.open(path);
            }
            ui.label(&self.name);
            ui.separator();
            ui.label(&self.status);
            if !self.sizes.is_empty() {
                ui.separator();
                ui.label(format!(
                    "hal {} | {:.0}%",
                    self.page_at(self.center.1) + 1,
                    self.zoom * 75.0
                ));
            }
            if let Some(t) = self.first_page {
                ui.separator();
                ui.label(format!("halaman pertama {} ms", t.as_millis()));
            }
            if let Some(t) = self.last_render {
                ui.label(format!("render terakhir {} ms", t.as_millis()));
            }
        });
    }
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        egui::Panel::top("bar").show(ui, |ui| self.bar(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
    }
}
