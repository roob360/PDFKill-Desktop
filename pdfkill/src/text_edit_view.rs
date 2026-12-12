//! Tab Edit di kanvas (desain halaman 32 dan 33): edit teks, cari dan ganti, dan gambar.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Key, Modifiers, Painter, Rect, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};

use crate::dialog::{self, Kind as Button, Size};
use crate::measure::Projection;
use crate::ribbon::Tab;
use crate::text_edit::{Format, PageText, Replaced, replace_all};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, Viewer};
use crate::worker::{Grab, Request};

const COLORS: [(&str, [u8; 3]); 5] = [
    ("Hitam", [0x1b, 0x1a, 0x17]),
    ("Abu-abu", [0x8a, 0x87, 0x7f]),
    ("Merah", [0xd6, 0x45, 0x45]),
    ("Biru", [0x25, 0x63, 0xeb]),
    ("Hijau", [0x2e, 0x8b, 0x57]),
];

/// Gambar seluas ini dari halaman dianggap pindaian: hapus minta konfirmasi.
const WHOLE_PAGE: f64 = 0.9;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TextTool {
    Edit,
    Delete,
    SwapImage,
    RemoveImage,
}

impl TextTool {
    fn images(self) -> bool {
        matches!(self, Self::SwapImage | Self::RemoveImage)
    }
}

/// Potongan yang sedang disunting.
#[derive(Clone)]
struct Draft {
    id: usize,
    text: String,
    format: Format,
    fit: Fit,
}

/// Teks pengganti yang lebih panjang: dibiarkan memanjang atau dikecilkan agar muat.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Fit {
    #[default]
    Free,
    One,
}

pub struct TextEditState {
    pub tool: TextTool,
    /// Halaman yang sudah diurai, berlaku selama `pdf` yang sama.
    cache: Option<(Arc<Vec<u8>>, usize, Option<PageText>)>,
    open: Option<Draft>,
    focus: bool,
    /// Hapus gambar sehalaman menunggu jawaban.
    confirm: bool,
}

type Answer = (Arc<Vec<u8>>, (String, String), Result<Replaced, String>);

/// Dialog Cari dan ganti. Hasilnya dihitung di utas lain selagi diketik, jadi jumlah yang
/// tampil sama dengan yang diterapkan.
pub struct FindReplace {
    find: String,
    with: String,
    typed: Instant,
    slot: Arc<Mutex<Option<Answer>>>,
    answer: Option<Answer>,
    running: bool,
    stop: Arc<AtomicBool>,
}

impl Drop for FindReplace {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Viewer {
    pub(crate) fn set_text_tool(&mut self, tool: TextTool) {
        let same = self.text_tool_is(tool);
        if !same {
            // Satu alat sekali jalan.
            self.markup_state.tool = None;
            self.drag_tool = None;
            self.set_tool(crate::measure::Tool::Select);
        }
        self.image_hit = None;
        self.text_edit = (!same).then_some(TextEditState {
            tool,
            cache: None,
            open: None,
            focus: false,
            confirm: false,
        });
    }

    /// Tombol Warna dan Ukuran huruf: pil yang sama dengan Edit teks.
    pub(crate) fn format_text(&mut self) {
        if !self.text_tool_is(TextTool::Edit) {
            self.set_text_tool(TextTool::Edit);
        }
    }

    pub(crate) fn text_tool_is(&self, tool: TextTool) -> bool {
        self.text_edit.as_ref().is_some_and(|s| s.tool == tool)
    }

    /// Panel Teks terbuka selama ada potongan yang disunting.
    pub(crate) fn text_panel_open(&self) -> bool {
        self.mode == Mode::Edit && self.text_edit.as_ref().is_some_and(|s| s.open.is_some())
    }

    pub(crate) fn picking_image(&self) -> bool {
        self.text_edit.as_ref().is_some_and(|s| s.tool.images())
    }

