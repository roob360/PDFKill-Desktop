//! Dialog "Atur lembar dan tahap", pemberian tanggal, dan tanggal hari ini.

use eframe::egui::{self, Sense, Vec2};

use crate::measure::swatch;
use crate::presets::GROUPS;
use crate::progress::{self, MAX_STAGES, PALETTE, Sheet, StageInput};
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

/// Tanggal hari ini menurut zona waktu komputer, `YYYY-MM-DD`.
#[cfg(windows)]
pub fn today() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut now = SystemTime::default();
    // SAFETY: `now` seukuran SYSTEMTIME dan hanya diisi oleh panggilan ini.
    unsafe { GetLocalTime(&mut now) };
    format!("{:04}-{:02}-{:02}", now.year, now.month, now.day)
}

#[cfg(not(windows))]
pub fn today() -> String {
    crate::project::iso_time(std::time::SystemTime::now())[..10].to_owned()
}

/// "2026-11-05" menjadi "05-11-2026", format isian.
pub fn field_date(iso: &str) -> String {
    if progress::is_iso_date(iso) {
        format!("{}-{}-{}", &iso[8..10], &iso[5..7], &iso[..4])
    } else {
        iso.to_owned()
    }
}

/// Isian dialog atur lembar.
pub struct SheetForm {
    page: usize,
    work: String,
    stages: Vec<StageInput>,
    exists: bool,
    error: String,
}

fn blank_stage(index: usize) -> StageInput {
    StageInput {
        id: None,
        name: String::new(),
        color: PALETTE[index % PALETTE.len()].to_owned(),
    }
}

impl SheetForm {
    fn new(page: usize, sheet: Option<&Sheet>) -> Self {
        let stages = match sheet {
            Some(sheet) => sheet
                .stages
                .iter()
                .map(|s| StageInput {
                    id: Some(s.id.clone()),
                    name: s.name.clone(),
                    color: s.color.clone(),
                })
                .collect(),
            None => vec![blank_stage(0)],
        };
        Self {
            page,
            work: sheet.map(|s| s.work.clone()).unwrap_or_default(),
            stages,
            exists: sheet.is_some(),
            error: String::new(),
        }
    }

    fn use_preset(&mut self, work: &str, names: &[&str]) {
        self.work = work.to_owned();
        let old = std::mem::take(&mut self.stages);
        self.stages = names
            .iter()
            .enumerate()
            .map(|(i, name)| StageInput {
                // Tahap bernama sama tetap memakai tanggal yang sudah ada.
                id: old
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(name))
                    .and_then(|s| s.id.clone()),
                name: (*name).to_owned(),
                color: PALETTE[i % PALETTE.len()].to_owned(),
            })
            .collect();
        self.error.clear();
    }
}

impl Viewer {
    pub(crate) fn open_sheet_setup(&mut self) {
        let page = self.page_at(self.center.1);
        let Some(project) = &self.project else {
            return;
        };
        self.dialogs.sheet = Some(SheetForm::new(page, project.progress.sheet(page)));
    }

    pub(crate) fn sheet_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.dialogs.sheet.take() else {
            return;
        };
        let t = palette(ctx);
        let (mut save, mut cancel, mut remove) = (false, false, false);
        let response = egui::Modal::new(egui::Id::unique("atur-lembar")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(
                egui::RichText::new(format!("Atur lembar {}", form.page + 1))
                    .font(theme::strong(tokens::FONT_TITLE)),
            );
            ui.label(
                egui::RichText::new("Satu lembar satu jenis pekerjaan dengan urutan tahapnya.")
                    .color(color(t.text_2)),
            );
            ui.add_space(tokens::SPACE_2);

            let mut preset = None;
            egui::ComboBox::from_id_salt("template-tahap")
                .selected_text("Pakai template pekerjaan")
                .width(ui.available_width())
                .height(360.0)
                .show_ui(ui, |ui| {
                    for (field, items) in GROUPS {
                        ui.label(
                            egui::RichText::new(*field).font(theme::strong(tokens::FONT_BODY)),
                        );
                        for (work, stages) in *items {
                            if ui.selectable_label(false, *work).clicked() {
                                preset = Some((*work, *stages));
                            }
                        }
                    }
                })
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Template pekerjaan")
                });
            if let Some((work, stages)) = preset {
                form.use_preset(work, stages);
            }
            ui.add(
                egui::TextEdit::singleline(&mut form.work)
                    .hint_text("Nama pekerjaan, mis. Dinding")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(tokens::SPACE_2);

            let count = form.stages.len();
            let (mut up, mut gone) = (None, None);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (i, stage) in form.stages.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let (dot, response) =
                                ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                            ui.painter().rect_filled(dot, 4.0, swatch(&stage.color));
                            if response.on_hover_text("Ganti warna").clicked() {
                                let at = PALETTE
                                    .iter()
                                    .position(|c| c.eq_ignore_ascii_case(&stage.color));
                                let next = at.map_or(0, |at| (at + 1) % PALETTE.len());
                                stage.color = PALETTE[next].to_owned();
                            }
                            ui.add(
                                egui::TextEdit::singleline(&mut stage.name)
                                    .hint_text(format!("Tahap {}", i + 1))
                                    .desired_width(250.0),
                            );
                            if ui.add_enabled(i > 0, egui::Button::new("Naik")).clicked() {
                                up = Some(i);
                            }
                            if ui
                                .add_enabled(count > 1, egui::Button::new("Buang"))
                                .clicked()
                            {
                                gone = Some(i);
                            }
                        });
                    }
                });
            if let Some(i) = up {
                form.stages.swap(i - 1, i);
            }
            if let Some(i) = gone {
                form.stages.remove(i);
            }
            if ui
                .add_enabled(count < MAX_STAGES, egui::Button::new("Tambah tahap"))
                .clicked()
            {
                form.stages.push(blank_stage(count));
            }

            if !form.error.is_empty() {
                ui.label(egui::RichText::new(&form.error).color(color(t.warning)));
            }
            ui.add_space(tokens::SPACE_2);
            ui.horizontal(|ui| {
                save = ui.button("Simpan tahap").clicked();
                cancel = ui.button("Batal").clicked();
                if form.exists {
                    remove = ui.button("Hapus pengaturan lembar").clicked();
                }
            });
        });
        cancel |= response.should_close();

        if cancel {
            return;
        }
        let sheet = if remove {
            None
        } else if save {
            match progress::build_sheet(&form.work, &form.stages) {
                Ok(sheet) => Some(sheet),
                Err(error) => {
                    form.error = error;
                    self.dialogs.sheet = Some(form);
                    return;
                }
            }
        } else {
            self.dialogs.sheet = Some(form);
            return;
        };
        if let Some(project) = &mut self.project {
            project.progress.set_sheet(form.page, sheet);
        }
        self.stop_brush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::parse_date;

    #[test]
    fn today_and_field_format() {
        assert!(progress::is_iso_date(&today()));
        assert_eq!(field_date("2026-11-05"), "05-11-2026");
        assert_eq!(parse_date(&field_date(&today())), Some(today()));
    }

    #[test]
    fn presets_build_valid_sheets() {
        for (_, items) in GROUPS {
            for (work, names) in *items {
                let mut form = SheetForm::new(0, None);
                form.use_preset(work, names);
                progress::build_sheet(&form.work, &form.stages).expect(work);
            }
        }
    }
}
