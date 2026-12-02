//! Menu klik kanan di kanvas mode Baca dan Edit (desain: "Klik kanan halaman" dan
//! "Klik kanan objek"). Saat alat gambar aktif klik kanan berarti selesai, tanpa menu.

use eframe::egui::{self, Button};

use crate::dock::Action;
use crate::viewer::{Mode, Viewer};

type Entry = (&'static str, &'static str, Option<Action>);

const READ: &[Entry] = &[
    ("Pilih teks", "", Some(Action::PickText)),
    ("Cari", "Ctrl F", Some(Action::Find)),
    ("Baca nyaring", "", Some(Action::ReadAloud)),
    ("Ambil cuplikan", "", Some(Action::CopyArea)),
    ("Tambah bookmark", "", Some(Action::PageBookmarks)),
    ("Putar tampilan", "", Some(Action::TurnView)),
    ("Edit PDF ini", "", None),
];

/// Klik kanan kanvas Engineering tanpa ukuran terpilih.
const TAKEOFF_EMPTY: &[Entry] = &[
    ("Pilih", "V", Some(Action::Select)),
    ("Geser", "H", Some(Action::Hand)),
    ("Kalibrasi skala", "S", Some(Action::Calibrate)),
    ("Deteksi skala", "", Some(Action::DetectScale)),
    ("Cari simbol", "", Some(Action::FindSymbol)),
];

const PROGRESS_EMPTY: &[Entry] = &[
    ("Pilih", "V", Some(Action::Select)),
    ("Geser", "H", Some(Action::Hand)),
    ("Pilih semua", "", Some(Action::SelectMarks)),
    ("Atur lembar dan tahap", "", Some(Action::SheetSetup)),
    ("Tabel tahap", "", Some(Action::ProgressTable)),
];

const EDIT: &[Entry] = &[
    ("Sorot", "", Some(Action::Highlight)),
    ("Garis bawah", "", Some(Action::Underline)),
    ("Coret", "", Some(Action::Strike)),
    ("Catatan", "", Some(Action::MarkNote)),
    ("Tambah teks", "", Some(Action::InsertText)),
    ("Tambahkan tautan", "", Some(Action::InsertLink)),
];

impl Viewer {
    /// Menu hanya muncul bila tidak ada alat gambar yang sedang dipakai.
    pub(crate) fn canvas_menu(&mut self, ctx: &egui::Context, response: &egui::Response) {
        let idle =
            self.markup_state.tool.is_none() && !self.measuring() && self.drag_tool.is_none();
        let entries = match self.mode {
            Mode::Read => READ,
            Mode::Edit => EDIT,
            Mode::Engineering => {
                let idle = idle && !self.dialogs.any_open() && self.app_form.is_none();
                if self.tab == crate::viewer::PanelTab::Progress {
                    if idle {
                        self.empty_engineering_menu(ctx, response, PROGRESS_EMPTY);
                    }
                } else {
                    self.measure_menu(ctx, response);
                }
                return;
            }
        };
        if !idle || self.dialogs.any_open() || self.app_form.is_some() {
            return;
        }
        let mut chosen: Option<Option<Action>> = None;
        response.context_menu(|ui| {
            for (label, shortcut, action) in entries {
                if ui
                    .add(Button::new(*label).shortcut_text(*shortcut))
                    .clicked()
                {
                    chosen = Some(*action);
                    ui.close();
                }
            }
        });
        match chosen {
            Some(Some(action)) => self.run(ctx, action),
            Some(None) => self.set_mode(Mode::Edit),
            None => {}
        }
    }
}

impl Viewer {
    fn empty_engineering_menu(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        entries: &[Entry],
    ) {
        let mut chosen = None;
        response.context_menu(|ui| {
            for (label, shortcut, action) in entries {
                if ui
                    .add(Button::new(*label).shortcut_text(*shortcut))
                    .clicked()
                {
                    chosen = *action;
                    ui.close();
                }
            }
        });
        if let Some(action) = chosen {
            self.run(ctx, action);
        }
    }

    /// Klik kanan ukuran Takeoff: duplikat, salin ke halaman, deduct, kunci, properti, hapus.
    fn measure_menu(&mut self, ctx: &egui::Context, response: &egui::Response) {
        let idle =
            self.markup_state.tool.is_none() && !self.measuring() && self.drag_tool.is_none();
        if !idle
            || self.tab != crate::viewer::PanelTab::Takeoff
            || self.dialogs.any_open()
            || self.app_form.is_some()
        {
            return;
        }
        let Some(project) = &self.project else { return };
        let Some(m) = self
            .drawing
            .selected
            .and_then(|id| project.takeoff.data.measures.iter().find(|m| m.id == id))
            .cloned()
        else {
            self.empty_engineering_menu(ctx, response, TAKEOFF_EMPTY);
            return;
        };
        let Some(item) = project.takeoff.item(m.item_id).cloned() else {
            return;
        };
        let mut pick = None;
        response.context_menu(|ui| {
            for (n, label, shortcut) in [
                (0, "Duplikat", "Ctrl D"),
                (1, "Salin ke halaman", ""),
                (
                    2,
                    if m.deduct {
                        "Jadikan tambahan"
                    } else {
                        "Jadikan deduct"
                    },
                    "D",
                ),
                (3, if item.locked { "Buka kunci" } else { "Kunci" }, ""),
                (4, "Properti", ""),
                (5, "Hapus", "Del"),
            ] {
                if ui.add(Button::new(label).shortcut_text(shortcut)).clicked() {
                    pick = Some(n);
                    ui.close();
                }
            }
        });
        let Some(project) = &mut self.project else {
            return;
        };
        match pick {
            Some(0) => {
                let moved = m.pts.iter().map(|p| [p[0] + 12.0, p[1] + 12.0]).collect();
                if let Some(id) = project
                    .takeoff
                    .add_measure(m.item_id, m.page, moved, m.deduct)
                {
                    let (height, depth, extra) = (m.height, m.depth, m.extra.clone());
                    project.takeoff.edit_measure(id, |c| {
                        c.height = height;
                        c.depth = depth;
                        c.extra = extra;
                    });
                    self.drawing.selected = Some(id);
                }
            }
            Some(1) => self.run(ctx, Action::CopyPages),
            Some(2) => {
                project.takeoff.edit_measure(m.id, |c| c.deduct = !c.deduct);
            }
            Some(3) => project
                .takeoff
                .update_item(item.id, |i| i.locked = !i.locked),
            Some(4) => self.open_item_properties(&item),
            Some(5) => self.delete_selected(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_follow_design_lists() {
        assert_eq!(READ.len(), 7);
        assert_eq!(EDIT.len(), 6);
    }
}