    /// Dokumen diganti (edit atau urungkan): alat tetap, isian dan hasil urai dibuang.
    pub(crate) fn keep_text_tool(&mut self, state: Option<TextEditState>) {
        self.image_hit = None;
        self.text_edit = state.map(|s| TextEditState {
            cache: None,
            open: None,
            confirm: false,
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

    /// `true` bila klik atau kursor sedang dipakai alat teks atau gambar.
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
        if self.picking_image() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if response.clicked() {
                self.image_hit = None;
                let at = [p[0], p[1], p[0], p[1]];
                self.send(Request::Grab(page, at, Grab::ImageAt));
            }
            return true;
        }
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
            TextTool::Delete => CursorIcon::PointingHand,
            _ => CursorIcon::Text,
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
            if state.tool == TextTool::Delete {
                self.write_text(id, None, Format::default());
            } else {
                state.open = Some(Draft {
                    id,
                    text,
                    format: Format::default(),
                    fit: Fit::Free,
                });
                state.focus = true;
            }
        }
        true
    }

    /// Pasang hasil edit tanpa memindahkan tampilan: halaman dan ukurannya sama.
    pub(crate) fn apply_in_view(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        let (center, zoom) = (self.center, self.zoom);
        self.apply_bytes(bytes)?;
        (self.center, self.zoom) = (center, zoom);
        self.resume = None;
        self.keep_view = true;
        Ok(())
    }

    /// Tulis perubahan ke dokumen di memori; bisa diurungkan.
    fn write_text(&mut self, id: usize, text: Option<&str>, format: Format) {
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
            .write(id, text, format)
            .and_then(|bytes| self.apply_in_view(bytes))
        {
            Ok(()) => self.toast(done.into(), true),
            Err(error) => self.toast(error, false),
        }
        if let Some(state) = &mut self.text_edit {
            state.open = None;
        }
    }

    /// Persegi kotak halaman di layar.
    fn screen_box(&self, view: &Projection, page: usize, [x0, y0, x1, y1]: [f64; 4]) -> Rect {
        Rect::from_two_pos(
            self.to_screen(view, page, [x0, y0]),
            self.to_screen(view, page, [x1, y1]),
        )
    }

    /// Kotak di sekeliling potongan di bawah kursor, atau gambar yang terpilih.
    pub(crate) fn draw_text_edit(&self, painter: &Painter, view: &Projection) {
        let Some(state) = &self.text_edit else {
            return;
        };
        let outline = |area: Rect| {
            painter.rect_stroke(
                area.expand(2.0),
                4.0,
                Stroke::new(1.5, theme::selection(painter.ctx())),
                StrokeKind::Outside,
            );
        };
        if state.tool.images() {
            if let Some((page, rect)) = self.image_hit.filter(|(p, _)| *p < self.sizes.len()) {
                outline(self.screen_box(view, page, rect));
            }
            return;
        }
        let Some((_, index, Some(page))) = &state.cache else {
            return;
        };
        if state.open.is_some() || *index >= self.sizes.len() {
            return;
        }
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        if let Some(run) = hover
            .and_then(|at| self.locate(view, at))
            .filter(|(on, _)| on == index)
            .and_then(|(_, p)| page.at(p))
        {
            outline(self.screen_box(view, *index, run.rect));
        }
    }

    /// Semua yang mengambang milik tab Edit.
    pub(crate) fn text_edit_overlays(&mut self, ctx: &egui::Context, canvas: Rect) {
        self.find_replace_dialog(ctx);
        if !self.text_tool_live() || self.dialogs.any_open() || self.find_replace.is_some() {
            return;
        }
        let view = Projection {
            focus: self.focus_point(canvas),
            center: self.center,
            zoom: self.zoom,
        };
        if self.picking_image() {
            self.image_pill(ctx, &view);
        } else {
            self.text_panel(ctx, canvas);
        }
    }

