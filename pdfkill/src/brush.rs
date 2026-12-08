//! Kuas progres (satu tanggal dan tahap, lalu klik atau seret elemen) dan deretan tahap untuk
//! memeriksa elemen terpilih. Desain: halaman "7 Progres kuas".

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align, Align2, Color32, Layout, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2,
    pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::measure::{Projection, Tool, swatch};
use crate::progress::{Marker, Sheet, is_iso_date, parse_date};
use crate::progress_dialog::{field_date, today};
use crate::progress_view::{Active, PENDING, short_date};
use crate::takeoff::Point;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{PanelTab, Viewer};

/// Elemen yang sudah bertahap lain tetapi belum tahap yang sedang diisi.
pub const PALE: Color32 = Color32::from_rgb(0xc4, 0xc0, 0xb8);

/// Seretan kotak: halaman, sudut awal, sudut sekarang.
#[derive(Clone, Copy)]
pub struct Sweep {
    pub page: usize,
    pub from: Point,
    pub to: Point,
}

impl Sweep {
    /// Hanya penanda yang seluruh titiknya di dalam kotak.
    fn holds(&self, m: &Marker) -> bool {
        let (x0, x1) = (self.from[0].min(self.to[0]), self.from[0].max(self.to[0]));
        let (y0, y1) = (self.from[1].min(self.to[1]), self.from[1].max(self.to[1]));
        m.page == self.page
            && !m.pts.is_empty()
            && m.pts
                .iter()
                .all(|p| (x0..=x1).contains(&p[0]) && (y0..=y1).contains(&p[1]))
    }
}

/// Keadaan satu tahap pada sekumpulan penanda.
struct StageState {
    done: usize,
    total: usize,
    /// Satu tanggal bila semua yang sudah bertanggal sama.
    date: Option<String>,
}

fn stage_state(items: &[&Marker], stage: &str) -> StageState {
    let dates: BTreeSet<&str> = items
        .iter()
        .filter_map(|m| m.st.get(stage))
        .map(String::as_str)
        .collect();
    StageState {
        done: items.iter().filter(|m| m.st.contains_key(stage)).count(),
        total: items.len(),
        date: (dates.len() == 1)
            .then(|| dates.first().map(|d| (*d).to_owned()))
            .flatten(),
    }
}

/// Tahap `index` kosong padahal tahap sesudahnya sudah diisi.
fn skipped(sheet: &Sheet, items: &[&Marker], index: usize) -> bool {
    items.iter().any(|m| {
        !m.st.contains_key(&sheet.stages[index].id)
            && sheet.stages[index + 1..]
                .iter()
                .any(|s| m.st.contains_key(&s.id))
    })
}

fn same_work(a: &Sheet, b: &Sheet) -> bool {
    a.work == b.work && a.stages == b.stages
}

fn note(ui: &mut Ui, text: impl Into<String>) {
    let tint = color(palette(ui.ctx()).text_2);
    ui.label(
        egui::RichText::new(text.into())
            .color(tint)
            .size(tokens::FONT_CAPTION),
    );
}

fn progress_bar(ui: &mut Ui, fraction: f32, tint: Color32) {
    let t = palette(ui.ctx());
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(bar, 3.0, color(t.surface_2));
    let mut filled = bar;
    filled.set_width(bar.width() * fraction.clamp(0.0, 1.0));
    ui.painter().rect_filled(filled, 3.0, tint);
}

impl Viewer {
    /// Lembar dan tahap yang sedang dikuaskan.
    pub(crate) fn brush(&self) -> Option<(&Active, &Sheet, usize)> {
        let active = self.marks.active.as_ref()?;
        let sheet = self.project.as_ref()?.progress.sheet(active.page)?;
        let index = sheet
            .stages
            .iter()
            .position(|s| s.id == active.stage)
            .unwrap_or(0);
        (!sheet.stages.is_empty()).then_some((active, sheet, index))
    }

