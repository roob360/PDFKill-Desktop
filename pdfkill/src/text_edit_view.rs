//! Alat Edit teks dan Hapus teks di kanvas (desain halaman 32).

use std::sync::Arc;

use eframe::egui::{
    self, CursorIcon, FontId, Key, Painter, Rect, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::dialog::{self, Kind as Button};
use crate::measure::Projection;
use crate::ribbon::Tab;
use crate::text_edit::PageText;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, Viewer};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TextTool {
    Edit,
    Delete,
}

pub struct TextEditState {
    pub tool: TextTool,
    /// Halaman yang sudah diurai, berlaku selama `pdf` yang sama.
    cache: Option<(Arc<Vec<u8>>, usize, Option<PageText>)>,
    /// Potongan yang sedang disunting dan isinya.
    open: Option<(usize, String)>,
    focus: bool,
}

impl Viewer {
    pub(crate) fn set_text_tool(&mut self, tool: TextTool) {
        let same = self.text_edit.as_ref().is_some_and(|s| s.tool == tool);
        if !same {
            // Satu alat sekali jalan.
            self.markup_state.tool = None;
            self.drag_tool = None;
            self.set_tool(crate::measure::Tool::Select);
        }
        self.text_edit = (!same).then_some(TextEditState {
            tool,
            cache: None,
            open: None,
            focus: false,
        });
    }

    pub(crate) fn text_tool_is(&self, tool: TextTool) -> bool {
        self.text_edit.as_ref().is_some_and(|s| s.tool == tool)
    }

    /// Dokumen diganti (edit atau urungkan): alat tetap, isian dan hasil urai dibuang.
    pub(crate) fn keep_text_tool(&mut self, state: Option<TextEditState>) {
        self.text_edit = state.map(|s| TextEditState {
            cache: None,
            open: None,
            ..s
        });
    }

    /// Alat teks hanya hidup di tab Edit; pindah tab atau mode mematikannya.
    fn text_tool_live(&mut self) -> bool {
        if self.text_edit.is_some() && (self.mode != Mode::Edit || self.ribbon_tab() != Tab::Text) {
            self.text_edit = None;
        }
        self.text_edit.is_some()
    }

    /// Urai halaman `page` sekali; gagal diberi tahu sekali saja.
    fn load_text(&mut self, page: usize) {
        let (Some(project), Some(state)) = (&self.project, &mut self.text_edit) else {
            return;
        };
        let fresh = state
            .cache
            .as_ref()
            .is_some_and(|(pdf, at, _)| *at == page && Arc::ptr_eq(pdf, &project.pdf));
        if fresh {
            return;
        }
        let pdf = project.pdf.clone();
        let (text, error) = match PageText::open(&pdf, page) {
            Ok(text) if text.runs.is_empty() => (
                Some(text),
                Some("Halaman ini tidak punya teks yang bisa diedit".to_owned()),
            ),
            Ok(text) => (Some(text), None),
            Err(error) => (None, Some(error)),
        };
        state.cache = Some((pdf, page, text));
        state.open = None;
        if let Some(error) = error {
            self.toast(error, false);
        }
    }

