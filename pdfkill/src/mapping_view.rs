//! Tab Uji: panel kanan, penanda di gambar, pengaturan parameter, dan keluaran.

use std::path::Path;
use std::time::SystemTime;

use eframe::egui::{
    self, Color32, CursorIcon, Key, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2,
};

use crate::dialog::{self, Kind as Button, Size};
use crate::mapping::{Form, Mapping, Param, ParamType, Settings, Status};
use crate::measure::{Projection, chip, contains, fill_polygon, segment_distance, swatch};
use crate::pdf_export::{Item, Rgb};
use crate::progress::parse_date;
use crate::takeoff::Point;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{PanelTab, Viewer};
use crate::xlsx::{self, Cell, Sheet, Style};

#[derive(Default)]
pub struct MappingState {
    /// Bentuk yang sedang ditandai; kosong = pilih.
    pub tool: Option<Form>,
    pub selected: Option<u64>,
    /// Saringan bidang; kosong = semua.
    pub filter: String,
    /// Jenis dan bidang untuk tanda berikutnya.
    pub kind: String,
    pub field: String,
    draft: Option<(usize, Vec<Point>)>,
    pub settings: Option<Box<SettingsForm>>,
}

pub struct SettingsForm {
    pub settings: Settings,
    /// Bidang dipisah koma.
    pub fields: String,
    /// Pilihan tiap parameter dipisah koma.
    pub options: Vec<String>,
}

fn today() -> String {
    crate::project::iso_time(SystemTime::now())[..10].to_owned()
}

fn rgb(hex: &str) -> Rgb {
    let c = swatch(hex);
    [c.r(), c.g(), c.b()]
}