    /// Penanda ini ikut dikuaskan: lembarnya sama pekerjaannya.
    pub(crate) fn brush_covers(&self, page: usize) -> bool {
        let Some((_, sheet, _)) = self.brush() else {
            return false;
        };
        self.project
            .as_ref()
            .and_then(|p| p.progress.sheet(page))
            .is_some_and(|other| same_work(sheet, other))
    }

    /// Nyalakan atau matikan kuas untuk lembar yang sedang dilihat.
    pub(crate) fn toggle_brush(&mut self) {
        if self.marks.active.is_some() {
            self.stop_brush();
            return;
        }
        let page = self.page_at(self.center.1);
        let first = self
            .project
            .as_ref()
            .and_then(|p| p.progress.sheet(page))
            .and_then(|s| s.stages.first())
            .map(|s| s.id.clone());
        match first {
            Some(stage) => {
                self.set_tool(Tool::Select);
                self.marks.selected.clear();
                self.marks.recent.clear();
                self.marks.active = Some(Active {
                    page,
                    stage,
                    date: field_date(&today()),
                });
            }
            // Belum ada tahap: atur dulu.
            None => self.open_sheet_setup(),
        }
    }

    pub(crate) fn stop_brush(&mut self) {
        self.marks.active = None;
        self.marks.sweep = None;
        self.marks.recent.clear();
    }

    /// Penanda baru langsung dipilih. Saat kuas menyala ia masuk "Baru diisi" saja, agar
    /// warna tahapnya terlihat.
    pub(crate) fn select_new_mark(&mut self, id: u64) {
        if self.marks.active.is_some() {
            self.marks.selected.clear();
            self.marks.recent.insert(0, id);
        } else {
            self.marks.selected = [id].into();
        }
    }

    /// Pilih tahap ke-`index` (mulai 0).
    pub(crate) fn brush_stage(&mut self, index: usize) {
        let Some(id) = self
            .brush()
            .and_then(|(_, sheet, _)| sheet.stages.get(index))
            .map(|s| s.id.clone())
        else {
            return;
        };
        if let Some(active) = &mut self.marks.active
            && active.stage != id
        {
            active.stage = id;
            self.marks.recent.clear();
        }
    }

    /// Tahap dan tanggal kuas; memberi tahu bila tanggalnya tidak terbaca.
    fn brush_stamp(&mut self) -> Option<(String, String)> {
        let (active, sheet, index) = self.brush()?;
        let stage = sheet.stages[index].id.clone();
        match parse_date(&active.date) {
            Some(date) => Some((stage, date)),
            None => {
                self.toast(
                    "Tanggal kuas tidak dikenali. Contoh: 20-11-2026".into(),
                    false,
                );
                None
            }
        }
    }

    fn apply_stage(&mut self, ids: &BTreeSet<u64>, date: Option<&str>, stage: &str) -> bool {
        let Some(project) = &mut self.project else {
            return false;
        };
        match project.progress.set_date(ids, date, Some(stage)) {
            Ok(changed) => changed,
            Err(error) => {
                self.toast(error, false);
                false
            }
        }
    }

    /// Klik saat kuas menyala: isi, atau batalkan bila sudah terisi.
    pub(crate) fn brush_click(&mut self, view: &Projection, pointer: Pos2) {
        let Some(id) = self.marker_at(view, pointer) else {
            return;
        };
        let Some(page) = self
            .project
            .as_ref()
            .and_then(|p| p.progress.marker(id))
            .map(|m| m.page)
        else {
            return;
        };
        if !self.brush_covers(page) {
            self.move_brush(page);
            return;
        }
        let Some((stage, date)) = self.brush_stamp() else {
            return;
        };
        let filled = self
            .project
            .as_ref()
            .and_then(|p| p.progress.marker(id))
            .is_some_and(|m| m.st.contains_key(&stage));
        let date = (!filled).then_some(date);
        if self.apply_stage(&[id].into(), date.as_deref(), &stage) {
            self.marks.recent.retain(|&r| r != id);
            if !filled {
                self.marks.recent.insert(0, id);
            }
        }
    }

