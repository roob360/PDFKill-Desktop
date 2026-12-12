//! Panel Komentar (desain halaman 31): daftar markup, saring, lompat, hapus, dan ratakan.

use std::path::Path;

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Layout, Margin, Rect, Sense, Stroke, Ui, pos2, vec2,
};

use crate::dialog::{self, Kind as Button, Size};
use crate::markup::Annot;
use crate::markup_view::MarkupTool;
use crate::measure::swatch;
use crate::panel::width;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, Viewer};

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Filter {
    #[default]
    All,
    Page,
    Hidden,
}

impl Filter {
    pub fn shows(self, a: &Annot, page: usize) -> bool {
        match self {
            Self::All => true,
            Self::Page => a.page == page,
            Self::Hidden => a.hidden,
        }
    }
}

#[derive(Default)]
pub struct Comments {
    /// Dibuat otomatis oleh tab ribbon Markup: tampil hanya selama tab itu aktif.
    auto: bool,
    filter: Filter,
    /// Yang menunggu konfirmasi Hapus semua.
    removing: Vec<u64>,
}

/// Tulisan satu baris: isi catatan dan stempel lebih berguna daripada nama jenisnya.
fn row_text(a: &Annot) -> String {
    let first = a.text.as_deref().and_then(|t| t.lines().next());
    match (a.kind.as_str(), first) {
        ("note", Some(text)) => text.to_owned(),
        ("stamp", Some(text)) => format!("Stempel {text}"),
        _ => a.label().to_owned(),
    }
}

impl Viewer {
    pub(crate) fn toggle_comments(&mut self) {
        if self.comments.take().is_none() && self.project.is_some() {
            self.layers = None;
            self.comments = Some(Comments::default());
        }
    }

    /// Panel hasil tinjauan (OCR, grid, tag) memegang isi yang belum diterapkan, jadi
    /// didahulukan.
    pub(crate) fn comments_shown(&self) -> bool {
        self.comments
            .as_ref()
            .is_some_and(|c| !c.auto || self.markup_tab_active())
            && self.mode != Mode::Read
            && self.layers.is_none()
            && self.ocr_review.is_none()
            && self.grid_review.is_none()
            && self.tag_review.is_none()
    }

    /// Tab ribbon Markup (Engineering) sedang aktif dan panel kanan terbuka: daftar markup
    /// menggantikan panel Takeoff yang kosong (desain halaman 37, usulan 4).
    pub(crate) fn markup_tab_active(&self) -> bool {
        self.mode == Mode::Engineering
            && self.right_panel
            && self.project.is_some()
            && self.ribbon_tab() == crate::ribbon::Tab::Markup
    }