    fn image_pill(&mut self, ctx: &egui::Context, view: &Projection) {
        let Some((page, rect)) = self.image_hit.filter(|(p, _)| *p < self.sizes.len()) else {
            return;
        };
        let area = self.screen_box(view, page, rect);
        let (mut swap, mut remove) = (false, false);
        egui::Area::new(egui::Id::unique("pil-gambar"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(area.left(), area.bottom() + tokens::SPACE_3))
            .show(ctx, |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        swap = dialog::button(ui, Button::Plain, "Ganti gambar").clicked();
                        remove = dialog::button(ui, Button::Plain, "Hapus").clicked();
                    });
                });
            });
        let (w, h) = self.sizes[page];
        let whole =
            (rect[2] - rect[0]) * (rect[3] - rect[1]) >= WHOLE_PAGE * f64::from(w) * f64::from(h);
        let Some(state) = &mut self.text_edit else {
            return;
        };
        state.confirm |= remove && whole;
        let mut confirmed = false;
        if state.confirm {
            let mut cancel = false;
            let response = dialog::show(ctx, "hapus-gambar", Size::Small, "Hapus gambar", |ui| {
                dialog::text(
                    ui,
                    "Gambar ini menutupi seluruh halaman (halaman pindaian). Halaman akan kosong.",
                );
                dialog::footer(
                    ui,
                    |ui| confirmed = dialog::button(ui, Button::Danger, "Hapus").clicked(),
                    |ui| cancel = dialog::button(ui, Button::Text, "Batal").clicked(),
                );
            });
            if confirmed || cancel || response.should_close() {
                state.confirm = false;
            }
        } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.image_hit = None;
        }
        // Nomor baris menu klik kanan gambar: 4 ganti dari berkas, 7 hapus.
        if swap {
            self.image_action(4);
        } else if confirmed || (remove && !whole) {
            self.image_action(7);
        }
    }

    /// Panel kanan "Teks" (desain halaman 38): isi, font, ukuran, warna, lebar, Hapus dan
    /// Terapkan. Menggantikan pil mengambang.
    fn text_panel(&mut self, ctx: &egui::Context, canvas: Rect) {
        let Some(state) = &self.text_edit else {
            return;
        };
        let (Some((_, index, Some(page))), Some(draft)) = (&state.cache, &state.open) else {
            return;
        };
        let Some(run) = page.run(draft.id) else {
            return;
        };
        let focus = state.focus;
        let (font, original) = (run.font.clone(), run.size.round());
        let own = run.rect[2] - run.rect[0];
        let mut draft = draft.clone();
        let missing = page.missing(draft.id, &draft.text);
        let wide = page.width_of(draft.id, &draft.text).unwrap_or(own);
        // Ukuran huruf yang membuat teks baru selebar yang lama.
        let fitted = (draft.fit == Fit::One && wide > own + 0.5)
            .then(|| (run.size * own / wide).max(4.0).floor());
        let shrunk = fitted.or(draft.format.size);
        let effective = Format {
            size: shrunk,
            ..draft.format
        };
        let after = wide * shrunk.map_or(1.0, |s| s / run.size);
        let clash = page.collides(draft.id, after).map(|r| r.text.clone());
        let changed =
            draft.text != run.text || effective.size.is_some() || effective.color.is_some();
        let ready = missing.is_empty() && !draft.text.is_empty() && changed;
        let _ = index;
        let t = palette(ctx);
        let (mut apply, mut remove, mut cancel, mut enter) = (false, false, false, false);
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        egui::Area::new(egui::Id::unique("panel-teks"))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(color(t.surface))
                    .stroke(Stroke::new(1.0, color(t.line)))
                    .corner_radius(egui::CornerRadius::same(tokens::RADIUS_LG as u8))
                    .shadow(theme::shadow())
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(crate::panel::width() - 38.0);
                        ui.set_height(height - 38.0);
                        ui.label(
                            egui::RichText::new("Teks").font(theme::strong(tokens::FONT_HEADING)),
                        );
                        ui.add_space(tokens::SPACE_2);
                        dialog::caption(ui, "Isi");
                        egui::ScrollArea::vertical()
                            .max_height(112.0)
                            .show(ui, |ui| {
                                // Teks PDF satu baris: Enter menerapkan, bukan menyisipkan baris.
                                let id = egui::Id::NULL.with("isi-teks");
                                if ui.memory(|m| m.has_focus(id))
                                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                                {
                                    enter = true;
                                }
                                let field = ui.add(
                                    egui::TextEdit::multiline(&mut draft.text)
                                        .id(id)
                                        .desired_rows(1)
                                        .desired_width(f32::INFINITY),
                                );
                                if focus {
                                    field.request_focus();
                                }
                            });
                        ui.add_space(tokens::SPACE_2);
                        dialog::caption(ui, "Font");
                        ui.label(format!("{font} (font asli dokumen)"));
                        ui.add_space(tokens::SPACE_2);
                        ui.horizontal(|ui| {
                            size_stepper(ui, original, &mut draft.format.size);
                            ui.separator();
                            swatches(ui, &mut draft.format.color);
                        });
                        ui.add_space(tokens::SPACE_2);
                        dialog::caption(ui, "Lebar");
                        dialog::choices(
                            ui,
                            &mut draft.fit,
                            &[(Fit::Free, "Memanjang"), (Fit::One, "Muat satu baris")],
                        );
                        let note = match fitted {
                            Some(s) => {
                                format!("Huruf dikecilkan ke {s} pt agar muat di {own:.0} pt")
                            }
                            None => format!("Lebar {after:.0} pt dari {own:.0} pt asli"),
                        };
                        dialog::caption(ui, &note);
                        if let Some(c) = missing.first() {
                            warning(ui, t, &format!("Huruf “{c}” tidak ada di font ini."));
                        }
                        if let Some(other) = &clash {
                            warning(ui, t, &format!("Teks ini menimpa “{other}”."));
                        }
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                            let (r, a) = dialog::actions(ui, "Hapus", ("Terapkan", ready));
                            remove = r;
                            apply = a;
                        });
                    });
            });
        apply |= enter;
        cancel |= ctx.input(|i| i.key_pressed(Key::Escape));
        let id = draft.id;
        if remove {
            self.write_text(id, None, Format::default());
        } else if cancel {
            if let Some(state) = &mut self.text_edit {
                state.open = None;
            }
        } else if apply && ready {
            self.write_text(id, Some(&draft.text), effective);
        } else if let Some(state) = &mut self.text_edit {
            state.focus = false;
            state.open = Some(draft);
        }
    }

    pub(crate) fn open_find_replace(&mut self) {
        if self.project.is_none() {
            return;
        }
        self.find_replace = Some(FindReplace {
            find: String::new(),
            with: String::new(),
            typed: Instant::now(),
            slot: Default::default(),
            answer: None,
            running: false,
            stop: Default::default(),
        });
    }

    fn find_replace_dialog(&mut self, ctx: &egui::Context) {
        let (Some(form), Some(project)) = (&mut self.find_replace, &self.project) else {
            return;
        };
        if let Some(answer) = form.slot.lock().ok().and_then(|mut s| s.take()) {
            form.answer = Some(answer);
            form.running = false;
        }
        let key = (form.find.clone(), form.with.clone());
        let current = form
            .answer
            .as_ref()
            .filter(|(pdf, asked, _)| *asked == key && Arc::ptr_eq(pdf, &project.pdf));
        // Tunggu sebentar sesudah ketikan terakhir, agar tidak menghitung tiap huruf.
        let pause = Duration::from_millis(400);
        if current.is_none() && !form.running && !form.find.is_empty() {
            if form.typed.elapsed() >= pause {
                form.running = true;
                let (pdf, key) = (project.pdf.clone(), key.clone());
                let (slot, stop, ctx) = (form.slot.clone(), form.stop.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let result = replace_all(&pdf, &key.0, &key.1, &stop);
                    if let Ok(mut slot) = slot.lock() {
                        *slot = Some((pdf, key, result));
                    }
                    ctx.request_repaint();
                });
            } else {
                ctx.request_repaint_after(pause);
            }
        }
        let ready = current
            .and_then(|(_, _, r)| r.as_ref().ok())
            .is_some_and(|r| r.replaced > 0);
        let (mut cancel, mut apply, mut edited) = (false, false, false);
        let warn = color(palette(ctx).warning_text);
        let response = dialog::show(ctx, "cari-ganti", Size::Small, "Cari dan ganti", |ui| {
            dialog::caption(ui, "Cari");
            let find = dialog::wide_field(ui, &mut form.find, "");
            dialog::autofocus(ui, &find);
            edited |= find.changed();
            dialog::caption(ui, "Ganti dengan");
            edited |= dialog::wide_field(ui, &mut form.with, "").changed();
            ui.add_space(tokens::SPACE_2);
            match current.map(|(_, _, r)| r) {
                _ if form.find.is_empty() => dialog::text(ui, "Huruf besar dan kecil dibedakan."),
                None => dialog::text(ui, "Mencari…"),
                Some(Err(error)) => dialog::text(ui, error),
                Some(Ok(r)) => {
                    let count = format!("{} ditemukan di {} halaman", r.replaced, r.pages);
                    dialog::text(ui, &count);
                    if r.skipped > 0 {
                        let note = format!("{} dilewati: huruf tidak ada di fon", r.skipped);
                        ui.label(egui::RichText::new(note).color(warn));
                    }
                    if r.unread > 0 {
                        let note = format!("{} halaman tidak bisa diperiksa", r.unread);
                        ui.label(egui::RichText::new(note).color(warn));
                    }
                }
            }
            (cancel, apply) = dialog::actions(ui, "Batal", ("Ganti semua", ready));
        });
        if edited {
            form.typed = Instant::now();
        }
        if apply && let Some((_, _, Ok(done))) = form.answer.take() {
            self.find_replace = None;
            match self.apply_in_view(done.bytes) {
                Ok(()) => self.toast(format!("{} diganti", done.replaced), true),
                Err(error) => self.toast(error, false),
            }
        } else if cancel || response.should_close() {
            self.find_replace = None;
        }
    }
}