    /// Klik di lembar pekerjaan lain: kuas pindah dulu, tidak langsung mengisi.
    fn move_brush(&mut self, page: usize) {
        let position = self.brush().map_or(0, |(_, _, index)| index);
        let stage = self
            .project
            .as_ref()
            .and_then(|p| p.progress.sheet(page))
            .and_then(|s| s.stages.get(position).or(s.stages.first()))
            .map(|s| s.id.clone());
        match (stage, &mut self.marks.active) {
            (Some(stage), Some(active)) => {
                active.page = page;
                active.stage = stage;
                self.marks.recent.clear();
                self.toast(format!("Kuas pindah ke lembar {}", page + 1), false);
            }
            _ => self.toast(format!("Lembar {} belum punya tahap", page + 1), false),
        }
    }

    /// Penanda yang akan diisi oleh kotak: seluruhnya di dalam dan belum bertahap itu.
    fn swept(&self, sweep: &Sweep) -> BTreeSet<u64> {
        let Some((_, sheet, index)) = self.brush() else {
            return BTreeSet::new();
        };
        let stage = &sheet.stages[index].id;
        if !self.brush_covers(sweep.page) {
            return BTreeSet::new();
        }
        self.project
            .iter()
            .flat_map(|p| &p.progress.data.items)
            .filter(|m| sweep.holds(m) && self.marks.visible(m) && !m.st.contains_key(stage))
            .map(|m| m.id)
            .collect()
    }