fn words(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Lembar Excel daftar titik uji.
pub fn sheet(mapping: &Mapping) -> Sheet {
    let settings = &mapping.data.settings;
    let mut titles: Vec<String> = ["No", "Kode", "Jenis uji", "Bidang", "Bentuk", "Halaman"]
        .map(str::to_owned)
        .to_vec();
    if settings.use_status {
        titles.push("Status".into());
    }
    titles.push("Tanggal".into());
    titles.extend(settings.params.iter().map(|p| p.name.clone()));
    let mut rows = vec![
        titles
            .iter()
            .map(|t| Cell::text(t.clone(), Style::Head))
            .collect::<Vec<_>>(),
    ];
    let text = |value: &str| Cell::text(value.to_owned(), Style::Text);
    for (i, spot) in mapping.data.items.iter().enumerate() {
        let mut row = vec![
            Cell::number((i + 1) as f64, Style::No),
            text(&spot.code),
            text(&spot.kind),
            text(&spot.field),
            text(spot.form.label()),
            Cell::number((spot.page + 1) as f64, Style::Int),
        ];
        if settings.use_status {
            row.push(text(&spot.status));
        }
        row.push(text(&spot.date));
        for param in &settings.params {
            let value = spot.values.get(&param.name).map_or("", String::as_str);
            let number = value.replace(',', ".").parse::<f64>();
            row.push(match (param.kind, number) {
                (ParamType::Number, Ok(n)) if n.is_finite() => Cell::number(n, Style::Dec),
                _ => text(value),
            });
        }
        rows.push(row);
    }
    let end = rows.len();
    let columns = titles.len();
    Sheet {
        name: "Mapping uji".to_owned(),
        rows,
        widths: (0..columns)
            .map(|i| if i == 0 { 6.0 } else { 16.0 })
            .collect(),
        head_height: 30.0,
        freeze_columns: 0,
        filter: format!("A1:{}{end}", xlsx::column(columns - 1)),
    }
}

/// Bentuk titik uji untuk digambar ke salinan PDF.
pub fn drawings(mapping: &Mapping) -> Vec<(usize, Vec<Item>)> {
    let mut pages = std::collections::BTreeMap::<usize, Vec<Item>>::new();
    if !mapping.data.show {
        return Vec::new();
    }
    for spot in &mapping.data.items {
        let color = rgb(&mapping.color(spot));
        let list = pages.entry(spot.page).or_default();
        let Some(&first) = spot.pts.first() else {
            continue;
        };
        match spot.form {
            Form::Point => list.push(Item::Point {
                at: first,
                radius: 6.0,
                square: false,
                color,
            }),
            Form::Line | Form::Area => list.push(Item::Path {
                points: spot.pts.clone(),
                closed: spot.form == Form::Area,
                color,
                width: 2.0,
                fill: spot.form == Form::Area,
            }),
        }
        list.push(Item::Text {
            at: [first[0] + 8.0, first[1] - 6.0],
            text: mapping.label(spot),
            size: 9.0,
            color: [20, 20, 20],
            halo: true,
        });
    }
    pages.into_iter().filter(|(_, l)| !l.is_empty()).collect()
}

impl Viewer {
    pub(crate) fn mapping_tool(&mut self, form: Option<Form>) {
        self.mapping_state.tool = form;
        self.mapping_state.draft = None;
        self.set_tool(crate::measure::Tool::Select);
        if let Some(project) = &mut self.project {
            project.mapping.set_show(true);
        }
    }

    fn add_spot(&mut self, page: usize, form: Form, pts: Vec<Point>) {
        let (kind, field) = (
            self.mapping_state.kind.clone(),
            self.mapping_state.field.clone(),
        );
        if let Some(project) = &mut self.project
            && let Some(id) = project
                .mapping
                .add(page, form, pts, &kind, &field, &today())
        {
            self.mapping_state.selected = Some(id);
        }
    }

    pub(crate) fn finish_spot(&mut self) {
        let Some(form) = self.mapping_state.tool else {
            return;
        };
        if let Some((page, points)) = self.mapping_state.draft.take() {
            if points.len() >= form.min_points() {
                self.add_spot(page, form, points);
            } else {
                self.mapping_state.draft = Some((page, points));
            }
        }
    }

    fn spot_at(&self, view: &Projection, pointer: Pos2) -> Option<u64> {
        let mapping = &self.project.as_ref()?.mapping;
        mapping
            .data
            .items
            .iter()
            .rev()
            .filter(|s| s.page < self.sizes.len() && mapping.data.show)
            .find(|spot| {
                let pts: Vec<Pos2> = spot
                    .pts
                    .iter()
                    .map(|&p| self.to_screen(view, spot.page, p))
                    .collect();
                match spot.form {
                    Form::Point => pts.iter().any(|p| p.distance(pointer) <= 10.0),
                    Form::Line => pts
                        .windows(2)
                        .any(|w| segment_distance(pointer, w[0], w[1]) <= 8.0),
                    Form::Area => contains(&pts, pointer),
                }
            })
            .map(|s| s.id)
    }

    /// Klik di tab Uji. `true` selama tab itu aktif (alat takeoff tidak dipakai).
    pub(crate) fn mapping_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        if !self.takeoff_shown() || self.tab != PanelTab::Test {
            return false;
        }
        let pointer = response.interact_pointer_pos();
        let Some(form) = self.mapping_state.tool else {
            if response.clicked()
                && let Some(pointer) = pointer
            {
                self.mapping_state.selected = self.spot_at(view, pointer);
            }
            return true;
        };
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if response.double_clicked() || response.secondary_clicked() {
            self.finish_spot();
        } else if response.clicked()
            && let Some((page, p)) = pointer.and_then(|at| self.locate(view, at))
        {
            if form == Form::Point {
                self.add_spot(page, form, vec![p]);
            } else {
                match &mut self.mapping_state.draft {
                    Some((on, points)) if *on == page => {
                        if points.last() != Some(&p) {
                            points.push(p);
                        }
                    }
                    Some(_) => {}
                    None => self.mapping_state.draft = Some((page, vec![p])),
                }
            }
        }
        true
    }

    /// `true` bila tombol dipakai tab Uji.
    pub(crate) fn mapping_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.takeoff_shown() || self.tab != PanelTab::Test || ctx.egui_wants_keyboard_input() {
            return false;
        }
        if ctx.input(|i| i.key_pressed(Key::Enter)) {
            self.finish_spot();
            return false;
        }
        if ctx.input(|i| i.key_pressed(Key::Delete))
            && let Some(id) = self.mapping_state.selected.take()
            && let Some(project) = &mut self.project
        {
            project.mapping.remove(id);
            self.toast("Titik uji dihapus".into(), true);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            let state = &mut self.mapping_state;
            if state.draft.take().is_none() && state.tool.take().is_none() {
                state.selected = None;
            }
            return true;
        }
        false
    }

    pub(crate) fn draw_mapping(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        if self.tab != PanelTab::Test {
            return;
        }
        let Some(project) = &self.project else {
            return;
        };
        let mapping = &project.mapping;
        let state = &self.mapping_state;
        if mapping.data.show {
            for spot in &mapping.data.items {
                if !pages.contains(&spot.page)
                    || spot.page >= self.sizes.len()
                    || (!state.filter.is_empty() && spot.field != state.filter)
                {
                    continue;
                }
                let pts: Vec<Pos2> = spot
                    .pts
                    .iter()
                    .map(|&p| self.to_screen(view, spot.page, p))
                    .collect();
                let Some(&first) = pts.first() else {
                    continue;
                };
                let selected = state.selected == Some(spot.id);
                let tint = swatch(&mapping.color(spot));
                let stroke = Stroke::new(if selected { 3.5 } else { 2.0 }, tint);
                let dashed = mapping.dashed(spot);
                let mut line = pts.clone();
                match spot.form {
                    Form::Point => {
                        let fill = tint.gamma_multiply(if dashed { 0.2 } else { 0.6 });
                        painter.circle(first, if selected { 9.0 } else { 7.0 }, fill, stroke);
                    }
                    Form::Line | Form::Area => {
                        if spot.form == Form::Area {
                            fill_polygon(painter, &pts, tint.gamma_multiply(0.18));
                            line.push(first);
                        }
                        if dashed {
                            painter.extend(Shape::dashed_line(&line, stroke, 8.0, 5.0));
                        } else {
                            painter.add(Shape::line(line, stroke));
                        }
                    }
                }
                let label = mapping.label(spot);
                if !label.is_empty() {
                    chip(painter, first + vec2(0.0, -18.0), &label);
                }
            }
        }
        if let Some((page, points)) = &state.draft {
            let line: Vec<Pos2> = points
                .iter()
                .map(|&p| self.to_screen(view, *page, p))
                .collect();
            let tint = color(palette(painter.ctx()).accent);
            for &p in &line {
                painter.circle(p, 3.5, Color32::WHITE, Stroke::new(2.0, tint));
            }
            painter.add(Shape::line(line, Stroke::new(2.0, tint)));
        }
    }

    pub(crate) fn mapping_content(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let settings = project.mapping.data.settings.clone();
        let mut tool = None;
        ui.horizontal(|ui| {
            for form in [None, Some(Form::Point), Some(Form::Line), Some(Form::Area)] {
                let label = form.map_or("Pilih", Form::label);
                let selected = self.mapping_state.tool == form;
                if crate::sidebar::tab_button(ui, label, 62.0, selected, true).clicked() {
                    tool = Some(form);
                }
            }
        });
        if let Some(form) = tool {
            self.mapping_tool(form);
        }
        let state = &mut self.mapping_state;
        dialog::caption(ui, "Jenis uji untuk tanda baru");
        dialog::field(ui, &mut state.kind, "Jenis uji", f32::INFINITY);
        dialog::caption(ui, "Bidang tanda baru");
        let choose = |ui: &mut Ui, id: &str, empty: &str, value: &mut String| {
            egui::ComboBox::from_id_salt(id)
                .width(ui.available_width())
                .selected_text(if value.is_empty() {
                    empty
                } else {
                    value.as_str()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(value, String::new(), empty);
                    for field in &settings.fields {
                        ui.selectable_value(value, field.clone(), field);
                    }
                });
        };
        choose(ui, "bidang-baru", "Tanpa bidang", &mut state.field);
        choose(
            ui,
            "saring-bidang",
            "Tampilkan semua bidang",
            &mut state.filter,
        );
        ui.add_space(tokens::SPACE_2);
        ui.separator();

        let bottom = 2.0 * tokens::CONTROL_MD
            + 2.0 * tokens::SPACE_2
            + tokens::SPACE_2
            + if self.mapping_state.selected.is_some() {
                170.0
            } else {
                0.0
            };
        let height = (ui.max_rect().bottom() - ui.cursor().top() - bottom).max(60.0);
        egui::ScrollArea::vertical()
            .id_salt("daftar-uji")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| self.spot_list(ui));
        self.spot_editor(ui);
        let chosen = self.mapping_state.selected.is_some();
        // Kaki dipaku ke dasar panel: dua pasang tombol, masing-masing selebar panel.
        let foot = Rect::from_min_max(
            pos2(
                ui.max_rect().left(),
                ui.max_rect().bottom() - (2.0 * tokens::CONTROL_MD + tokens::SPACE_2),
            ),
            ui.max_rect().right_bottom(),
        );
        let (next_status, remove, export, configure) = ui
            .scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| {
                ui.spacing_mut().item_spacing.y = tokens::SPACE_2;
                let (next, remove) =
                    dialog::pair_plain(ui, ("Ubah status", chosen), ("Hapus titik", chosen));
                let (export, configure) =
                    dialog::pair(ui, ("Ekspor Excel", true), ("Parameter", true));
                (next, remove, export, configure)
            })
            .inner;
        if next_status {
            self.next_spot_status();
        }
        if remove {
            self.remove_spot();
        }
        if configure {
            self.open_mapping_settings();
        }
        if export {
            self.ask_export_mapping();
        }
    }

    /// Status titik terpilih berganti ke status berikutnya dalam daftar.
    fn next_spot_status(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        let Some(id) = self.mapping_state.selected else {
            return;
        };
        let statuses = &project.mapping.data.settings.statuses;
        let Some(current) = project.mapping.spot(id).map(|s| s.status.clone()) else {
            return;
        };
        let at = statuses.iter().position(|s| s.name == current);
        let Some(next) = statuses.get(at.map_or(0, |i| (i + 1) % statuses.len())) else {
            return;
        };
        let name = next.name.clone();
        project.mapping.update(id, |s| s.status = name);
    }

    fn remove_spot(&mut self) {
        let Some(project) = &mut self.project else {
            return;
        };
        if let Some(id) = self.mapping_state.selected.take() {
            project.mapping.remove(id);
            self.toast("Titik uji dihapus".into(), true);
        }
    }

    fn spot_list(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let mapping = &project.mapping;
        let filter = &self.mapping_state.filter;
        type Row = (u64, usize, String, String, Color32);
        let order = mapping
            .data
            .settings
            .fields
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(""));
        let mut sections: Vec<(String, Vec<Row>)> = Vec::new();
        for field in order {
            let rows: Vec<Row> = mapping
                .data
                .items
                .iter()
                .filter(|s| {
                    s.field == field
                        || (field.is_empty() && !mapping.data.settings.fields.contains(&s.field))
                })
                .filter(|s| filter.is_empty() || s.field == *filter)
                .map(|spot| {
                    let mut name = mapping.label(spot);
                    if !spot.kind.is_empty() && !spot.code.is_empty() {
                        name = format!("{name} · {}", spot.kind);
                    }
                    for param in mapping.data.settings.params.iter().filter(|p| p.on_list) {
                        if let Some(value) = spot.values.get(&param.name) {
                            name = format!("{name} · {value}");
                        }
                    }
                    let right = if spot.status.is_empty() {
                        format!("hal {}", spot.page + 1)
                    } else {
                        spot.status.clone()
                    };
                    (
                        spot.id,
                        spot.page,
                        name,
                        right,
                        swatch(&mapping.color(spot)),
                    )
                })
                .collect();
            if !rows.is_empty() {
                let title = if field.is_empty() {
                    "Tanpa bidang"
                } else {
                    field
                };
                sections.push((title.to_owned(), rows));
            }
        }
        if sections.is_empty() {
            dialog::caption(ui, "Pilih Titik, Jalur, atau Area lalu klik di gambar.");
            return;
        }
        let mut jump = None;
        for (title, rows) in sections {
            let key = ui.make_persistent_id(("bidang-terbuka", &title));
            let open = ui.data(|d| d.get_temp(key)).unwrap_or(true);
            let summary = format!("{} tanda", rows.len());
            if crate::panel::group_header(ui, &title, &summary, open).0 {
                ui.data_mut(|d| d.insert_temp(key, !open));
            }
            if !open {
                continue;
            }
            for (id, page, name, where_, tint) in rows {
                let t = palette(ui.ctx());
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                if self.mapping_state.selected == Some(id) {
                    ui.painter()
                        .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.accent_soft));
                } else if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
                }
                let dot = Rect::from_center_size(
                    pos2(rect.left() + 14.0, rect.center().y),
                    Vec2::splat(9.0),
                );
                ui.painter().rect_filled(dot, 4.0, tint);
                let text = Rect::from_min_max(
                    pos2(rect.left() + 28.0, rect.top()),
                    pos2(rect.right() - 64.0, rect.bottom()),
                );
                ui.painter_at(text).text(
                    text.left_center(),
                    egui::Align2::LEFT_CENTER,
                    &name,
                    theme::body(tokens::FONT_BODY),
                    color(t.text),
                );
                ui.painter().text(
                    pos2(rect.right() - 8.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    where_,
                    theme::body(tokens::FONT_CAPTION),
                    color(t.text_2),
                );
                if response.clicked() {
                    jump = Some((id, page));
                }
            }
        }
        if let Some((id, page)) = jump {
            self.mapping_state.selected = Some(id);
            self.go_to(page);
        }
    }

    /// Isian titik terpilih; disimpan begitu isian ditinggalkan.
    fn spot_editor(&mut self, ui: &mut Ui) {
        let Some(project) = &self.project else {
            return;
        };
        let Some(spot) = self
            .mapping_state
            .selected
            .and_then(|id| project.mapping.spot(id))
            .cloned()
        else {
            return;
        };
        let settings = project.mapping.data.settings.clone();
        let mut edited = spot.clone();
        let mut commit = false;
        ui.separator();
        // Isian disimpan sementara di memori antarmuka selama diketik.
        let text = |ui: &mut Ui, key: &str, hint: &str, value: &mut String| -> bool {
            let id = egui::Id::unique(("uji", spot.id, key.to_owned()));
            let mut buffer = ui
                .data_mut(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| value.clone());
            let field = ui.add(
                egui::TextEdit::singleline(&mut buffer)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            );
            let done = field.lost_focus();
            if field.has_focus() {
                ui.data_mut(|d| d.insert_temp(id, buffer.clone()));
            } else {
                ui.data_mut(|d| d.remove::<String>(id));
            }
            if done {
                *value = buffer;
            }
            done
        };
        egui::ScrollArea::vertical()
            .id_salt("isian-uji")
            .max_height(160.0)
            .show(ui, |ui| {
                commit |= text(ui, "kode", "Kode", &mut edited.code);
                commit |= text(ui, "jenis", "Jenis uji", &mut edited.kind);
                egui::ComboBox::from_id_salt("bidang-titik")
                    .width(ui.available_width())
                    .selected_text(if edited.field.is_empty() {
                        "Tanpa bidang"
                    } else {
                        &edited.field
                    })
                    .show_ui(ui, |ui| {
                        for field in
                            std::iter::once("").chain(settings.fields.iter().map(String::as_str))
                        {
                            let label = if field.is_empty() {
                                "Tanpa bidang"
                            } else {
                                field
                            };
                            if ui.selectable_label(edited.field == field, label).clicked() {
                                field.clone_into(&mut edited.field);
                                commit = true;
                            }
                        }
                    });
                if settings.use_status {
                    ui.horizontal_wrapped(|ui| {
                        for status in &settings.statuses {
                            let on = edited.status == status.name;
                            if ui.selectable_label(on, &status.name).clicked() {
                                status.name.clone_into(&mut edited.status);
                                commit = true;
                            }
                        }
                    });
                }
                commit |= text(ui, "tanggal", "Tanggal", &mut edited.date);
                for param in &settings.params {
                    let value = edited.values.entry(param.name.clone()).or_default();
                    match param.kind {
                        ParamType::Check => {
                            let mut on = !value.is_empty();
                            if ui.checkbox(&mut on, &param.name).changed() {
                                *value = if on {
                                    param.name.clone()
                                } else {
                                    String::new()
                                };
                                commit = true;
                            }
                        }
                        ParamType::Choice => {
                            egui::ComboBox::from_id_salt(("pilihan", &param.name))
                                .width(ui.available_width())
                                .selected_text(if value.is_empty() {
                                    param.name.as_str()
                                } else {
                                    value.as_str()
                                })
                                .show_ui(ui, |ui| {
                                    for option in &param.options {
                                        if ui.selectable_label(value == option, option).clicked() {
                                            value.clone_from(option);
                                            commit = true;
                                        }
                                    }
                                });
                        }
                        _ => commit |= text(ui, &param.name, &param.name, value),
                    }
                }
            });
        let Some(project) = &mut self.project else {
            return;
        };
        if !commit {
            return;
        }
        // Tanggal diterima dalam beberapa bentuk; yang tidak dikenali ditolak.
        let mut bad = false;
        if edited.date != spot.date && !edited.date.trim().is_empty() {
            match parse_date(&edited.date) {
                Some(date) => edited.date = date,
                None => {
                    edited.date.clone_from(&spot.date);
                    bad = true;
                }
            }
        }
        for param in &settings.params {
            let value = edited.values.get(&param.name).cloned().unwrap_or_default();
            if param.kind == ParamType::Number
                && !value.trim().is_empty()
                && value.trim().replace(',', ".").parse::<f64>().is_err()
            {
                bad = true;
                match spot.values.get(&param.name) {
                    Some(old) => edited.values.insert(param.name.clone(), old.clone()),
                    None => edited.values.remove(&param.name),
                };
            }
        }
        edited.values.retain(|_, v| !v.is_empty());
        project.mapping.update(spot.id, |s| *s = edited);
        if bad {
            self.toast(
                "Tanggal atau angka tidak dikenali; tidak disimpan".into(),
                false,
            );
        }
    }

    pub(crate) fn open_mapping_settings(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let settings = project.mapping.data.settings.clone();
        self.mapping_state.settings = Some(Box::new(SettingsForm {
            fields: settings.fields.join(", "),
            options: settings
                .params
                .iter()
                .map(|p| p.options.join(", "))
                .collect(),
            settings,
        }));
    }

    pub(crate) fn export_mapping(&self, path: &Path) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        if project.mapping.data.items.is_empty() {
            return Err("Belum ada titik uji".into());
        }
        std::fs::write(path, xlsx::build(&[sheet(&project.mapping)]))
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka di Excel): {e}"))
    }

    fn ask_export_mapping(&mut self) {
        if let Some(path) = self.save_picker("mapping-uji", "xlsx") {
            let message = match self.export_mapping(&path) {
                Ok(()) => "Mapping uji disimpan".to_owned(),
                Err(error) => error,
            };
            self.toast(message, false);
        }
    }

    pub(crate) fn mapping_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.mapping_state.settings.take() else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        let title = "Parameter uji";
        let response = dialog::show(ctx, "parameter-uji", Size::Medium, title, |ui| {
            egui::ScrollArea::vertical()
                .max_height(380.0)
                .show(ui, |ui| settings_fields(ui, &mut form));
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply = dialog::button(ui, Button::Primary, "Simpan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            return;
        }
        if !apply {
            self.mapping_state.settings = Some(form);
            return;
        }
        let mut settings = form.settings;
        settings.fields = words(&form.fields);
        for (param, options) in settings.params.iter_mut().zip(&form.options) {
            param.name = param.name.trim().to_owned();
            param.options = words(options);
        }
        settings.params.retain(|p| !p.name.is_empty());
        settings.statuses.retain(|s| !s.name.trim().is_empty());
        if let Some(project) = &mut self.project {
            project.mapping.set_settings(settings);
        }
    }
}

