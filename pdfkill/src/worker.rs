//! Thread kerja: render, analisis snap, dan cari teks. Dokumen hidup di sini agar UI tidak macet.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use hayro::RenderCache;
use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::Rect;

use crate::extract;
use crate::project::Bytes;
use crate::render::{Region, render_region};
use crate::sidebar::THUMB;
use crate::snap::SnapIndex;

#[derive(Clone, Copy, PartialEq)]
pub struct Job {
    pub page: usize,
    pub scale: f32,
    pub region: Region,
}

pub enum Request {
    /// Nomor dokumen dipakai untuk mengenali hasil analisis yang sudah usang.
    Open(Bytes, u64),
    /// Daftar pekerjaan terbaru; menggantikan daftar sebelumnya.
    Want(Vec<Job>),
    /// Halaman yang thumbnail-nya diperlukan (menggantikan daftar sebelumnya), dan
    /// piksel per titik layar.
    Thumbs(Vec<usize>, f32),
    /// Siapkan snap untuk satu halaman.
    Analyze(usize),
    /// Teks atau gambar dari kotak (koordinat tampilan) di satu halaman.
    Grab(usize, [f64; 4], Grab),
    /// Cari mulai halaman `from`, berputar sampai semua halaman.
    Find {
        id: u64,
        query: String,
        from: usize,
    },
    StopFind,
    /// Lepaskan dokumen dari memori.
    Close,
}

struct Search {
    id: u64,
    query: String,
    page: usize,
    left: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grab {
    /// Gambar raster paling atas di titik `[x, y, x, y]` (untuk menu klik kanan).
    ImageAt,
    /// Cuplikan gambar yang sedang dipindah, untuk pratinjau penempatan.
    Lift,
    /// Sama dengan `Flow`, hanya untuk sorotan sementara selama menyeret (tanpa menyalin).
    FlowLive,
    /// Pilih mengikuti aliran teks dari titik awal ke titik akhir (kotak berisi `[ax, ay, bx, by]`).
    Flow,
    /// Kotak baris dari teks di dalam kotak (untuk Sorot, Garis bawah, Coret).
    Lines,
    Image,
    /// Simpan sebagai PNG.
    Png,
    /// Kaca pembesar: piksel per satuan halaman yang dipakai.
    Loupe(f32),
}

pub enum Reply {
    /// Teks terpilih mengikuti aliran, dan kotak baris yang disorot (halaman, teks, kotak).
    GrabbedFlow(usize, String, Vec<[f64; 4]>),
    /// Sorotan sementara pilihan teks selama menyeret.
    FlowLive(usize, Vec<[f64; 4]>),
    /// Kotak gambar di titik klik kanan (halaman, kotak) atau tidak ada.
    ImageHit(usize, Option<[f64; 4]>),
    Lifted(egui::ColorImage),
    GrabbedLines(usize, Vec<[f64; 4]>),
    GrabbedImage(egui::ColorImage),
    GrabbedPng(Vec<u8>),
    GrabbedLoupe(egui::ColorImage),
    Opened {
        sizes: Vec<(f32, f32)>,
        elapsed: Duration,
    },
    Failed(String),
    Rendered {
        job: Job,
        image: Result<egui::ColorImage, String>,
        elapsed: Duration,
    },
    Analyzed {
        document: u64,
        page: usize,
        snap: Arc<SnapIndex>,
    },
    Thumb {
        document: u64,
        page: usize,
        image: egui::ColorImage,
    },
    Searching {
        id: u64,
        page: usize,
    },
    /// `rects` kosong berarti tidak ditemukan.
    Found {
        id: u64,
        page: usize,
        rects: Vec<Rect>,
    },
}

pub fn spawn(ctx: egui::Context) -> (Sender<Request>, Receiver<Reply>) {
    let (req_tx, req_rx) = channel();
    let (rep_tx, rep_rx) = channel();
    thread::spawn(move || run(req_rx, rep_tx, ctx));
    (req_tx, rep_rx)
}

/// `page_content` yang tahan panic `hayro` pada PDF rusak: halaman itu dianggap kosong,
/// thread kerja tetap hidup dan penampil terus menggambar.
pub(crate) fn safe_content<'a>(
    page: &'a Page<'a>,
    cache: &InterpreterCache<'a>,
    settings: &InterpreterSettings,
) -> extract::Content {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        extract::page_content(page, cache, settings)
    }))
    .unwrap_or_default()
}

