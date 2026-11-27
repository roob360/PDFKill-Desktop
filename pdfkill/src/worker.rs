//! Thread render. Dokumen dan cache hidup di sini agar UI tidak macet.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use hayro::RenderCache;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;

use crate::render::{Region, render_region};

#[derive(Clone, Copy, PartialEq)]
pub struct Job {
    pub page: usize,
    pub scale: f32,
    pub region: Region,
}

pub enum Request {
    Open(PathBuf),
    /// Daftar pekerjaan terbaru; menggantikan daftar sebelumnya.
    Want(Vec<Job>),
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
        let path = match next_open.take() {
            Some(path) => path,
            None => match requests.recv() {
                Ok(Request::Open(path)) => path,
                Ok(Request::Want(_)) => continue,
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

        'document: loop {
            // Tunggu bila antrean kosong, lalu ambil semua permintaan yang menumpuk.
            let mut incoming = if queue.is_empty() {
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
                    Request::Open(path) => {
                        next_open = Some(path);
                        break 'document;
                    }
                    Request::Want(jobs) => {
                        queue = jobs;
                        // Hasil yang sedang dikirim ke UI tidak perlu dirender ulang.
                        queue.retain(|job| Some(*job) != done);
                    }
                }
            }

            if queue.is_empty() {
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
