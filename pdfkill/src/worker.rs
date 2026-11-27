//! Thread kerja: render, analisis snap, dan cari teks. Dokumen hidup di sini agar UI tidak macet.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use hayro::RenderCache;
use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Rect;

use crate::extract;
use crate::render::{Region, render_region};
use crate::snap::SnapIndex;

#[derive(Clone, Copy, PartialEq)]
pub struct Job {
    pub page: usize,
    pub scale: f32,
    pub region: Region,
}

pub enum Request {
    /// Nomor dokumen dipakai untuk mengenali hasil analisis yang sudah usang.
    Open(PathBuf, u64),
    /// Daftar pekerjaan terbaru; menggantikan daftar sebelumnya.
    Want(Vec<Job>),
    /// Siapkan snap untuk satu halaman.
    Analyze(usize),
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

pub enum Reply {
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

fn run(requests: Receiver<Request>, replies: Sender<Reply>, ctx: egui::Context) {
    let send = |reply| {
        let _ = replies.send(reply);
        ctx.request_repaint();
    };

    let mut next_open = None;
    loop {
        let (path, document) = match next_open.take() {
            Some(open) => open,
            None => match requests.recv() {
                Ok(Request::Open(path, document)) => (path, document),
                Ok(_) => continue,
                Err(_) => return,
            },
        };

        let start = Instant::now();
        let pdf = match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|data| Pdf::new(data).map_err(|e| format!("{e:?}")))
        {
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
        let mut search: Option<Search> = None;

        'document: loop {
            // Tunggu bila antrean kosong, lalu ambil semua permintaan yang menumpuk.
            let idle = queue.is_empty() && analyze.is_none() && search.is_none();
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
                    Request::Open(path, document) => {
                        next_open = Some((path, document));
                        break 'document;
                    }
                    Request::Want(jobs) => {
                        queue = jobs;
                        // Hasil yang sedang dikirim ke UI tidak perlu dirender ulang.
                        queue.retain(|job| Some(*job) != done);
                    }
                    Request::Analyze(page) => analyze = Some(page),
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

            if queue.is_empty() {
                if let Some(number) = analyze.take() {
                    if let Some(page) = pages.get(number) {
                        let content = extract::page_content(page, &interpreter, &settings);
                        let snap = Arc::new(SnapIndex::new(&content.verts, content.segs));
                        send(Reply::Analyzed {
                            document,
                            page: number,
                            snap,
                        });
                    }
                } else if let Some(mut s) = search.take() {
                    // Satu halaman per putaran agar permintaan lain tetap dilayani.
                    let rects = pages.get(s.page).map_or_else(Vec::new, |page| {
                        let content = extract::page_content(page, &interpreter, &settings);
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