fn run(requests: Receiver<Request>, replies: Sender<Reply>, ctx: egui::Context) {
    let send = |reply| {
        let _ = replies.send(reply);
        ctx.request_repaint();
    };

    let mut next_open = None;
    loop {
        let (bytes, document) = match next_open.take() {
            Some(open) => open,
            None => match requests.recv() {
                Ok(Request::Open(bytes, document)) => (bytes, document),
                Ok(_) => continue,
                Err(_) => return,
            },
        };

        let start = Instant::now();
        let pdf = match Pdf::new(bytes).map_err(|e| format!("{e:?}")) {
            Ok(pdf) => pdf,
            Err(error) => {
                send(Reply::Failed(error));
                continue;
            }
        };
        let pages = pdf.pages();
        let sizes = pages.iter().map(|p| p.render_dimensions()).collect();
        send(Reply::Opened {
            sizes,
            elapsed: start.elapsed(),
        });

        let cache = RenderCache::new();
        let settings = InterpreterSettings::default();
        let mut queue: Vec<Job> = Vec::new();
        let mut done: Option<Job> = None;
        let interpreter = InterpreterCache::new();
        let mut analyze: Option<usize> = None;
        let mut grab: Option<(usize, [f64; 4], Grab)> = None;
        let mut thumbs: Vec<usize> = Vec::new();
        let mut thumb_density = 1.0;
        let mut thumb_done: Option<usize> = None;
        let mut search: Option<Search> = None;

        'document: loop {
            // Tunggu bila antrean kosong, lalu ambil semua permintaan yang menumpuk.
            let idle = queue.is_empty()
                && analyze.is_none()
                && grab.is_none()
                && thumbs.is_empty()
                && search.is_none();
            let mut incoming = if idle {
                match requests.recv() {
                    Ok(request) => Some(request),
                    Err(_) => return,
                }
            } else {
                None
            };
            loop {
                let request = match incoming.take() {
                    Some(request) => request,
                    None => match requests.try_recv() {
                        Ok(request) => request,
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return,
                    },
                };
                match request {
                    Request::Open(bytes, document) => {
                        next_open = Some((bytes, document));
                        break 'document;
                    }
                    Request::Want(jobs) => {
                        queue = jobs;
                        // Hasil yang sedang dikirim ke UI tidak perlu dirender ulang.
                        queue.retain(|job| Some(*job) != done);
                    }
                    Request::Analyze(page) => analyze = Some(page),
                    Request::Grab(page, rect, what) => grab = Some((page, rect, what)),
                    Request::Thumbs(wanted, density) => {
                        thumbs = wanted;
                        // Yang baru saja dikirim belum sempat diterima UI.
                        thumbs.retain(|&p| Some(p) != thumb_done);
                        thumb_density = density;
                    }
                    Request::Find { id, query, from } => {
                        search = Some(Search {
                            id,
                            query,
                            page: from,
                            left: pages.len(),
                        });
                    }
                    Request::StopFind => search = None,
                    Request::Close => break 'document,
                }
            }

            if let Some((number, [x0, y0, x1, y1], what)) = grab.take()
                && let Some(page) = pages.get(number)
            {
                match what {
                    Grab::ImageAt => {
                        let content = safe_content(page, &interpreter, &settings);
                        let hit = content
                            .images
                            .iter()
                            .rev()
                            .find(|b| (b[0]..=b[2]).contains(&x0) && (b[1]..=b[3]).contains(&y0))
                            .copied();
                        send(Reply::ImageHit(number, hit));
                    }
                    Grab::FlowLive => {
                        let content = safe_content(page, &interpreter, &settings);
                        let (_, boxes) = extract::flow_between(&content.chars, [x0, y0], [x1, y1]);
                        send(Reply::FlowLive(number, boxes));
                    }
                    Grab::Flow => {
                        let content = safe_content(page, &interpreter, &settings);
                        let (text, boxes) =
                            extract::flow_between(&content.chars, [x0, y0], [x1, y1]);
                        send(Reply::GrabbedFlow(number, text, boxes));
                    }
                    Grab::Lines => {
                        let content = safe_content(page, &interpreter, &settings);
                        let inside: Vec<_> = content
                            .chars
                            .into_iter()
                            .filter(|c| {
                                let x = (c.origin.x + c.end.x) / 2.0;
                                let y = c.origin.y - c.size * 0.3;
                                (x0..=x1).contains(&x) && (y0..=y1).contains(&y)
                            })
                            .collect();
                        send(Reply::GrabbedLines(number, extract::line_boxes(&inside)));
                    }
                    Grab::Image | Grab::Png | Grab::Lift | Grab::Loupe(_) => {
                        // Tiga kali ukuran halaman, dibatasi agar tidak memakan memori.
                        let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
                        let scale = match what {
                            Grab::Loupe(s) => s,
                            _ => 3.0_f32.min(4096.0 / w.max(h).max(1.0)),
                        };
                        let region = Region {
                            x: (x0 as f32 * scale) as u32,
                            y: (y0 as f32 * scale) as u32,
                            w: (w * scale).max(1.0) as u16,
                            h: (h * scale).max(1.0) as u16,
                        };
                        if let Ok(pixmap) = render_region(page, &cache, &settings, scale, region) {
                            let image = || {
                                egui::ColorImage::from_rgba_premultiplied(
                                    [region.w as usize, region.h as usize],
                                    pixmap.data_as_u8_slice(),
                                )
                            };
                            if matches!(what, Grab::Loupe(_)) {
                                send(Reply::GrabbedLoupe(image()));
                                continue;
                            }
                            if matches!(what, Grab::Lift) {
                                send(Reply::Lifted(image()));
                                continue;
                            }
                            if matches!(what, Grab::Png) {
                                if let Ok(png) = pixmap.into_png() {
                                    send(Reply::GrabbedPng(png));
                                }
                                continue;
                            }
                            send(Reply::GrabbedImage(
                                egui::ColorImage::from_rgba_premultiplied(
                                    [region.w as usize, region.h as usize],
                                    pixmap.data_as_u8_slice(),
                                ),
                            ));
                        }
                    }
                }
                continue;
            }

            if queue.is_empty() {
                if let Some(number) = analyze.take() {
                    if let Some(page) = pages.get(number) {
                        let content = safe_content(page, &interpreter, &settings);
                        let snap = Arc::new(SnapIndex::new(&content.verts, content.segs));
                        send(Reply::Analyzed {
                            document,
                            page: number,
                            snap,
                        });
                    }
                } else if !thumbs.is_empty() {
                    let number = thumbs.remove(0);
                    thumb_done = Some(number);
                    if let Some(page) = pages.get(number)
                        && let Some(image) = thumbnail(page, &cache, &settings, thumb_density)
                    {
                        send(Reply::Thumb {
                            document,
                            page: number,
                            image,
                        });
                    }
                } else if let Some(mut s) = search.take() {
                    // Satu halaman per putaran agar permintaan lain tetap dilayani.
                    let rects = pages.get(s.page).map_or_else(Vec::new, |page| {
                        let content = safe_content(page, &interpreter, &settings);
                        extract::find(&content.chars, &s.query)
                    });
                    s.left = s.left.saturating_sub(1);
                    if !rects.is_empty() || s.left == 0 {
                        send(Reply::Found {
                            id: s.id,
                            page: s.page,
                            rects,
                        });
                    } else {
                        if s.left % 50 == 0 {
                            send(Reply::Searching {
                                id: s.id,
                                page: s.page,
                            });
                        }
                        s.page = (s.page + 1) % pages.len();
                        search = Some(s);
                    }
                }
                continue;
            }
            let job = queue.remove(0);
            let Some(page) = pages.get(job.page) else {
                continue;
            };
            let start = Instant::now();
            let image =
                render_region(page, &cache, &settings, job.scale, job.region).map(|pixmap| {
                    egui::ColorImage::from_rgba_premultiplied(
                        [job.region.w as usize, job.region.h as usize],
                        pixmap.data_as_u8_slice(),
                    )
                });
            done = Some(job);
            send(Reply::Rendered {
                job,
                image,
                elapsed: start.elapsed(),
            });
        }
    }
}

/// Seluruh halaman diperkecil agar muat di kotak thumbnail.
fn thumbnail<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    settings: &InterpreterSettings,
    density: f32,
) -> Option<egui::ColorImage> {
    let (w, h) = page.render_dimensions();
    let scale = (THUMB.x / w).min(THUMB.y / h) * density;
    let region = Region {
        x: 0,
        y: 0,
        w: (w * scale).floor().max(1.0) as u16,
        h: (h * scale).floor().max(1.0) as u16,
    };
    let pixmap = render_region(page, cache, settings, scale, region).ok()?;
    Some(egui::ColorImage::from_rgba_premultiplied(
        [region.w as usize, region.h as usize],
        pixmap.data_as_u8_slice(),
    ))
}
