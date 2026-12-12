//! Banyak tab berkas: tiap tab satu `Viewer` utuh (dokumen, pekerja gambar, riwayat urungkan
//! sendiri). Hanya tab aktif yang digambar. Layar: desain bab 22 "Banyak tab berkas" — tab
//! 152 px, sampai lima tampak, sisanya di menu `+N`.

use eframe::egui::{self, CornerRadius, Frame, Margin};

use crate::theme::{color, palette, tokens};
use crate::viewer::Viewer;

/// Tab yang tampak sekaligus; sisanya masuk menu `+N`.
pub const VISIBLE: usize = 5;
const TAB_WIDTH: f32 = 152.0;

#[derive(Clone, Debug, PartialEq)]
pub struct TabInfo {
    pub name: String,
    pub dirty: bool,
}

/// Permintaan dari bilah judul kepada `Workspace`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabAction {
    Switch(usize),
    Close(usize),
    /// Tutup semua tab lain yang tidak punya perubahan.
    CloseOthers,
    New,
}

pub struct Workspace {
    tabs: Vec<Viewer>,
    active: usize,
}

/// Tab yang tampak: jendela `VISIBLE` tab yang memuat tab aktif; sisanya tersembunyi.
pub fn visible_range(count: usize, active: usize) -> std::ops::Range<usize> {
    let start = if active < VISIBLE {
        0
    } else {
        active + 1 - VISIBLE
    };
    start..(start + VISIBLE).min(count)
}

impl Workspace {
    pub fn new(first: Viewer) -> Self {
        Self {
            tabs: vec![first],
            active: 0,
        }
    }

    /// Pindah tab; server kendali luar dan pengaturan ikut pindah.
    fn switch(&mut self, to: usize) {
        if to == self.active || to >= self.tabs.len() {
            return;
        }
        let control = self.tabs[self.active].control.take();
        let settings = self.tabs[self.active].ribbon.settings.clone();
        self.active = to;
        let now = &mut self.tabs[to];
        now.control = control;
        now.ribbon.settings = settings;
    }

    fn new_tab(&mut self, ctx: &egui::Context) {
        let mut viewer = Viewer::new(ctx.clone(), None);
        viewer.choose_file();
        if viewer.name.is_empty() {
            return; // dibatalkan
        }
        self.tabs.push(viewer);
        let last = self.tabs.len() - 1;
        self.switch(last);
    }

    fn close_tab(&mut self, at: usize) {
        self.tabs.remove(at);
        if self.active >= at && self.active > 0 {
            self.active -= 1;
        }
        // Server kendali luar tidak boleh ikut terbuang bersama tab yang ditutup.
    }

    /// Jendela hendak ditutup: tab lain yang belum disimpan ditanyakan satu per satu.
    fn guard_quit(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        let other = (0..self.tabs.len())
            .find(|&i| i != self.active && self.tabs[i].dirty() && !self.tabs[i].is_quitting());
        // Tab aktif yang kotor ditanyakan oleh Viewer-nya sendiri; sesudah itu giliran tab lain.
        let active = &self.tabs[self.active];
        if let Some(i) = other
            && (!active.dirty() || active.is_quitting())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.switch(i);
            self.tabs[i].ask_quit();
        }
    }
}

impl eframe::App for Workspace {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.guard_quit(&ctx);
        let strip: Vec<TabInfo> = self
            .tabs
            .iter()
            .map(|v| TabInfo {
                name: v.name.clone(),
                dirty: v.dirty(),
            })
            .collect();
        let active = self.active;
        // Ctrl+W tutup tab, Ctrl+Tab dan Ctrl+Shift+Tab ganti tab.
        let (close, next, prev) = ctx.input_mut(|i| {
            use egui::{Key, Modifiers};
            (
                i.consume_key(Modifiers::COMMAND, Key::W),
                i.consume_key(Modifiers::CTRL, Key::Tab),
                i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab),
            )
        });
        // Berkas pertama yang diseret dibuka `Viewer` aktif; sisanya jadi tab baru.
        let extra: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| {
                    p.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("pdf") || e.eq_ignore_ascii_case("pkp")
                    })
                })
                .skip(1)
                .collect()
        });
        for path in extra {
            let mut viewer = Viewer::new(ctx.clone(), None);
            viewer.open(path);
            if !viewer.name.is_empty() {
                self.tabs.push(viewer);
            }
        }
        let viewer = &mut self.tabs[active];
        viewer.tab_strip = strip;
        viewer.tab_active = active;
        viewer.show(ui);
        let blocked = viewer.dialogs.any_open();
        let mut action = viewer.tab_action.take();
        let new_tab = viewer.new_tab_request.take();
        if close && !blocked {
            viewer.request_close();
        }
        let emptied = std::mem::take(&mut viewer.just_closed);
        let count = self.tabs.len();
        if action.is_none() && !blocked && count > 1 {
            action = if next {
                Some(TabAction::Switch((active + 1) % count))
            } else if prev {
                Some(TabAction::Switch((active + count - 1) % count))
            } else {
                None
            };
        }
        match action {
            Some(TabAction::Switch(i)) => self.switch(i),
            Some(TabAction::Close(i)) => {
                if self.tabs[i].dirty() {
                    self.switch(i);
                    self.tabs[i].request_close();
                } else {
                    self.close_tab(i);
                }
            }
            Some(TabAction::New) => self.new_tab(&ctx),
            Some(TabAction::CloseOthers) => {
                let mut at = self.tabs.len();
                while at > 0 {
                    at -= 1;
                    if at != self.active && !self.tabs[at].dirty() {
                        self.tabs.remove(at);
                        if at < self.active {
                            self.active -= 1;
                        }
                    }
                }
            }
            None => {}
        }
        if let Some(path) = new_tab {
            let mut viewer = Viewer::new(ctx.clone(), None);
            viewer.open(path);
            if !viewer.name.is_empty() {
                self.tabs.push(viewer);
                let last = self.tabs.len() - 1;
                self.switch(last);
            }
        }
        // Tab yang dokumennya baru ditutup hilang, kecuali satu-satunya.
        if emptied && self.tabs.len() > 1 {
            let at = self.active;
            let control = self.tabs[at].control.take();
            self.close_tab(at);
            self.tabs[self.active].control = control;
        }
    }
}