    /// `true` bila klik atau kursor sedang dipakai alat teks.
    pub(crate) fn text_edit_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        if !self.text_tool_live() {
            return false;
        }
        let Some((page, p)) = response.hover_pos().and_then(|at| self.locate(view, at)) else {
            return false;
        };
        // Isian yang terbuka memegang halamannya sampai ditutup.
        let busy = self
            .text_edit
            .as_ref()
            .and_then(|s| s.open.as_ref().and(s.cache.as_ref()).map(|(_, at, _)| *at));
        if busy.is_some_and(|at| at != page) {
            return false;
        }
        // Urai halaman besar bisa setengah detik: baru dikerjakan saat diklik, bukan saat
        // kursor lewat.
        if response.clicked() {
            self.load_text(page);
        }
        let Some(state) = &mut self.text_edit else {
            return false;
        };
        ui.ctx().set_cursor_icon(match state.tool {
            TextTool::Edit => CursorIcon::Text,
            TextTool::Delete => CursorIcon::PointingHand,
        });
        let Some((id, text)) = state
            .cache
            .as_ref()
            .filter(|(_, at, _)| *at == page)
            .and_then(|(_, _, page)| page.as_ref()?.at(p))
            .map(|r| (r.id, r.text.clone()))
        else {
            return true;
        };
        if response.clicked() {
            match state.tool {
                TextTool::Edit => {
                    state.open = Some((id, text));
                    state.focus = true;
                }
                TextTool::Delete => self.write_text(id, None),
            }
        }
        true
    }

    /// Pasang hasil edit tanpa memindahkan tampilan: halaman dan ukurannya sama.
    pub(crate) fn apply_text(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        let (center, zoom) = (self.center, self.zoom);
        self.apply_bytes(bytes)?;
        (self.center, self.zoom) = (center, zoom);
        self.resume = None;
        self.keep_view = true;
        Ok(())
    }

    /// Tulis perubahan ke dokumen di memori; bisa diurungkan.
    fn write_text(&mut self, id: usize, text: Option<&str>) {
        let Some(page) = self
            .text_edit
            .as_mut()
            .and_then(|s| s.cache.take())
            .and_then(|(_, _, page)| page)
        else {
            return;
        };
        let done = if text.is_some() {
            "Teks diubah"
        } else {
            "Teks dihapus"
        };
        match page
            .write(id, text)
            .and_then(|bytes| self.apply_text(bytes))
        {
            Ok(()) => self.toast(done.into(), true),
            Err(error) => self.toast(error, false),
        }
        if let Some(state) = &mut self.text_edit {
            state.open = None;
        }
    }

    /// Kotak di sekeliling potongan di bawah kursor.
    pub(crate) fn draw_text_edit(&self, painter: &Painter, view: &Projection) {
        let Some(state) = &self.text_edit else {
            return;
        };
        let Some((_, index, Some(page))) = &state.cache else {
            return;
        };
        if state.open.is_some() || *index >= self.sizes.len() {
            return;
        }
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        let Some(run) = hover
            .and_then(|at| self.locate(view, at))
            .filter(|(on, _)| on == index)
            .and_then(|(_, p)| page.at(p))
        else {
            return;
        };
        let [x0, y0, x1, y1] = run.rect;
        let area = Rect::from_two_pos(
            self.to_screen(view, *index, [x0, y0]),
            self.to_screen(view, *index, [x1, y1]),
        );
        painter.rect_stroke(
            area.expand(2.0),
            4.0,
            Stroke::new(1.5, theme::selection(painter.ctx())),
            StrokeKind::Outside,
        );
    }

    /// Isian di atas potongan terpilih dan pil Batal/Terapkan di bawahnya.
    pub(crate) fn text_edit_box(&mut self, ctx: &egui::Context, canvas: Rect) {
        if !self.text_tool_live() || self.dialogs.any_open() {
            return;
        }
        let view = Projection {
            focus: self.focus_point(canvas),
            center: self.center,
            zoom: self.zoom,
        };
        let Some(state) = &self.text_edit else {
            return;
        };
        let (Some((_, index, Some(page))), Some((id, buffer))) = (&state.cache, &state.open) else {
            return;
        };
        let Some(run) = page.run(*id) else {
            return;
        };
        let (id, index, focus) = (*id, *index, state.focus);
        let [x0, y0, x1, y1] = run.rect;
        let area = Rect::from_two_pos(
            self.to_screen(&view, index, [x0, y0]),
            self.to_screen(&view, index, [x1, y1]),
        );
        let label = format!("{} · {} pt", run.font, run.size.round());
        let mut text = buffer.clone();
        let missing = page.missing(id, &text);
        let changed = text != run.text;
        let ready = missing.is_empty() && !text.is_empty() && changed;
        let t = palette(ctx);
        let (mut apply, mut cancel) = (false, false);
        egui::Area::new(egui::Id::unique("isian-teks"))
            .order(egui::Order::Foreground)
            .fixed_pos(area.min - vec2(4.0, 3.0))
            .show(ctx, |ui| {
                let size = (area.height() * 0.8).clamp(11.0, 72.0);
                let field = ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .font(FontId::proportional(size))
                        .desired_width((area.width() + 24.0).max(96.0)),
                );
                if focus {
                    field.request_focus();
                }
                if field.lost_focus() {
                    apply = ui.input(|i| i.key_pressed(Key::Enter));
                }
                cancel = ui.input(|i| i.key_pressed(Key::Escape));
            });
        let below = pos2(area.left() - 4.0, area.bottom() + tokens::SPACE_3);
        egui::Area::new(egui::Id::unique("pil-teks"))
            .order(egui::Order::Foreground)
            .fixed_pos(below)
            .show(ctx, |ui| {
                let mut frame = crate::shell::floating(ui);
                if !missing.is_empty() {
                    frame = frame
                        .fill(color(t.warning_soft))
                        .stroke(Stroke::new(1.0, color(t.warning)));
                }
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Tinggi baris setinggi tombol, agar tulisan ikut di tengah.
                        ui.set_min_height(tokens::CONTROL_MD);
                        let note = match missing.first() {
                            Some(c) => {
                                egui::RichText::new(format!("Huruf “{c}” tidak ada di fon ini"))
                                    .color(color(t.warning_text))
                            }
                            None => egui::RichText::new(label).color(color(t.text_2)),
                        };
                        ui.label(note.size(tokens::FONT_LABEL));
                        ui.add_space(tokens::SPACE_3);
                        cancel |= dialog::button(ui, Button::Plain, "Batal").clicked();
                        ui.add_enabled_ui(ready, |ui| {
                            apply |= dialog::button(ui, Button::Primary, "Terapkan").clicked();
                        });
                    });
                });
            });
        if cancel {
            if let Some(state) = &mut self.text_edit {
                state.open = None;
            }
        } else if apply && ready {
            self.write_text(id, Some(&text));
        } else if let Some(state) = &mut self.text_edit {
            // Enter tanpa perubahan yang sah: isian tetap terbuka.
            state.focus = apply;
            state.open = Some((id, text));
        }
    }
}
