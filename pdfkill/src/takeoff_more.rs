//! Takeoff lanjutan: region berskala, rincian satu ukuran, segitiga tiga sisi, komponen
//! (assembly), pustaka item, dan legenda di gambar.

use std::f64::consts::PI;

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::dialog::{self, Kind as Button, Size};
use crate::measure::{Projection, swatch};
use crate::takeoff::{
    Item, Kind, Point, Unit, format_number, format_quantity, parse_length, parse_ratio,
};
use crate::takeoff_tools::Form;
use crate::theme::{self, tokens};
use crate::viewer::Viewer;

/// Luas dan sudut (derajat, di depan sisi a, b, c) segitiga dari tiga sisinya.
pub fn triangle(a: f64, b: f64, c: f64) -> Option<(f64, [f64; 3])> {
    let sides = [a, b, c];
    let valid =
        sides.iter().all(|&s| s.is_finite() && s > 0.0) && a + b > c && a + c > b && b + c > a;
    if !valid {
        return None;
    }
    let half = (a + b + c) / 2.0;
    let area = (half * (half - a) * (half - b) * (half - c)).sqrt();
    let angle = |opposite: f64, x: f64, y: f64| {
        let cos = (x * x + y * y - opposite * opposite) / (2.0 * x * y);
        cos.clamp(-1.0, 1.0).acos() * 180.0 / PI
    };
    Some((area, [angle(a, b, c), angle(b, a, c), angle(c, a, b)]))
}

/// Satu komponen turunan: kuantitasnya = kuantitas akhir item dikali koefisien.
#[derive(Clone, PartialEq, Debug)]
pub struct Component {
    pub name: String,
    pub unit: String,
    pub coef: f64,
}

pub fn components(item: &Item) -> Vec<Component> {
    let list = item.extra.get("assembly").and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|c| {
            Some(Component {
                name: c["name"].as_str()?.to_owned(),
                unit: c["unit"].as_str().unwrap_or("").to_owned(),
                coef: c["coef"].as_f64().filter(|v| v.is_finite() && *v >= 0.0)?,
            })
        })
        .collect()
}

/// "nama; satuan; koefisien" per baris. Koma desimal diterima, baris kosong dilewati.
pub fn parse_components(text: &str) -> Result<Vec<Component>, String> {
    let mut found = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let wrong = || format!("Baris {}: tulis \"nama; satuan; koefisien\"", i + 1);
        let parts: Vec<&str> = line.split(';').map(str::trim).collect();
        let &[name, unit, coef] = parts.as_slice() else {
            return Err(wrong());
        };
        let coef: f64 = coef.replace(',', ".").parse().map_err(|_| wrong())?;
        if name.is_empty()
            || name.chars().count() > 80
            || unit.chars().count() > 12
            || !(0.0..1e9).contains(&coef)
        {
            return Err(wrong());
        }
        found.push(Component {
            name: name.to_owned(),
            unit: unit.to_owned(),
            coef,
        });
    }
    if found.len() > 100 {
        return Err("Paling banyak 100 komponen per item".into());
    }
    Ok(found)
}

