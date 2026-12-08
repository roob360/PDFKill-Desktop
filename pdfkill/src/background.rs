//! Proses lama di utas lain: pil kemajuan dengan tombol Batal, jendela tetap bisa dipakai.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use eframe::egui::{self, Align2, Rect, Ui, pos2, vec2};

use crate::theme::tokens;
use crate::viewer::Viewer;

/// Dibagi dengan utas pekerja.
#[derive(Clone, Default)]
pub struct Progress {
    done: Arc<AtomicUsize>,
    /// Kemajuan unit yang sedang dikerjakan, per seribu.
    pub part: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
}

impl Progress {
    pub fn step(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub struct Task {
    label: String,
    total: usize,
    progress: Progress,
    result: Receiver<Result<String, String>>,
}

impl Task {
    /// Jalankan `work`; hasilnya pesan untuk pengguna.
    pub fn spawn(
        label: &str,
        total: usize,
        ctx: egui::Context,
        work: impl FnOnce(&Progress) -> Result<String, String> + Send + 'static,
    ) -> Self {
        let progress = Progress::default();
        let (sender, result) = channel();
        let shared = progress.clone();
        thread::spawn(move || {
            let _ = sender.send(work(&shared));
            ctx.request_repaint();
        });
        Self {
            label: label.to_owned(),
            total,
            progress,
            result,
        }
    }

    /// `Some` bila sudah selesai.
    pub fn finished(&self) -> Option<String> {
        match self.result.try_recv() {
            Ok(Ok(message) | Err(message)) => Some(message),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some("Proses berhenti tiba-tiba".into()),
        }
    }
}

impl Viewer {
    /// `false` bila proses lain masih berjalan.
    pub(crate) fn start_task(&mut self, task: impl FnOnce() -> Task) -> bool {
        if self.task.is_some() {
            self.toast("Tunggu proses sebelumnya selesai".into(), false);
            return false;
        }
        self.task = Some(task());
        true
    }

    /// Bila proses latar sudah selesai, lepaskan dan tampilkan pesannya. `true` bila selesai.
    pub(crate) fn finish_task(&mut self) -> bool {
        let Some(message) = self.task.as_ref().and_then(Task::finished) else {
            return false;
        };
        self.task = None;
        // Pesan kosong = proses yang hasilnya sudah tampil di tempat lain.
        if !message.is_empty() {
            self.toast(message, false);
        }
        true
    }

    pub(crate) fn task_pill(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.finish_task() {
            return;
        }
        let Some(task) = &self.task else {
            return;
        };
        let done = task.progress.done.load(Ordering::Relaxed);
        let part = task.progress.part.load(Ordering::Relaxed) as f32 / 1000.0;
        let share = ((done as f32 + part) / task.total.max(1) as f32).min(1.0);
        let at = pos2(self.focus_point(canvas).x, canvas.bottom() - 110.0);
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("proses"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    // Tinggi dikunci setinggi tombol agar semua isi satu sumbu tengah.
                    ui.allocate_ui_with_layout(
                        vec2(0.0, tokens::CONTROL_MD),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add_space(8.0);
                            ui.add(egui::Spinner::new().size(14.0));
                            ui.label(&task.label);
                            ui.add(
                                egui::ProgressBar::new(share)
                                    .desired_width(140.0)
                                    .desired_height(6.0),
                            );
                            let percent = format!("{:.0}%", share * 100.0);
                            ui.label(if task.total > 1 {
                                format!("{percent} ({done}/{})", task.total)
                            } else {
                                percent
                            });
                            // Pembatalan dicek antar unit; satu unit tidak bisa dihentikan.
                            if task.total > 1 {
                                cancel =
                                    crate::dialog::button(ui, crate::dialog::Kind::Plain, "Batal")
                                        .clicked();
                            } else {
                                ui.add_space(8.0);
                            }
                        },
                    );
                });
            });
        if cancel {
            task.progress.stop();
        }
        // Angka kemajuan berubah tanpa masukan pengguna.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn task_reports_and_cancels() {
        let task = Task::spawn("uji", 3, egui::Context::default(), |p| {
            let start = Instant::now();
            while !p.cancelled() && start.elapsed() < Duration::from_secs(5) {
                thread::sleep(Duration::from_millis(2));
            }
            Ok(if p.cancelled() { "dibatalkan" } else { "habis" }.into())
        });
        assert!(task.finished().is_none());
        task.progress.stop();
        let start = Instant::now();
        loop {
            if let Some(message) = task.finished() {
                assert_eq!(message, "dibatalkan");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
        }
    }
}