/// `−  13 pt  +`, langkah 1 poin; kembali ke ukuran asli berarti tidak diubah.
fn size_stepper(ui: &mut Ui, original: f64, size: &mut Option<f64>) {
    let now = size.unwrap_or(original);
    let mut step = 0.0;
    let key = |ui: &mut Ui, label: &str, name: &str| {
        let button = egui::Button::new(label)
            .frame(false)
            .min_size(vec2(28.0, tokens::CONTROL_MD));
        let response = ui.add(button);
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.to_owned()));
        response.clicked()
    };
    if key(ui, "−", "Perkecil huruf") {
        step = -1.0;
    }
    ui.label(format!("{now} pt"));
    if key(ui, "+", "Perbesar huruf") {
        step = 1.0;
    }
    if step != 0.0 {
        let next = (now + step).clamp(1.0, 400.0);
        *size = (next != original).then_some(next);
    }
}

fn warning(ui: &mut Ui, t: &tokens::Theme, text: &str) {
    egui::Frame::new()
        .fill(color(t.warning_soft))
        .stroke(Stroke::new(1.0, color(t.warning)))
        .corner_radius(egui::CornerRadius::same(tokens::RADIUS_CONTROL as u8))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .color(color(t.warning_text))
                    .size(tokens::FONT_LABEL),
            );
        });
}

