//! Dialog pembaruan (rancangan: desain/pembaruan/PDFKill-Pembaruan.figcraft).

use std::sync::atomic::Ordering;
use std::time::Duration;

use eframe::egui;

use crate::dialog::{self, Kind, Size};
use crate::pdfkill_updater::{self as up, State};
use crate::viewer::Viewer;

impl Viewer {
    /// Versi baru, mengunduh, sudah terbaru, atau galat. Diam saat tidak ada yang dilaporkan.
    pub(crate) fn updater_dialog(&mut self, ctx: &egui::Context) {
        let state = up::state();
        let title = match &state {
            State::Idle | State::Checking => return,
            State::Available(i) => format!("PDFKill {} tersedia", i.version),
            State::Downloading(i) => format!("Mengunduh PDFKill {}", i.version),
            State::UpToDate(_) => "Sudah versi terbaru".to_owned(),
            State::Failed(_) => "Tidak bisa memeriksa pembaruan".to_owned(),
        };
        let (mut later, mut go, mut retry) = (false, false, false);
        let response = dialog::show(ctx, "pembaruan", Size::Medium, &title, |ui| match &state {
            State::Available(info) => {
                let current = up::current();
                dialog::text(
                    ui,
                    &format!(
                        "Anda memakai versi {current}. Pembaruan diunduh lalu dipasang; pekerjaan yang belum disimpan akan ditanyakan dulu."
                    ),
                );
                let notes: String = info.notes.chars().take(4000).collect();
                if !notes.trim().is_empty() {
                    dialog::caption(ui, "Yang baru di versi ini");
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| dialog::note_box(ui, notes.trim()));
                }
                dialog::footer(
                    ui,
                    |ui| later = dialog::button(ui, Kind::Plain, "Nanti").clicked(),
                    |ui| go = dialog::button(ui, Kind::Primary, "Perbarui sekarang").clicked(),
                );
            }
            State::Downloading(_) => {
                let done = up::shared().done.load(Ordering::Relaxed);
                let total = up::shared().total.load(Ordering::Relaxed);
                let fraction = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                let accent = crate::theme::color(crate::theme::palette(ui.ctx()).accent);
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_height(8.0)
                        .fill(accent),
                );
                let mb = |n: u64| format!("{:.1}", n as f64 / 1_048_576.0).replace('.', ",");
                dialog::caption(
                    ui,
                    &if total > 0 {
                        format!(
                            "{:.0}%  ·  {} dari {} MB",
                            fraction * 100.0,
                            mb(done),
                            mb(total)
                        )
                    } else {
                        format!("{} MB", mb(done))
                    },
                );
                dialog::footer(
                    ui,
                    |_| {},
                    |ui| later = dialog::button(ui, Kind::Plain, "Batal").clicked(),
                );
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            State::UpToDate(version) => {
                dialog::text(ui, &format!("PDFKill {version} adalah versi terbaru."));
                dialog::footer(
                    ui,
                    |_| {},
                    |ui| later = dialog::button(ui, Kind::Primary, "Selesai").clicked(),
                );
            }
            State::Failed(error) => {
                dialog::text(
                    ui,
                    &format!("{error}. Aplikasi tetap bisa dipakai seperti biasa."),
                );
                dialog::footer(
                    ui,
                    |ui| later = dialog::button(ui, Kind::Plain, "Tutup").clicked(),
                    |ui| retry = dialog::button(ui, Kind::Primary, "Coba lagi").clicked(),
                );
            }
            State::Idle | State::Checking => {}
        });
        let closing = later || response.should_close();
        if closing {
            if matches!(state, State::Downloading(_)) {
                up::shared().cancel.store(true, Ordering::Relaxed);
            } else {
                up::set_state(State::Idle);
            }
        }
        if retry {
            up::set_state(State::Idle);
            up::start_check(ctx, true);
        }
        if let (true, State::Available(info)) = (go, state) {
            up::start_download(ctx, info);
        }
    }
}
