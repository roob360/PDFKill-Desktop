//! Dialog "Atur lembar dan tahap", pemberian tanggal, dan tanggal hari ini.

use eframe::egui::{self, Sense, Vec2};

use crate::dialog::{self, Kind as Button, Size};
use crate::measure::swatch;
use crate::presets::GROUPS;
use crate::progress::{self, MAX_STAGES, PALETTE, Sheet, StageInput};
use crate::theme::{self, tokens};
use crate::viewer::Viewer;

#[cfg(windows)]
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

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(time: *mut SystemTime);
    fn SystemTimeToTzSpecificLocalTime(
        zone: *const std::ffi::c_void,
        utc: *const SystemTime,
        local: *mut SystemTime,
    ) -> i32;
}

/// Tanggal hari ini menurut zona waktu komputer, `YYYY-MM-DD`.
#[cfg(windows)]
pub fn today() -> String {
    let mut now = SystemTime::default();
    // SAFETY: `now` seukuran SYSTEMTIME dan hanya diisi oleh panggilan ini.
    unsafe { GetLocalTime(&mut now) };
    format!("{:04}-{:02}-{:02}", now.year, now.month, now.day)
}

#[cfg(not(windows))]
pub fn today() -> String {
    crate::project::iso_time(std::time::SystemTime::now())[..10].to_owned()
}

#[cfg(windows)]
fn to_local(iso: &str) -> Option<String> {
    let number = |from: usize, to: usize| iso.get(from..to)?.parse::<u16>().ok();
    let utc = SystemTime {
        year: number(0, 4)?,
        month: number(5, 7)?,
        day: number(8, 10)?,
        hour: number(11, 13)?,
        minute: number(14, 16)?,
        ..SystemTime::default()
    };
    let mut local = SystemTime::default();
    // SAFETY: kedua penunjuk seukuran SYSTEMTIME; zona kosong berarti zona komputer ini.
    let done = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) };
    (done != 0).then(|| {
        format!(
            "{:02}/{:02}/{:04} pukul {:02}.{:02}",
            local.day, local.month, local.year, local.hour, local.minute
        )
    })
}

#[cfg(not(windows))]
fn to_local(_: &str) -> Option<String> {
    None
}

/// Waktu UTC (ISO 8601) untuk dibaca pengguna, menurut zona komputer.
/// Yang tidak terbaca ditampilkan apa adanya.
pub fn local_time(iso: &str) -> String {
    to_local(iso).unwrap_or_else(|| iso.to_owned())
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
        weight: 1.0,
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
                    weight: s.weight(),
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
                weight: 1.0,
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
        let (mut save, mut cancel, mut remove) = (false, false, false);
        let title = format!("Atur lembar {}", form.page + 1);
        let response = dialog::show(ctx, "atur-lembar", Size::Medium, &title, |ui| {
            dialog::text(
                ui,
                "Satu lembar satu jenis pekerjaan dengan urutan tahapnya.",
            );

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
            dialog::wide_field(ui, &mut form.work, "Nama pekerjaan, mis. Dinding");

            let count = form.stages.len();
            let total: f64 = form.stages.iter().map(|s| s.weight).sum();
            let (mut up, mut gone) = (None, None);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (i, stage) in form.stages.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let (dot, response) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                            ui.painter().rect_filled(dot, 4.0, swatch(&stage.color));
                            if response.on_hover_text("Ganti warna").clicked() {
                                let at = PALETTE
                                    .iter()
                                    .position(|c| c.eq_ignore_ascii_case(&stage.color));
                                let next = at.map_or(0, |at| (at + 1) % PALETTE.len());
                                stage.color = PALETTE[next].to_owned();
                            }
                            // Bobot, persen, "Naik", "Buang" selebar tetap: baris pas sampai tepi.
                            let (weight, percent) = (40.0, 48.0);
                            let width = ui.available_width()
                                - weight
                                - percent
                                - 2.0 * dialog::ROW_BUTTON_MIN
                                - 4.0 * ui.spacing().item_spacing.x;
                            let hint = format!("Tahap {}", i + 1);
                            dialog::field(ui, &mut stage.name, &hint, width);
                            ui.add_sized(
                                [weight, tokens::CONTROL_MD],
                                egui::DragValue::new(&mut stage.weight)
                                    .range(0.0..=1000.0)
                                    .speed(0.5)
                                    .max_decimals(1),
                            )
                            .on_hover_text("Bobot tahap; makin besar makin banyak menambah persen");
                            let share = if total > 0.0 {
                                stage.weight / total * 100.0
                            } else {
                                0.0
                            };
                            ui.add_sized(
                                [percent, tokens::CONTROL_MD],
                                egui::Label::new(format!("= {share:.0}%")),
                            );
                            if dialog::row_button(ui, "Naik", i > 0).clicked() {
                                up = Some(i);
                            }
                            if dialog::row_button(ui, "Buang", count > 1).clicked() {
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
            let width = ui.available_width();
            let add = ui.add_enabled_ui(count < MAX_STAGES, |ui| {
                dialog::wide_button(ui, Button::Plain, "Tambah tahap", width)
            });
            if add.inner.clicked() {
                form.stages.push(blank_stage(count));
            }
            if dialog::wide_button(ui, Button::Plain, "Samakan bobot", width).clicked() {
                form.stages.iter_mut().for_each(|s| s.weight = 1.0);
            }

            dialog::error(ui, &form.error);
            let exists = form.exists;
            dialog::footer(
                ui,
                |ui| {
                    if exists {
                        remove = dialog::button(ui, Button::Danger, "Hapus pengaturan").clicked();
                    }
                },
                |ui| {
                    save = dialog::button(ui, Button::Primary, "Simpan tahap").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
            save |= !cancel && !remove && dialog::enter(ui);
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
    fn local_time_is_readable() {
        let shown = local_time("2026-11-27T10:46:00.000Z");
        assert!(shown.contains("/11/2026 pukul "), "{shown}");
        assert_eq!(local_time("kapan"), "kapan");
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