fn swatches(ui: &mut Ui, chosen: &mut Option<[u8; 3]>) {
    let t = palette(ui.ctx());
    let (ring, edge) = (color(t.accent), color(t.text_2));
    for (name, rgb) in COLORS {
        let (rect, response) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.to_owned()));
        let selected = *chosen == Some(rgb);
        let [r, g, b] = rgb;
        ui.painter()
            .circle_filled(rect.center(), 8.0, Color32::from_rgb(r, g, b));
        // Tepi tipis: hitam tetap terlihat di pil gelap.
        ui.painter()
            .circle_stroke(rect.center(), 8.0, Stroke::new(1.0, edge));
        if selected {
            ui.painter()
                .circle_stroke(rect.center(), 10.5, Stroke::new(1.5, ring));
        }
        if response.on_hover_text(name).clicked() {
            *chosen = (!selected).then_some(rgb);
        }
    }
    // Warna lain lewat pemilih; menunjukkan warna bebas yang sedang dipakai.
    let free = chosen.filter(|c| COLORS.iter().all(|(_, rgb)| rgb != c));
    let [r, g, b] = free.unwrap_or([0xff, 0xff, 0xff]);
    let mut hex = format!("#{r:02x}{g:02x}{b:02x}");
    if crate::color_pick::button(ui, &mut hex, 22.0)
        && let Some(valid) = crate::color_pick::parse_hex(&hex)
        && let Ok(v) = u32::from_str_radix(&valid[1..], 16)
    {
        *chosen = Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
    }
}