fn components_text(list: &[Component]) -> String {
    list.iter()
        .map(|c| {
            let coef = c.coef.to_string().replace('.', ",");
            format!("{}; {}; {coef}", c.name, c.unit)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Sifat item yang disimpan ke pustaka (tanpa id, kelompok, dan ukuran).
pub fn template(item: &Item) -> Value {
    let mut copy = item.clone();
    copy.id = 0;
    copy.group_id = None;
    copy.hidden = false;
    copy.locked = false;
    copy.extra.remove("location");
    serde_json::to_value(copy).unwrap_or(Value::Null)
}

/// Isian rincian satu ukuran.
pub struct MeasureForm {
    pub id: u64,
    pub height: String,
    pub depth: String,
    pub location: String,
    pub tag: String,
    pub error: String,
}

fn optional_number(text: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse_length(text).map(Some)
}

impl Viewer {
    pub(crate) fn open_measure_form(&mut self, id: u64) {
        let Some(project) = &self.project else {
            return;
        };
        let Some(m) = project.takeoff.data.measures.iter().find(|m| m.id == id) else {
            return;
        };
        let number = |v: Option<f64>| v.map_or(String::new(), |v| v.to_string().replace('.', ","));
        let text = |key: &str| {
            let value = m.extra.get(key).and_then(Value::as_str);
            value.unwrap_or("").to_owned()
        };
        self.takeoff_state.form = Some(Form::Measure(MeasureForm {
            id,
            height: number(m.height),
            depth: number(m.depth),
            location: text("location"),
            tag: text("tag"),
            error: String::new(),
        }));
    }

    /// Dipanggil sesudah dua sudut kotak region diklik.
    pub(crate) fn open_region(&mut self, page: usize, pts: [Point; 2]) {
        self.takeoff_state.form = Some(Form::Region {
            page,
            pts,
            name: String::new(),
            ratio: String::new(),
            error: String::new(),
        });
    }

    pub(crate) fn open_triangle(&mut self) {
        self.takeoff_state.form = Some(Form::Triangle(Default::default()));
    }

    pub(crate) fn open_components(&mut self, id: u64) {
        let Some(item) = self.project.as_ref().and_then(|p| p.takeoff.item(id)) else {
            return;
        };
        let text = components_text(&components(item));
        self.takeoff_state.form = Some(Form::Components {
            id,
            text,
            error: String::new(),
        });
    }

    pub(crate) fn open_library(&mut self) {
        self.takeoff_state.form = Some(Form::Library);
    }

    pub(crate) fn save_to_library(&mut self, id: u64) {
        let Some(item) = self.project.as_ref().and_then(|p| p.takeoff.item(id)) else {
            return;
        };
        let (name, entry) = (item.name.clone(), template(item));
        self.ribbon.edit_library(|library| {
            library.retain(|e| e["name"] != entry["name"] || e["type"] != entry["type"]);
            library.push(entry);
        });
        self.toast(format!("\"{name}\" disimpan ke pustaka"), false);
    }

    /// Buat item dari pustaka. `false` bila isinya tidak terbaca.
    pub(crate) fn use_template(&mut self, entry: &Value) -> bool {
        let Ok(saved) = serde_json::from_value::<Item>(entry.clone()) else {
            return false;
        };
        let Some(project) = &mut self.project else {
            return false;
        };
        let id = project.takeoff.add_item(saved.kind);
        project.takeoff.update_item(id, |item| {
            *item = Item {
                id: item.id,
                group_id: item.group_id,
                ..saved
            };
        });
        true
    }

    pub(crate) fn toggle_takeoff_legend(&mut self) {
        let page = self.page_at(self.center.1);
        if let Some(project) = &mut self.project {
            let at = project.takeoff.legend_at(page).is_none();
            project.takeoff.set_legend(page, at.then_some([12.0, 12.0]));
        }
    }

    pub(crate) fn measure_form(&mut self, ctx: &egui::Context, form: &mut MeasureForm) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let kind = project
            .takeoff
            .data
            .measures
            .iter()
            .find(|m| m.id == form.id)
            .and_then(|m| project.takeoff.item(m.item_id))
            .map(|i| i.kind);
        let Some(kind) = kind else {
            return false;
        };
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(
            ctx,
            "rincian-ukuran",
            Size::Medium,
            "Rincian ukuran",
            |ui| {
                if matches!(kind, Kind::Linear | Kind::Segment | Kind::Arc) {
                    dialog::form_row(ui, "Tinggi sendiri (m)", &mut form.height);
                }
                if matches!(kind, Kind::Area | Kind::Circle) {
                    dialog::form_row(ui, "Kedalaman sendiri (m)", &mut form.depth);
                }
                dialog::form_row(ui, "Lokasi atau fase", &mut form.location);
                dialog::form_row(ui, "Tag", &mut form.tag);
                apply |= dialog::enter(ui);
                dialog::error(ui, &form.error);
                dialog::footer(
                    ui,
                    |_| {},
                    |ui| {
                        apply |= dialog::button(ui, Button::Primary, "Simpan").clicked();
                        cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                    },
                );
            },
        );
        if cancel || response.should_close() {
            return false;
        }
        if !apply {
            return true;
        }
        let parsed =
            optional_number(&form.height).and_then(|h| Ok((h, optional_number(&form.depth)?)));
        match parsed {
            Ok((height, depth)) => {
                let texts = [("location", &form.location), ("tag", &form.tag)];
                if let Some(project) = &mut self.project {
                    project.takeoff.edit_measure(form.id, |m| {
                        m.height = height;
                        m.depth = depth;
                        for (key, text) in texts {
                            let text: String = text.trim().chars().take(60).collect();
                            if text.is_empty() {
                                m.extra.remove(key);
                            } else {
                                m.extra.insert(key.into(), text.into());
                            }
                        }
                    });
                }
                false
            }
            Err(error) => {
                form.error = error;
                true
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn region_form(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        pts: [Point; 2],
        name: &mut String,
        ratio: &mut String,
        error: &mut String,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "region", Size::Small, "Region berskala", |ui| {
            dialog::text(ui, "Ukuran di dalam kotak ini memakai skalanya sendiri.");
            dialog::text(ui, "Nama");
            dialog::wide_field(ui, name, "mis. Detail A");
            dialog::text(ui, "Skala");
            let field = dialog::wide_field(ui, ratio, "1:20");
            apply |= dialog::enter(ui);
            dialog::autofocus(ui, &field);
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Terapkan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            return false;
        }
        if !apply {
            return true;
        }
        match parse_ratio(ratio) {
            Ok(scale) => {
                let added = self
                    .project
                    .as_mut()
                    .is_some_and(|p| p.takeoff.add_region(page, pts, name, scale));
                if !added {
                    self.toast("Kotak region terlalu kecil".into(), false);
                }
                false
            }
            Err(message) => {
                *error = message;
                true
            }
        }
    }

    pub(crate) fn components_form(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        text: &mut String,
        error: &mut String,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "komponen", Size::Medium, "Komponen item", |ui| {
            dialog::text(ui, "Satu baris satu komponen: nama; satuan; koefisien.");
            dialog::text(ui, "Kuantitas komponen = kuantitas akhir item × koefisien.");
            ui.add(
                egui::TextEdit::multiline(text)
                    .hint_text("Bata merah; bh; 70")
                    .desired_rows(6)
                    .desired_width(f32::INFINITY),
            );
            dialog::error(ui, error);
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
            return false;
        }
        if !apply {
            return true;
        }
        match parse_components(text) {
            Ok(list) => {
                if let Some(project) = &mut self.project {
                    project.takeoff.update_item(id, |item| {
                        if list.is_empty() {
                            item.extra.remove("assembly");
                        } else {
                            let list: Vec<Value> = list
                                .iter()
                                .map(|c| json!({ "name": c.name, "unit": c.unit, "coef": c.coef }))
                                .collect();
                            item.extra.insert("assembly".into(), list.into());
                        }
                    });
                }
                false
            }
            Err(message) => {
                *error = message;
                true
            }
        }
    }

    pub(crate) fn library_form(&mut self, ctx: &egui::Context) -> bool {
        let entries = self.ribbon.settings.library.clone();
        let (mut close, mut chosen, mut removed) = (false, None, None);
        let response = dialog::show(ctx, "pustaka", Size::Medium, "Pustaka item", |ui| {
            if entries.is_empty() {
                dialog::text(
                    ui,
                    "Pustaka kosong. Klik kanan item takeoff, lalu Simpan ke pustaka.",
                );
            }
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for (i, entry) in entries.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let name = entry["name"].as_str().unwrap_or("?");
                            ui.add(egui::Label::new(name).truncate());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if dialog::row_button(ui, "Pakai", true).clicked() {
                                        chosen = Some(i);
                                    }
                                    if dialog::row_button(ui, "Buang", true).clicked() {
                                        removed = Some(i);
                                    }
                                },
                            );
                        });
                    }
                });
            dialog::footer(
                ui,
                |_| {},
                |ui| close = dialog::button(ui, Button::Primary, "Tutup").clicked(),
            );
        });
        if let Some(i) = removed {
            self.ribbon.edit_library(|library| {
                if i < library.len() {
                    library.remove(i);
                }
            });
        }
        if let Some(entry) = chosen.and_then(|i| entries.get(i)) {
            if self.use_template(entry) {
                self.toast("Item dibuat dari pustaka".into(), true);
            } else {
                self.toast("Isi pustaka tidak terbaca".into(), false);
            }
            return false;
        }
        !(close || response.should_close())
    }

    /// Region di halaman: kotak putus-putus dengan nama dan skalanya.
    pub(crate) fn draw_regions(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some(project) = &self.project else {
            return;
        };
        let tint = Color32::from_rgb(0xbf, 0x5a, 0xf2);
        for (_, page, [a, b], name, scale) in project.takeoff.regions() {
            if !pages.contains(&page) || page >= self.sizes.len() {
                continue;
            }
            let area =
                Rect::from_two_pos(self.to_screen(view, page, a), self.to_screen(view, page, b));
            let corners = [
                area.left_top(),
                area.right_top(),
                area.right_bottom(),
                area.left_bottom(),
                area.left_top(),
            ];
            painter.extend(egui::Shape::dashed_line(
                &corners,
                Stroke::new(1.5, tint),
                7.0,
                5.0,
            ));
            let ratio = scale / crate::takeoff::M_PER_PAPER_PT;
            let text = format!("{name} 1:{}", format_number(ratio, 0));
            crate::measure::chip(painter, area.left_top() + vec2(40.0, 10.0), text.trim());
        }
    }

    /// Legenda takeoff per halaman: item yang punya ukuran di halaman itu dan jumlahnya.
    pub(crate) fn draw_takeoff_legends(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        self.takeoff_state.legend_areas.borrow_mut().clear();
        let Some(project) = &self.project else {
            return;
        };
        let takeoff = &project.takeoff;
        for page in pages.clone() {
            let Some(mut at) = takeoff.legend_at(page).filter(|_| page < self.sizes.len()) else {
                continue;
            };
            if let Some((on, _, to)) = self.takeoff_state.legend_drag
                && on == page
            {
                at = to;
            }
            let rows: Vec<(Color32, String, String)> = takeoff
                .data
                .items
                .iter()
                .filter(|i| !i.hidden)
                .filter_map(|item| {
                    let t = takeoff.totals_where(item.id, |m| m.page == page);
                    let unit: Unit = t.unit.unwrap_or(item.kind.unit());
                    (t.count > t.unscaled).then(|| {
                        let amount = format_quantity(t.amount, unit);
                        (swatch(&item.color), item.name.clone(), amount)
                    })
                })
                .collect();
            let font = theme::body(12.0);
            let layout = |text: String, font: egui::FontId| {
                painter.layout_no_wrap(text, font, Color32::BLACK)
            };
            let names: Vec<_> = rows
                .iter()
                .map(|r| layout(r.1.clone(), font.clone()))
                .collect();
            let amounts: Vec<_> = rows
                .iter()
                .map(|r| layout(r.2.clone(), font.clone()))
                .collect();
            let widest = |list: &[std::sync::Arc<egui::Galley>]| {
                list.iter().map(|g| g.size().x).fold(0.0, f32::max)
            };
            let title = layout("Legenda".into(), theme::strong(13.0));
            let width = (widest(&names).max(40.0) + widest(&amounts) + 52.0).max(110.0);
            let line = 18.0;
            let area = Rect::from_min_size(
                self.to_screen(view, page, at),
                vec2(width, (rows.len() as f32 + 1.0) * line + 12.0),
            );
            painter.rect(
                area,
                6.0,
                Color32::from_white_alpha(238),
                Stroke::new(1.0, Color32::from_gray(150)),
                StrokeKind::Inside,
            );
            painter.galley(area.min + vec2(10.0, 6.0), title, Color32::BLACK);
            for (i, ((tint, _, _), (name, amount))) in
                rows.iter().zip(names.into_iter().zip(amounts)).enumerate()
            {
                let y = area.top() + 6.0 + (i as f32 + 1.0) * line;
                let key = Rect::from_min_size(pos2(area.left() + 10.0, y + 3.0), Vec2::splat(11.0));
                painter.rect_filled(key, 2.0, *tint);
                painter.galley(pos2(area.left() + 28.0, y), name, Color32::BLACK);
                let x = area.right() - 10.0 - amount.size().x;
                painter.galley(pos2(x, y), amount, Color32::BLACK);
            }
            self.takeoff_state
                .legend_areas
                .borrow_mut()
                .push((page, area));
        }
    }

    /// Seret legenda takeoff. `true` bila seretan dipakai di sini.
    pub(crate) fn takeoff_legend_drag(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        view: &Projection,
    ) -> bool {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let hit = self
                .takeoff_state
                .legend_areas
                .borrow()
                .iter()
                .find(|(_, area)| area.contains(origin))
                .copied();
            if let Some((page, area)) = hit {
                // Selisih titik pegang terhadap sudut legenda, dalam titik layar.
                let grab = origin - area.min;
                let at = self
                    .project
                    .as_ref()
                    .and_then(|p| p.takeoff.legend_at(page));
                self.takeoff_state.legend_drag = at.map(|at| (page, grab, at));
            }
        }
        let Some((page, grab, mut to)) = self.takeoff_state.legend_drag else {
            return false;
        };
        if let Some(pointer) = response.interact_pointer_pos() {
            let corner: Pos2 = pointer - grab;
            if let Some((on, p)) = self.locate(view, corner)
                && on == page
            {
                to = p;
            }
        }
        if response.drag_stopped() {
            self.takeoff_state.legend_drag = None;
            if let Some(project) = &mut self.project {
                project.takeoff.set_legend(page, Some(to));
            }
        } else {
            self.takeoff_state.legend_drag = Some((page, grab, to));
        }
        true
    }
}