    /// Seret kotak saat kuas menyala. `true` bila seretan dipakai di sini.
    pub(crate) fn brush_sweep(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.marks.sweep = self.locate(view, origin).map(|(page, from)| Sweep {
                page,
                from,
                to: from,
            });
        }
        let Some(mut sweep) = self.marks.sweep else {
            return false;
        };
        if let Some(pointer) = response.interact_pointer_pos()
            && let Some((page, to)) = self.locate(view, pointer)
            && page == sweep.page
        {
            sweep.to = to;
        }
        if response.drag_stopped() {
            self.marks.sweep = None;
            let ids = self.swept(&sweep);
            if !ids.is_empty()
                && let Some((stage, date)) = self.brush_stamp()
                && self.apply_stage(&ids, Some(&date), &stage)
            {
                self.marks.recent.retain(|r| !ids.contains(r));
                self.marks.recent.splice(0..0, ids.iter().copied());
                self.toast(format!("{} elemen diisi", ids.len()), true);
            }
        } else {
            self.marks.sweep = Some(sweep);
        }
        true
    }

    /// Kotak seretan dan keterangan apa yang akan terjadi.
    pub(crate) fn draw_sweep(&self, painter: &Painter, view: &Projection) {
        let (Some(sweep), Some((active, sheet, index))) = (self.marks.sweep, self.brush()) else {
            return;
        };
        let area = Rect::from_two_pos(
            self.to_screen(view, sweep.page, sweep.from),
            self.to_screen(view, sweep.page, sweep.to),
        );
        let tint = theme::selection(painter.ctx());
        painter.rect_filled(area, 0.0, tint.gamma_multiply(0.12));
        let corners = [
            area.left_top(),
            area.right_top(),
            area.right_bottom(),
            area.left_bottom(),
            area.left_top(),
        ];
        painter.extend(Shape::dashed_line(
            &corners,
            Stroke::new(1.5, tint),
            6.0,
            4.0,
        ));
        let date = parse_date(&active.date).map_or_else(String::new, |d| short_date(&d));
        let text = format!(
            "{} elemen akan diisi {} · {date}",
            self.swept(&sweep).len(),
            sheet.stages[index].name
        );
        crate::measure::chip(painter, area.center_bottom() + vec2(0.0, 18.0), &text);
    }

    /// Baris kuas di bawah ribbon.
    pub(crate) fn brush_bar(&mut self, ui: &mut Ui, canvas: Rect) {
        if !self.ribbon_shown() || self.tab != PanelTab::Progress || self.brush().is_none() {
            self.marks.strip = Rect::NOTHING;
            return;
        }
        let Some((active, sheet, index)) = self.brush() else {
            return;
        };
        let page = active.page;
        let stages: Vec<(String, Color32, usize)> = sheet
            .stages
            .iter()
            .map(|s| {
                let done = self
                    .project
                    .iter()
                    .flat_map(|p| &p.progress.data.items)
                    .filter(|m| m.page == page && m.st.contains_key(&s.id))
                    .count();
                (s.name.clone(), swatch(&s.color), done)
            })
            .collect();
        let t = palette(ui.ctx());
        let middle = self.focus_point(canvas).x;
        let room = (canvas.width() - self.left_inset() - self.right_inset() - 24.0).max(320.0);
        let filled = self.marks.recent.len();
        let (mut chosen, mut stop) = (None, false);
        let bar = egui::Area::new(egui::Id::unique("baris-kuas"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(middle, canvas.top() + tokens::SPACE_3))
            .show(ui.ctx(), |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.set_max_width(room);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new("Kuas").font(theme::strong(13.0)));
                        if let Some(active) = &mut self.marks.active {
                            ui.add(
                                egui::TextEdit::singleline(&mut active.date)
                                    .hint_text("hh-bb-tttt")
                                    .desired_width(84.0),
                            );
                        }
                        for (i, (name, tint, done)) in stages.iter().enumerate() {
                            let text = format!("{}  {name}  {done}", i + 1);
                            let on = i == index;
                            let button = egui::Button::new(format!("      {text}"))
                                .selected(on)
                                .stroke(Stroke::new(
                                    1.0,
                                    if on { color(t.accent) } else { color(t.line) },
                                ));
                            let response = ui.add(button);
                            let dot = Rect::from_center_size(
                                pos2(response.rect.left() + 13.0, response.rect.center().y),
                                Vec2::splat(10.0),
                            );
                            ui.painter().rect_filled(dot, 3.0, *tint);
                            if response.clicked() {
                                chosen = Some(i);
                            }
                        }
                        note(ui, format!("{filled} elemen diisi"));
                        stop = crate::dialog::button(ui, crate::dialog::Kind::Plain, "Selesai")
                            .clicked();
                    });
                });
            });
        self.marks.strip = bar.response.rect;
        if let Some(index) = chosen {
            self.brush_stage(index);
        }
        if stop {
            self.stop_brush();
        }
    }

    /// Isi panel kanan selama kuas menyala.
    pub(crate) fn brush_content(&mut self, ui: &mut Ui) {
        let Some((active, sheet, index)) = self.brush() else {
            return;
        };
        let Some(project) = &self.project else {
            return;
        };
        let stage = &sheet.stages[index];
        let page = active.page;
        let date = parse_date(&active.date);
        let here: Vec<&Marker> = project
            .progress
            .data
            .items
            .iter()
            .filter(|m| m.page == page)
            .collect();
        let done = here.iter().filter(|m| m.st.contains_key(&stage.id)).count();
        let dated = here
            .iter()
            .filter(|m| m.st.get(&stage.id) == date.as_ref())
            .count();
        let share = done as f32 / here.len().max(1) as f32;
        let percent = (f64::from(done as u32) / here.len().max(1) as f64 * 100.0).round();
        let heading = format!(
            "Kuas: {} · {}",
            stage.name,
            date.as_deref().map_or_else(|| "?".into(), short_date)
        );
        let sub = format!(
            "Lembar {} · {} · {} elemen",
            page + 1,
            sheet.work,
            here.len()
        );
        let tint = swatch(&stage.color);
        let recent: Vec<(u64, String)> = self
            .marks
            .recent
            .iter()
            .filter_map(|&id| project.progress.marker(id))
            .filter(|m| m.st.contains_key(&stage.id))
            .map(|m| (m.id, m.name()))
            .collect();
        let stage_id = stage.id.clone();
        let stage_name = stage.name.clone();

        ui.label(egui::RichText::new(heading).font(theme::strong(tokens::FONT_HEADING)));
        note(ui, sub);
        ui.add_space(tokens::SPACE_3);
        ui.horizontal(|ui| {
            ui.label(stage_name);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{done} dari {} · {percent}%", here.len()))
                        .font(theme::strong(tokens::FONT_BODY)),
                );
            });
        });
        progress_bar(ui, share, tint);
        note(ui, format!("{dated} bertanggal ini"));
        ui.separator();
        ui.label(egui::RichText::new("Baru diisi").font(theme::strong(tokens::FONT_BODY)));

        let list = (ui.available_height() - 76.0).max(40.0);
        let mut undo = None;
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if recent.is_empty() {
                    note(ui, "Belum ada. Klik elemen di gambar.");
                }
                for (id, name) in &recent {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().rect_filled(dot, 3.0, tint);
                        ui.label(name);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let hint = format!("Batalkan {name}");
                            if icons::sized_button(ui, 24.0, Icon::Close, &hint, false, true)
                                .clicked()
                            {
                                undo = Some(*id);
                            }
                        });
                    });
                }
            });
        note(ui, "Klik: tandai atau batalkan");
        note(ui, "Seret kotak: banyak sekaligus");
        note(ui, "Angka 1-9: ganti tahap · Esc: selesai");
        if let Some(id) = undo
            && self.apply_stage(&[id].into(), None, &stage_id)
        {
            self.marks.recent.retain(|&r| r != id);
        }
    }

    /// Deretan tahap penanda terpilih.
    pub(crate) fn stage_detail(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let Some(project) = &self.project else {
            return;
        };
        let ids = self.marks.selected.clone();
        let chosen: Vec<&Marker> = ids
            .iter()
            .filter_map(|&id| project.progress.marker(id))
            .collect();
        let pages: BTreeSet<usize> = chosen.iter().map(|m| m.page).collect();
        let (Some(&page), 1) = (pages.first(), pages.len()) else {
            note(ui, "Pilih elemen dari satu lembar untuk mengisi tahap.");
            return;
        };
        let Some(sheet) = project.progress.sheet(page).cloned() else {
            self.plain_date(ui);
            return;
        };
        let percent = (chosen.iter().map(|m| sheet.percent(&m.st)).sum::<u32>() as f64
            / chosen.len().max(1) as f64)
            .round();
        note(
            ui,
            format!(
                "{} · {} elemen · {percent}% selesai",
                sheet.work,
                chosen.len()
            ),
        );
        progress_bar(ui, percent as f32 / 100.0, color(t.success));
        ui.add_space(tokens::SPACE_2);
        let rows: Vec<(StageState, bool)> = sheet
            .stages
            .iter()
            .enumerate()
            .map(|(i, s)| (stage_state(&chosen, &s.id), skipped(&sheet, &chosen, i)))
            .collect();
        if self.marks.date.is_empty() {
            self.marks.date = field_date(&today());
        }

        let (mut toggle, mut fill, mut typed) = (None, None, None);
        let height = (ui.available_height() * 0.55).max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("deretan-tahap")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (i, (stage, (state, warn))) in sheet.stages.iter().zip(&rows).enumerate() {
                    let tint = swatch(&stage.color);
                    let all = state.done == state.total;
                    ui.horizontal(|ui| {
                        let (dot, response) =
                            ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                        let name = format!("Tahap {}", stage.name);
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::CheckBox, true, all, &name)
                        });
                        let center = dot.center();
                        if all {
                            ui.painter().circle_filled(center, 10.0, tint);
                            let tick = [
                                center + vec2(-4.5, 0.0),
                                center + vec2(-1.5, 3.5),
                                center + vec2(4.5, -3.0),
                            ];
                            ui.painter()
                                .add(Shape::line(tick.to_vec(), Stroke::new(2.0, Color32::WHITE)));
                        } else {
                            let edge = if *warn { PENDING } else { color(t.line) };
                            ui.painter()
                                .circle_stroke(center, 10.0, Stroke::new(1.5, edge));
                            if state.done > 0 {
                                ui.painter().line_segment(
                                    [center - vec2(5.0, 0.0), center + vec2(5.0, 0.0)],
                                    Stroke::new(2.0, tint),
                                );
                            }
                        }
                        if response.clicked() {
                            toggle = Some(i);
                        }
                        let font = if all {
                            theme::strong(tokens::FONT_BODY)
                        } else {
                            theme::body(tokens::FONT_BODY)
                        };
                        ui.label(egui::RichText::new(&stage.name).font(font));
                        if *warn {
                            ui.label(
                                egui::RichText::new("terlompati")
                                    .color(color(t.warning))
                                    .size(tokens::FONT_CAPTION),
                            );
                        }
                    });
                    // Tinggi baris ditetapkan di depan agar isian dan tombol satu sumbu.
                    ui.spacing_mut().interact_size.y = tokens::CONTROL_MD;
                    ui.horizontal(|ui| {
                        ui.add_space(30.0);
                        let shown = state.date.as_deref().map(field_date).unwrap_or_default();
                        let editing = self
                            .marks
                            .edit
                            .as_ref()
                            .filter(|(id, _)| *id == stage.id)
                            .map(|(_, text)| text.clone());
                        let mut text = editing.unwrap_or_else(|| shown.clone());
                        let hint = match state.done {
                            0 => "isi tanggal".to_owned(),
                            n if n < state.total => format!("{n} dari {}", state.total),
                            _ => "beragam".to_owned(),
                        };
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut text)
                                .id(egui::Id::unique(("tanggal-tahap", &stage.id)))
                                .hint_text(hint)
                                .desired_width(96.0)
                                .min_size(vec2(0.0, tokens::CONTROL_MD))
                                .align(egui::Align2::LEFT_CENTER),
                        );
                        if field.has_focus() || field.changed() {
                            self.marks.edit = Some((stage.id.clone(), text.clone()));
                        }
                        if field.lost_focus() {
                            self.marks.edit = None;
                            let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if !escaped && text.trim() != shown {
                                typed = Some((i, text.trim().to_owned()));
                            }
                        }
                        if !all {
                            let button =
                                crate::dialog::button(ui, crate::dialog::Kind::Plain, "Hari ini");
                            if button.clicked() {
                                fill = Some(i);
                            }
                        }
                    });
                }
            });

        let missing = |stage: &str| -> BTreeSet<u64> {
            chosen
                .iter()
                .filter(|m| !m.st.contains_key(stage))
                .map(|m| m.id)
                .collect()
        };
        // (tahap, penanda, tanggal)
        let change = if let Some(i) = toggle {
            let stage = sheet.stages[i].id.clone();
            if rows[i].0.done == rows[i].0.total {
                Some((stage, ids.clone(), None))
            } else {
                // Tanggal yang sudah ada tetap; yang belum diisi tanggal terakhir dipakai.
                let date = parse_date(&self.marks.date).unwrap_or_else(today);
                let targets = missing(&stage);
                Some((stage, targets, Some(date)))
            }
        } else if let Some(i) = fill {
            let stage = sheet.stages[i].id.clone();
            let targets = missing(&stage);
            Some((stage, targets, Some(today())))
        } else if let Some((i, text)) = typed {
            let stage = sheet.stages[i].id.clone();
            if text.is_empty() {
                Some((stage, ids.clone(), None))
            } else if let Some(date) = parse_date(&text) {
                self.marks.date = field_date(&date);
                Some((stage, ids.clone(), Some(date)))
            } else {
                self.toast("Tanggal tidak dikenali. Contoh: 20-11-2026".into(), false);
                None
            }
        } else {
            None
        };
        if let Some((stage, targets, date)) = change {
            self.apply_stage(&targets, date.as_deref().filter(|d| is_iso_date(d)), &stage);
        }
    }

    /// Lembar tanpa tahap: satu tanggal.
    fn plain_date(&mut self, ui: &mut Ui) {
        note(
            ui,
            "Lembar belum bertahap. Atur lembar untuk memakai tahap.",
        );
        if self.marks.date.is_empty() {
            self.marks.date = field_date(&today());
        }
        let (mut give, mut clear) = (false, false);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.marks.date)
                    .hint_text("hh-bb-tttt")
                    .desired_width(84.0),
            );
            give = crate::dialog::button(ui, crate::dialog::Kind::Plain, "Beri tanggal").clicked();
            clear =
                crate::dialog::button(ui, crate::dialog::Kind::Plain, "Hapus tanggal").clicked();
        });
        if !give && !clear {
            return;
        }
        let date = give.then(|| parse_date(&self.marks.date)).flatten();
        if give && date.is_none() {
            self.toast("Tanggal tidak dikenali. Contoh: 20-11-2026".into(), false);
            return;
        }
        let ids = self.marks.selected.clone();
        let Some(project) = &mut self.project else {
            return;
        };
        if let Err(error) = project.progress.set_date(&ids, date.as_deref(), None) {
            self.toast(error, false);
        }
    }
}

