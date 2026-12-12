//! Tab Edit di kanvas (desain halaman 32 dan 33): edit teks, cari dan ganti, dan gambar.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Key, Modifiers, Painter, Rect, Sense, Stroke, StrokeKind,
    Ui, vec2,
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
    /// Alat Objek: klik teks atau gambar untuk mengatur, seret untuk menggeser.
    Edit,
}

/// Potongan yang sedang disunting.
#[derive(Clone)]
struct Draft {
    id: usize,
    text: String,
    /// Isi sebelum diubah (untuk paragraf: seluruh paragraf).
    orig: String,
    /// Baris paragraf; kosong atau satu berarti potongan tunggal.
    para: Vec<usize>,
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
    /// Objek yang sedang ditarik.
    drag: Option<Drag>,
    /// Isian panel Gambar: kotak asal, kotak baru, kunci rasio.
    fields: Option<([f64; 4], [f64; 4], bool)>,
}

#[derive(Clone, Copy)]
enum Grabbed {
    Text(usize),
    Image,
}

/// Seretan objek: titik awal dan sekarang dalam satuan halaman.
#[derive(Clone, Copy)]
struct Drag {
    what: Grabbed,
    page: usize,
    from: [f64; 2],
    now: [f64; 2],
    rect: [f64; 4],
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
            drag: None,
            fields: None,
        });
    }

    pub(crate) fn text_tool_is(&self, tool: TextTool) -> bool {
        self.text_edit.as_ref().is_some_and(|s| s.tool == tool)
    }

    /// Panel Teks terbuka selama ada potongan yang disunting.
    pub(crate) fn text_panel_open(&self) -> bool {
        self.mode == Mode::Edit && self.text_edit.as_ref().is_some_and(|s| s.open.is_some())
    }

    /// Panel kanan terbuka untuk teks atau gambar terpilih (alat Objek).
    pub(crate) fn object_panel_open(&self) -> bool {
        self.text_panel_open()
            || (self.mode == Mode::Edit
                && self.text_tool_is(TextTool::Edit)
                && self.image_hit.is_some())
    }

    /// Dokumen diganti (edit atau urungkan): alat tetap, isian dan hasil urai dibuang.
    pub(crate) fn keep_text_tool(&mut self, state: Option<TextEditState>) {
        self.image_hit = None;
        self.text_edit = state.map(|s| TextEditState {
            cache: None,
            open: None,
            confirm: false,
            drag: None,
            fields: None,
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
        if self.drag_object(ui, response, view, page, p) {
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
        ui.ctx().set_cursor_icon(CursorIcon::Text);
        let Some((id, text)) = state
            .cache
            .as_ref()
            .filter(|(_, at, _)| *at == page)
            .and_then(|(_, _, page)| page.as_ref()?.at(p))
            .map(|r| (r.id, r.text.clone()))
        else {
            // Alat Objek: klik di luar teks memilih gambar di titik itu.
            if response.clicked() {
                state.open = None;
                self.image_hit = None;
                self.send(Request::Grab(page, [p[0], p[1], p[0], p[1]], Grab::ImageAt));
            }
            return true;
        };
        if response.clicked() {
            self.image_hit = None;
            let Some(state) = &mut self.text_edit else {
                return true;
            };
            let para = state
                .cache
                .as_ref()
                .and_then(|(_, _, t)| t.as_ref())
                .map(|t| t.paragraph(id))
                .unwrap_or_default();
            let text = match (&state.cache, para.len() > 1) {
                (Some((_, _, Some(t))), true) => t.paragraph_text(&para),
                _ => text,
            };
            state.open = Some(Draft {
                id,
                orig: text.clone(),
                text,
                para,
                format: Format::default(),
                fit: Fit::Free,
            });
            state.focus = true;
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
    fn write_text(&mut self, id: usize, para: &[usize], text: Option<&str>, format: Format) {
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
        let bytes = if para.len() > 1 {
            page.write_paragraph(para, text.unwrap_or(""), format)
        } else {
            page.write(id, text, format)
        };
        match bytes.and_then(|bytes| self.apply_in_view(bytes)) {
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
        if let Some(drag) = state.drag {
            let (dx, dy) = (drag.now[0] - drag.from[0], drag.now[1] - drag.from[1]);
            let [x0, y0, x1, y1] = drag.rect;
            outline(self.screen_box(view, drag.page, [x0 + dx, y0 + dy, x1 + dx, y1 + dy]));
            return;
        }
        if let Some((page, rect)) = self.image_hit.filter(|(p, _)| *p < self.sizes.len()) {
            outline(self.screen_box(view, page, rect));
        }
        // Teks yang sedang disunting tetap berbingkai.
        if let (Some(draft), Some((_, index, Some(page)))) = (&state.open, &state.cache)
            && *index < self.sizes.len()
            && let Some(run) = page.run(draft.id)
        {
            let rect = draft
                .para
                .iter()
                .filter_map(|&i| page.run(i))
                .fold(run.rect, |a, r| {
                    [
                        a[0].min(r.rect[0]),
                        a[1].min(r.rect[1]),
                        a[2].max(r.rect[2]),
                        a[3].max(r.rect[3]),
                    ]
                });
            outline(self.screen_box(view, *index, rect));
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
        if self.text_panel_open() {
            self.text_panel(ctx, canvas);
        } else if self.image_hit.is_some() && self.text_tool_is(TextTool::Edit) {
            self.image_panel(ctx, canvas);
        }
    }

    /// Bingkai panel kanan setinggi kanvas; isi dan tombol bawah dari `body`.
    fn object_panel(
        ctx: &egui::Context,
        canvas: Rect,
        name: &'static str,
        body: impl FnOnce(&mut Ui),
    ) {
        let t = palette(ctx);
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        egui::Area::new(egui::Id::unique(name))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(color(t.surface))
                    .stroke(Stroke::new(1.0, color(t.line)))
                    .corner_radius(egui::CornerRadius::same(tokens::RADIUS_LG as u8))
                    .shadow(theme::shadow())
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(crate::panel::width() - 34.0);
                        ui.set_height(height - 34.0);
                        body(ui);
                    });
            });
    }

    /// Kepala panel: judul kecil dan tombol tutup. `true` bila ditutup.
    fn panel_head(ui: &mut Ui, title: &str) -> bool {
        let t = palette(ui.ctx());
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .font(theme::strong(tokens::FONT_BODY))
                    .color(color(t.text)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close =
                    crate::icons::button(ui, crate::icons::Icon::Cross, "Tutup panel", false, true)
                        .clicked();
            });
        });
        close
    }

    /// Panel kanan "Teks" (desain halaman 38): isi, ukuran, warna, muat satu baris,
    /// peringatan, Hapus dan Terapkan.
    fn text_panel(&mut self, ctx: &egui::Context, canvas: Rect) {
        let Some(state) = &self.text_edit else {
            return;
        };
        let (Some((_, _, Some(page))), Some(draft)) = (&state.cache, &state.open) else {
            return;
        };
        let Some(run) = page.run(draft.id) else {
            return;
        };
        let focus = state.focus;
        let (font, original) = (run.font.clone(), run.size.round());
        let own = run.rect[2] - run.rect[0];
        let mut draft = draft.clone();
        let system = draft.format.font;
        let missing = match system {
            Some(f) => crate::sysfont::lacking(f, &draft.text),
            None => page.missing(draft.id, &draft.text),
        };
        let wide = match system {
            Some(f) => crate::sysfont::width(f, &draft.text, run.size),
            None => page.width_of(draft.id, &draft.text),
        }
        .unwrap_or(own);
        // Ukuran huruf yang membuat teks baru selebar yang lama.
        let single = draft.para.len() <= 1;
        let fitted = (single && draft.fit == Fit::One && wide > own + 0.5)
            .then(|| (run.size * own / wide).max(4.0).floor());
        let effective = Format {
            size: fitted.or(draft.format.size),
            ..draft.format
        };
        let after = wide * effective.size.map_or(1.0, |s| s / run.size);
        let clash = single
            .then(|| page.collides(draft.id, after).map(|r| r.text.clone()))
            .flatten();
        let changed = draft.text != draft.orig
            || effective.size.is_some()
            || effective.color.is_some()
            || effective.bold
            || effective.italic
            || effective.font.is_some();
        let ready = missing.is_empty() && !draft.text.is_empty() && changed;
        let t = palette(ctx);
        let (mut apply, mut remove, mut cancel, mut enter) = (false, false, false, false);
        Self::object_panel(ctx, canvas, "panel-teks", |ui| {
            let title = if single {
                format!("Teks · {font}")
            } else {
                format!("Paragraf · {} baris", draft.para.len())
            };
            cancel = Self::panel_head(ui, &title);
            ui.add_space(tokens::SPACE_2);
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
            let shown = draft
                .format
                .font
                .map_or("Font asli dokumen", crate::sysfont::name);
            egui::ComboBox::from_id_salt("font-teks")
                .selected_text(shown)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut draft.format.font, None, "Font asli dokumen");
                    for (i, name) in crate::sysfont::available() {
                        ui.selectable_value(&mut draft.format.font, Some(i), name);
                    }
                });
            ui.add_space(tokens::SPACE_2);
            ui.horizontal(|ui| {
                size_stepper(ui, original, &mut draft.format.size);
                ui.separator();
                swatches(ui, &mut draft.format.color);
            });
            ui.add_space(tokens::SPACE_2);
            ui.horizontal(|ui| {
                ui.toggle_value(&mut draft.format.bold, egui::RichText::new("B").strong())
                    .on_hover_text("Tebal");
                ui.toggle_value(&mut draft.format.italic, egui::RichText::new("I").italics())
                    .on_hover_text("Miring");
            });
            ui.add_space(tokens::SPACE_2);
            if single {
                ui.horizontal(|ui| {
                    let mut one = draft.fit == Fit::One;
                    ui.checkbox(&mut one, "Muat satu baris");
                    draft.fit = if one { Fit::One } else { Fit::Free };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{after:.0} dari {own:.0} pt"))
                                .color(color(t.text_2))
                                .size(tokens::FONT_CAPTION),
                        );
                    });
                });
            } else {
                ui.label(
                    egui::RichText::new("Baris dibungkus ulang selebar paragraf asli")
                        .color(color(t.text_2))
                        .size(tokens::FONT_CAPTION),
                );
            }
            if let Some(c) = missing.first() {
                warning(
                    ui,
                    t,
                    &format!("Huruf “{c}” tidak ada di font ini. Pilih font sistem."),
                );
            }
            if let Some(other) = &clash {
                warning(ui, t, &format!("Teks ini menimpa “{other}”."));
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                (remove, apply) = dialog::actions(ui, "Hapus", ("Terapkan", ready));
            });
        });
        apply |= enter;
        cancel |= ctx.input(|i| i.key_pressed(Key::Escape));
        let id = draft.id;
        if remove {
            self.write_text(id, &draft.para, None, Format::default());
        } else if cancel {
            if let Some(state) = &mut self.text_edit {
                state.open = None;
            }
        } else if apply && ready {
            self.write_text(id, &draft.para, Some(&draft.text), effective);
        } else if let Some(state) = &mut self.text_edit {
            state.focus = false;
            state.open = Some(draft);
        }
    }

    /// Panel kanan "Gambar": posisi dan ukuran (X, Y, L, T), kunci rasio, ganti, hapus.
    fn image_panel(&mut self, ctx: &egui::Context, canvas: Rect) {
        let Some((page, rect)) = self.image_hit.filter(|(p, _)| *p < self.sizes.len()) else {
            return;
        };
        let Some(state) = &mut self.text_edit else {
            return;
        };
        if state.fields.is_none_or(|(from, _, _)| from != rect) {
            state.fields = Some((rect, rect, true));
        }
        let (from, mut to, mut lock) = state.fields.unwrap_or((rect, rect, true));
        let ratio = (from[2] - from[0]) / (from[3] - from[1]).max(1.0);
        let (mut apply, mut remove, mut swap, mut cancel) = (false, false, false, false);
        let (w, h) = (to[2] - to[0], to[3] - to[1]);
        Self::object_panel(ctx, canvas, "panel-gambar", |ui| {
            cancel = Self::panel_head(ui, &format!("Gambar · {w:.0} × {h:.0} pt"));
            ui.add_space(tokens::SPACE_2);
            let (mut x, mut y, mut nw, mut nh) = (to[0], to[1], w, h);
            egui::Grid::new("kotak-gambar")
                .num_columns(2)
                .spacing(vec2(tokens::SPACE_2, tokens::SPACE_2))
                .show(ui, |ui| {
                    let cell = |ui: &mut Ui, label: &str, v: &mut f64| {
                        ui.horizontal(|ui| {
                            ui.label(label);
                            ui.add(egui::DragValue::new(v).speed(1.0).max_decimals(0))
                        })
                        .inner
                    };
                    cell(ui, "X", &mut x);
                    cell(ui, "Y", &mut y);
                    ui.end_row();
                    let l = cell(ui, "L", &mut nw);
                    let tt = cell(ui, "T", &mut nh);
                    ui.end_row();
                    if lock && l.changed() {
                        nh = nw / ratio;
                    } else if lock && tt.changed() {
                        nw = nh * ratio;
                    }
                });
            ui.checkbox(&mut lock, "Kunci rasio");
            to = [x, y, x + nw.max(1.0), y + nh.max(1.0)];
            ui.add_space(tokens::SPACE_2);
            swap = dialog::button(ui, Button::Plain, "Ganti dari berkas…").clicked();
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                let moved = to != from;
                (remove, apply) = dialog::actions(ui, "Hapus", ("Terapkan", moved));
            });
        });
        let (w, h) = self.sizes[page];
        let whole =
            (from[2] - from[0]) * (from[3] - from[1]) >= WHOLE_PAGE * f64::from(w) * f64::from(h);
        let Some(state) = &mut self.text_edit else {
            return;
        };
        state.fields = Some((from, to, lock));
        state.confirm |= remove && whole;
        let mut confirmed = false;
        if state.confirm {
            let mut dismiss = false;
            let response = dialog::show(ctx, "hapus-gambar", Size::Small, "Hapus gambar", |ui| {
                dialog::text(
                    ui,
                    "Gambar ini menutupi seluruh halaman (halaman pindaian). Halaman akan kosong.",
                );
                dialog::footer(
                    ui,
                    |ui| confirmed = dialog::button(ui, Button::Danger, "Hapus").clicked(),
                    |ui| dismiss = dialog::button(ui, Button::Text, "Batal").clicked(),
                );
            });
            if confirmed || dismiss || response.should_close() {
                state.confirm = false;
            }
        } else if cancel || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.image_hit = None;
            return;
        }
        // Nomor baris menu klik kanan gambar: 4 ganti dari berkas, 7 hapus.
        if swap {
            self.image_action(4);
        } else if confirmed || (remove && !whole) {
            self.image_action(7);
        } else if apply {
            match self
                .edited_image(page, from, Some(to))
                .and_then(|bytes| self.apply_in_view(bytes))
            {
                Ok(()) => {
                    self.image_hit = Some((page, to));
                    self.toast("Gambar dipindah".into(), true);
                }
                Err(e) => self.toast(e, false),
            }
        }
    }

    /// Seret objek terpilih (teks atau gambar). `true` selama seretan berjalan.
    fn drag_object(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
        page: usize,
        p: [f64; 2],
    ) -> bool {
        if !self.text_tool_is(TextTool::Edit) {
            return false;
        }
        if response.drag_started() {
            // Titik tekan, bukan titik kursor saat ambang seret terlewati.
            let p = ui
                .input(|i| i.pointer.press_origin())
                .and_then(|at| self.locate(view, at))
                .filter(|(on, _)| *on == page)
                .map_or(p, |(_, q)| q);
            self.load_text(page);
            let image = self.image_hit.filter(|(on, r)| {
                *on == page && (r[0]..=r[2]).contains(&p[0]) && (r[1]..=r[3]).contains(&p[1])
            });
            let Some(state) = &mut self.text_edit else {
                return false;
            };
            let run = state
                .cache
                .as_ref()
                .filter(|(_, at, _)| *at == page)
                .and_then(|(_, _, text)| text.as_ref()?.at(p))
                .filter(|r| r.movable())
                .map(|r| (r.id, r.rect));
            state.drag = match (run, image) {
                (Some((id, rect)), _) => Some((Grabbed::Text(id), rect)),
                (None, Some((_, rect))) => Some((Grabbed::Image, rect)),
                _ => None,
            }
            .map(|(what, rect)| Drag {
                what,
                page,
                from: p,
                now: p,
                rect,
            });
        }
        let Some(state) = &mut self.text_edit else {
            return false;
        };
        let Some(drag) = &mut state.drag else {
            return false;
        };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        drag.now = p;
        if !response.drag_stopped() {
            return true;
        }
        let drag = *drag;
        state.drag = None;
        state.open = None;
        let (dx, dy) = (drag.now[0] - drag.from[0], drag.now[1] - drag.from[1]);
        if dx.hypot(dy) < 2.0 {
            return true;
        }
        match drag.what {
            Grabbed::Text(id) => {
                let Some(text) = state.cache.take().and_then(|(_, _, t)| t) else {
                    return true;
                };
                match text.moved(id, dx, dy).and_then(|b| self.apply_in_view(b)) {
                    Ok(()) => self.toast("Teks digeser".into(), true),
                    Err(e) => self.toast(e, false),
                }
            }
            Grabbed::Image => {
                let [x0, y0, x1, y1] = drag.rect;
                let to = [x0 + dx, y0 + dy, x1 + dx, y1 + dy];
                match self
                    .edited_image(drag.page, drag.rect, Some(to))
                    .and_then(|b| self.apply_in_view(b))
                {
                    Ok(()) => {
                        self.image_hit = Some((drag.page, to));
                        self.toast("Gambar digeser".into(), true);
                    }
                    Err(e) => self.toast(e, false),
                }
            }
        }
        true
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