fn settings_fields(ui: &mut Ui, form: &mut SettingsForm) {
    let settings = &mut form.settings;
    dialog::check(ui, &mut settings.auto_code, "Kode otomatis");
    dialog::form_row(ui, "Awalan kode", &mut settings.prefix);
    dialog::form_row(ui, "Bidang (pisah koma)", &mut form.fields);
    dialog::check(ui, &mut settings.use_status, "Pakai status");
    if settings.use_status {
        let mut remove = None;
        for (i, status) in settings.statuses.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                dialog::field(ui, &mut status.name, "Nama status", 150.0);
                let mut tint = swatch(&status.color);
                if ui.color_edit_button_srgba(&mut tint).changed() {
                    status.color = format!("#{:02x}{:02x}{:02x}", tint.r(), tint.g(), tint.b());
                }
                if dialog::row_button(ui, "Buang", true).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            settings.statuses.remove(i);
        }
        if dialog::wide_button(ui, Button::Plain, "Tambah status", ui.available_width()).clicked() {
            settings.statuses.push(Status {
                name: String::new(),
                color: "#0a84ff".into(),
            });
        }
    }
    dialog::text(ui, "Parameter");
    let mut remove = None;
    for (i, param) in settings.params.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            dialog::field(ui, &mut param.name, "Nama parameter", 170.0);
            let label = ParamType::ALL
                .iter()
                .find(|(k, _)| *k == param.kind)
                .map_or("", |(_, l)| l);
            egui::ComboBox::from_id_salt(("jenis-parameter", i))
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (kind, label) in ParamType::ALL {
                        ui.selectable_value(&mut param.kind, kind, label);
                    }
                });
            if dialog::row_button(ui, "Buang", true).clicked() {
                remove = Some(i);
            }
        });
        ui.horizontal(|ui| {
            dialog::check(ui, &mut param.on_label, "Di gambar");
            dialog::check(ui, &mut param.on_list, "Di daftar");
        });
        if param.kind == ParamType::Choice
            && let Some(options) = form.options.get_mut(i)
        {
            dialog::wide_field(ui, options, "Pilihan, pisah koma");
        }
    }
    if let Some(i) = remove {
        settings.params.remove(i);
        if i < form.options.len() {
            form.options.remove(i);
        }
    }
    if dialog::wide_button(ui, Button::Plain, "Tambah parameter", ui.available_width()).clicked() {
        settings.params.push(Param::default());
        form.options.push(String::new());
    }
}