/// Titik tahap sebuah elemen di daftar.
pub fn stage_dots(painter: &Painter, right: Pos2, sheet: &Sheet, m: &Marker, empty: Color32) {
    // Banyak tahap: titik dirapatkan.
    let step = (90.0 / sheet.stages.len() as f32).min(14.0);
    let size = (step - 3.0).clamp(4.0, 9.0);
    let start = right.x - step * sheet.stages.len() as f32;
    for (i, stage) in sheet.stages.iter().enumerate() {
        let center = pos2(start + step * (i as f32 + 0.5), right.y);
        if m.st.contains_key(&stage.id) {
            painter.circle_filled(center, size / 2.0, swatch(&stage.color));
        } else {
            painter.circle(
                center,
                size / 2.0 - 0.5,
                Color32::TRANSPARENT,
                Stroke::new(1.0, empty),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(id: u64, pts: &[Point], st: &[(&str, &str)]) -> Marker {
        let st: serde_json::Map<String, serde_json::Value> = st
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).into()))
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": id, "page": 0, "shape": "line", "pts": pts, "st": st
        }))
        .unwrap()
    }

    fn sheet() -> Sheet {
        serde_json::from_value(serde_json::json!({ "work": "W", "stages": [
            { "id": "a", "name": "A", "color": "#000000" },
            { "id": "b", "name": "B", "color": "#000000" },
            { "id": "c", "name": "C", "color": "#000000" }
        ] }))
        .unwrap()
    }

    #[test]
    fn sweep_takes_only_whole_markers() {
        let sweep = Sweep {
            page: 0,
            from: [100.0, 100.0],
            to: [0.0, 0.0],
        };
        assert!(sweep.holds(&marker(1, &[[10., 10.], [90., 90.]], &[])));
        assert!(!sweep.holds(&marker(2, &[[10., 10.], [150., 10.]], &[])));
    }

    #[test]
    fn states_and_skipped_stages() {
        let x = marker(1, &[[0., 0.]], &[("a", "2026-11-01"), ("c", "2026-11-03")]);
        let y = marker(2, &[[0., 0.]], &[("a", "2026-11-02")]);
        let both = [&x, &y];
        let a = stage_state(&both, "a");
        assert_eq!((a.done, a.total, a.date), (2, 2, None));
        let c = stage_state(&both, "c");
        assert_eq!((c.done, c.date.as_deref()), (1, Some("2026-11-03")));
        let s = sheet();
        assert!(!skipped(&s, &both, 0));
        assert!(skipped(&s, &both, 1), "B kosong padahal C sudah");
        assert!(!skipped(&s, &both, 2));
    }
}