/// Titik biru "perubahan belum disimpan", di kiri tanda silang agar tidak menimpa nama berkas.
fn dirty_dot(ui: &mut egui::Ui) {
    let t = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    response.on_hover_text("Ada perubahan belum disimpan");
    ui.painter()
        .circle_filled(rect.center(), 4.0, color(t.accent));
}

/// Tanda silang tab: kotak 20 px yang menyala saat disorot dan lebih gelap saat ditekan.
fn close_button(ui: &mut egui::Ui) -> bool {
    let t = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Tutup dokumen");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, "Tutup dokumen".to_owned())
    });
    let (fill, ink) = if response.is_pointer_button_down_on() {
        (color(t.hover).gamma_multiply(1.6), color(t.text))
    } else if response.hovered() {
        (color(t.hover), color(t.text))
    } else {
        (egui::Color32::TRANSPARENT, color(t.text_2))
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    crate::icons::paint(ui, crate::icons::Icon::Cross, rect, 12.0, ink);
    response.clicked()
}

impl Viewer {
    /// Deretan tab di bilah judul; yang aktif memakai keadaan hidup `self`.
    pub(crate) fn tab_strip_ui(&mut self, ui: &mut egui::Ui) {
        let t = palette(ui.ctx());
        let count = self.tab_strip.len().max(1);
        let active = self.tab_active.min(count - 1);
        let range = visible_range(count, active);
        for i in range.clone() {
            let (name, dirty) = if i == active {
                (
                    self.name.clone(),
                    self.project.as_ref().is_some_and(|p| p.dirty()),
                )
            } else {
                self.tab_strip
                    .get(i)
                    .map(|t| (t.name.clone(), t.dirty))
                    .unwrap_or_default()
            };
            if name.is_empty() {
                continue;
            }
            let fill = if i == active {
                color(t.accent_soft)
            } else {
                color(t.surface_2)
            };
            let mut close = false;
            let mut pick = false;
            Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(tokens::RADIUS_CONTROL as u8))
                .inner_margin(Margin::symmetric(12, 5))
                .show(ui, |ui| {
                    ui.set_width(TAB_WIDTH - 24.0);
                    ui.horizontal(|ui| {
                        let title = if i == active {
                            egui::RichText::new(name.clone()).color(color(t.accent))
                        } else {
                            egui::RichText::new(name.clone())
                        };
                        // Silang dan titik dipasang dulu dari kanan; nama berkas memakai sisa lebar.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = close_button(ui);
                            if dirty {
                                dirty_dot(ui);
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let label = ui.add(
                                        egui::Label::new(title)
                                            .truncate()
                                            .selectable(false)
                                            .sense(egui::Sense::click()),
                                    );
                                    pick = label.clicked();
                                },
                            );
                        });
                    });
                });
            if close && i == active {
                self.request_close();
            } else if close {
                self.tab_action = Some(TabAction::Close(i));
            } else if pick && i != active {
                self.tab_action = Some(TabAction::Switch(i));
            }
        }
        let hidden: Vec<usize> = (0..count).filter(|i| !range.contains(i)).collect();
        if !hidden.is_empty() {
            let more = ui.add(egui::Button::new(format!("+{} ▾", hidden.len())).frame(false));
            egui::Popup::menu(&more).show(|ui| {
                for i in hidden {
                    let name = self.tab_strip.get(i).map(|t| t.name.as_str()).unwrap_or("");
                    if ui.button(name).clicked() {
                        self.tab_action = Some(TabAction::Switch(i));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Tutup tab lain").clicked() {
                    self.tab_action = Some(TabAction::CloseOthers);
                    ui.close();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_tabs_show_and_active_stays_visible() {
        assert_eq!(visible_range(3, 0), 0..3);
        assert_eq!(visible_range(8, 2), 0..5);
        assert_eq!(visible_range(8, 6), 2..7);
        assert!(visible_range(8, 7).contains(&7));
        assert_eq!(visible_range(8, 7).len(), VISIBLE);
    }
}