    /// Salinan PDF dengan markup tampil menyatu ke isi halaman; berkas sumber tetap.
    pub(crate) fn write_flat_markup(&mut self, path: &Path) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let data = &project.markup.data;
        if !data.show || data.items.iter().all(|a| a.hidden) {
            return Err("Tidak ada markup tampil untuk diratakan".into());
        }
        let bytes = self.bake_markup((*project.pdf).clone())?;
        self.write_copy(path, &bytes)
    }

    fn ask_flat_markup(&mut self) {
        let Some(path) = self.save_picker("rata", "pdf") else {
            return;
        };
        match self.write_flat_markup(&path) {
            Ok(()) => self.toast_file("PDF baru disimpan".into(), &path),
            Err(error) => self.toast(error, false),
        }
    }

    fn jump_to_markup(&mut self, id: u64) {
        let Some(project) = &mut self.project else {
            return;
        };
        let Some((page, hidden)) = project.markup.item(id).map(|a| (a.page, a.hidden)) else {
            return;
        };
        // Yang tersembunyi tidak bisa terpilih: tampilkan dulu.
        if hidden {
            project.markup.set_hidden(id, false);
        }
        if self.markup_state.tool != Some(MarkupTool::Select) {
            self.set_markup_tool(MarkupTool::Select);
        }
        self.markup_state.selected = Some(id);
        self.go_to(page);
    }

    pub(crate) fn comments_panel(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.comments.is_none() && self.markup_tab_active() && self.project.is_some() {
            self.comments = Some(Comments {
                auto: true,
                ..Comments::default()
            });
        }
        if !self.comments_shown() {
            return;
        }
        let t = palette(ui.ctx());
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        egui::Area::new(egui::Id::unique("panel-komentar"))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(color(t.surface))
                    .stroke(Stroke::new(1.0, color(t.line)))
                    .corner_radius(CornerRadius::same(tokens::RADIUS_LG as u8))
                    .shadow(theme::shadow())
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(width() - 38.0);
                        ui.set_height(height - 38.0);
                        self.comments_content(ui);
                    });
            });
        self.remove_dialog(ui.ctx());
    }

    fn comments_content(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let page = self.page_at(self.center.1);
        let selected = self.markup_state.selected;
        let (Some(comments), Some(project)) = (&mut self.comments, &self.project) else {
            return;
        };
        let items = &project.markup.data.items;
        let title = if comments.auto { "Markup" } else { "Komentar" };
        ui.label(egui::RichText::new(title).font(theme::strong(tokens::FONT_HEADING)));
        ui.label(
            egui::RichText::new(format!("{} markup di dokumen ini", items.len()))
                .color(color(t.text_2))
                .size(tokens::FONT_CAPTION),
        );
        ui.add_space(tokens::SPACE_2);
        dialog::choices(
            ui,
            &mut comments.filter,
            &[
                (Filter::All, "Semua"),
                (Filter::Page, "Halaman ini"),
                (Filter::Hidden, "Tersembunyi"),
            ],
        );
        ui.add_space(tokens::SPACE_2);
        let mut listed: Vec<&Annot> = items
            .iter()
            .filter(|a| comments.filter.shows(a, page))
            .collect();
        listed.sort_by_key(|a| a.page);
        let mut clicked = None;
        let list = (ui.available_height() - tokens::CONTROL_MD - tokens::SPACE_2).max(60.0);
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if listed.is_empty() {
                    dialog::text(
                        ui,
                        match comments.filter {
                            Filter::All => "Belum ada markup.",
                            Filter::Page => "Tidak ada markup di halaman ini.",
                            Filter::Hidden => "Tidak ada yang tersembunyi.",
                        },
                    );
                }
                for a in &listed {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    let name = row_text(a);
                    let sheet = format!("Hal {}", a.page + 1);
                    let spoken = format!("{name}, {sheet}");
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, spoken.clone())
                    });
                    let back = if selected == Some(a.id) {
                        Some(t.accent_soft)
                    } else {
                        response.hovered().then_some(t.hover)
                    };
                    if let Some(back) = back {
                        ui.painter()
                            .rect_filled(rect, tokens::RADIUS_CONTROL, color(back));
                    }
                    let dot = Rect::from_center_size(
                        pos2(rect.left() + 15.0, rect.center().y),
                        vec2(10.0, 10.0),
                    );
                    ui.painter().rect_filled(dot, 3.0, swatch(a.color()));
                    let ink = color(if a.hidden { t.text_2 } else { t.text });
                    let label = Rect::from_min_max(
                        pos2(rect.left() + 30.0, rect.top()),
                        pos2(rect.right() - 60.0, rect.bottom()),
                    );
                    ui.painter_at(label).text(
                        label.left_center(),
                        Align2::LEFT_CENTER,
                        name,
                        theme::body(tokens::FONT_BODY),
                        ink,
                    );
                    ui.painter().text(
                        pos2(rect.right() - 12.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        sheet,
                        theme::body(tokens::FONT_LABEL),
                        color(t.text_2),
                    );
                    if response.clicked() {
                        clicked = Some(a.id);
                    }
                }
            });
        let ids: Vec<u64> = listed.iter().map(|a| a.id).collect();
        let flat = project.markup.data.show && items.iter().any(|a| !a.hidden);
        let (remove, flatten) = ui
            .with_layout(Layout::bottom_up(Align::Min), |ui| {
                dialog::pair_danger(ui, ("Hapus semua", !ids.is_empty()), ("Ratakan", flat))
            })
            .inner;
        if remove {
            comments.removing = ids;
        }
        if let Some(id) = clicked {
            self.jump_to_markup(id);
        }
        if flatten {
            self.ask_flat_markup();
        }
    }

    fn remove_dialog(&mut self, ctx: &egui::Context) {
        let count = self.comments.as_ref().map_or(0, |c| c.removing.len());
        if count == 0 {
            return;
        }
        let (mut remove, mut cancel) = (false, false);
        let response = dialog::show(ctx, "hapus-komentar", Size::Small, "Hapus markup", |ui| {
            dialog::text(ui, &format!("{count} markup di daftar akan dihapus."));
            dialog::footer(
                ui,
                |ui| remove = dialog::button(ui, Button::Danger, "Hapus").clicked(),
                |ui| cancel = dialog::button(ui, Button::Text, "Batal").clicked(),
            );
        });
        if !(remove || cancel || response.should_close()) {
            return;
        }
        let Some(comments) = &mut self.comments else {
            return;
        };
        let ids = std::mem::take(&mut comments.removing);
        if remove && let Some(project) = &mut self.project {
            project.markup.remove_many(&ids);
            self.markup_state.selected = None;
            self.toast(format!("{} markup dihapus", ids.len()), true);
        }
    }
}