pub(crate) fn triangle_form(ctx: &egui::Context, sides: &mut [String; 3]) -> bool {
    let mut close = false;
    let title = "Segitiga dari tiga sisi";
    let response = dialog::show(ctx, "segitiga", Size::Small, title, |ui| {
        for (label, side) in ["Sisi a (m)", "Sisi b (m)", "Sisi c (m)"]
            .iter()
            .zip(sides.iter_mut())
        {
            dialog::form_row(ui, label, side);
        }
        let values: Vec<f64> = sides.iter().filter_map(|s| parse_length(s).ok()).collect();
        if let [a, b, c] = values[..] {
            match triangle(a, b, c) {
                Some((area, angles)) => {
                    dialog::text(ui, &format!("Luas {}", format_quantity(area, Unit::Square)));
                    let list = angles
                        .map(|v| format!("{}°", format_number(v, 1)))
                        .join(", ");
                    dialog::caption(ui, &format!("Sudut di depan a, b, c: {list}"));
                }
                None => dialog::warning(ui, "Ketiga sisi ini tidak membentuk segitiga."),
            }
        }
        ui.add_space(tokens::SPACE_2);
        dialog::footer(
            ui,
            |_| {},
            |ui| close = dialog::button(ui, Button::Primary, "Tutup").clicked(),
        );
    });
    !(close || response.should_close())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takeoff::Takeoff;

    #[test]
    fn triangle_components_and_template() {
        let (area, angles) = triangle(3.0, 4.0, 5.0).unwrap();
        assert!((area - 6.0).abs() < 1e-9 && (angles[2] - 90.0).abs() < 1e-9);
        assert!(triangle(1.0, 2.0, 3.0).is_none());

        let list = parse_components("Bata; bh; 70\n\nSemen; kg; 11,5").unwrap();
        assert_eq!(list[1].coef, 11.5);
        assert_eq!(parse_components(&components_text(&list)).unwrap(), list);
        assert!(parse_components("Bata; 70").is_err());
        assert!(parse_components("Bata; bh; -1").is_err());

        let mut t = Takeoff::default();
        let id = t.add_item(Kind::Area);
        t.update_item(id, |i| {
            i.thickness = Some(0.12);
            i.extra.insert("location".into(), "Lantai 1".into());
        });
        let entry = template(t.item(id).unwrap());
        let saved: Item = serde_json::from_value(entry).unwrap();
        assert_eq!(saved.thickness, Some(0.12));
        assert!(!saved.extra.contains_key("location"));
    }
}
