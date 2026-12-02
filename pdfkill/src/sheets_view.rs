//! Tab Lembar di panel kiri: nomor dan judul tiap halaman, baca otomatis dari title block,
//! ganti nama massal, dan penulisan bookmark PDF dari daftar lembar.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Margin, Sense, Ui, vec2};

use crate::background::Task;
use crate::dialog::{self, Size};
use crate::sheets::{self, Data};
use crate::theme::{color, palette, tokens};
use crate::viewer::Viewer;

pub type Slot = Arc<Mutex<Option<Vec<(usize, Option<String>, Option<String>)>>>>;

const ROW: f32 = 40.0;

pub enum SheetForm {
    Edit {
        page: usize,
        no: String,
        title: String,
    },
    Rename {
        pages: String,
        pattern: String,
        start: String,
        error: String,
    },
}

impl Viewer {
    /// Baca nomor dan judul halaman yang belum bernama (atau bernama tebakan) di utas lain.
    pub(crate) fn scan_sheets(&mut self, ctx: &egui::Context) {
        let Some(project) = &self.project else {
            return;
        };
        let pages: Vec<usize> = (0..self.sizes.len())
            .filter(|&p| project.sheets.get(p).is_none_or(|s| s.auto))
            .collect();
        if pages.is_empty() {
            self.toast("Semua lembar sudah bernama".into(), false);
            return;
        }
        let (pdf, slot, ctx) = (project.pdf.clone(), self.sheet_slot.clone(), ctx.clone());
        self.start_task(move || {
            Task::spawn(
                "Membaca nomor dan judul lembar",
                pages.len(),
                ctx,
                move |progress| {
                    let doc = hayro::hayro_syntax::Pdf::new(pdf).map_err(|e| format!("{e:?}"))?;
                    let sheet_list = doc.pages();
                    let cache = hayro::hayro_interpret::InterpreterCache::new();
                    let settings = hayro::hayro_interpret::InterpreterSettings::default();
                    let mut found = Vec::new();
                    for &page in &pages {
                        if progress.cancelled() {
                            break;
                        }
                        if let Some(sheet) = sheet_list.get(page) {
                            let content = crate::extract::page_content(sheet, &cache, &settings);
                            let (w, h) = sheet.render_dimensions();
                            let lines = sheets::lines(&content.chars);
                            let (no, title) = sheets::guess(&lines, (f64::from(w), f64::from(h)));
                            found.push((page, no, title));
                        }
                        progress.step();
                    }
                    let named = found
                        .iter()
                        .filter(|f| f.1.is_some() || f.2.is_some())
                        .count();
                    if let Ok(mut slot) = slot.lock() {
                        *slot = Some(found);
                    }
                    Ok(format!("{named} lembar terbaca; periksa di tab Lembar"))
                },
            )
        });
    }

    pub(crate) fn take_sheet_scan(&mut self) {
        let Some(found) = self.sheet_slot.lock().ok().and_then(|mut s| s.take()) else {
            return;
        };
        if let Some(project) = &mut self.project {
            for (page, no, title) in found {
                let (no, title) = (no.unwrap_or_default(), title.unwrap_or_default());
                project.sheets.set(page, &no, &title, true);
            }
            project.sheets_rev += 1;
        }
    }

    pub(crate) fn sheets_tab(&mut self, ui: &mut Ui) {
        let t = palette(ui.ctx());
        let count = self.sizes.len();
        let current = self.page_at(self.center.1);
        let ctx = ui.ctx().clone();
        let mut open_form = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
            let half = (ui.available_width() - tokens::SPACE_2) / 2.0;
            let size = vec2(half, tokens::CONTROL_MD);
            if ui
                .add_sized(size, egui::Button::new("Baca otomatis"))
                .clicked()
            {
                self.scan_sheets(&ctx);
            }
            if ui
                .add_sized(size, egui::Button::new("Ganti nama massal"))
                .clicked()
            {
                open_form = Some(SheetForm::Rename {
                    pages: format!("1-{count}"),
                    pattern: "Lantai {n}".into(),
                    start: "1".into(),
                    error: String::new(),
                });
            }
        });
        ui.add_space(tokens::SPACE_2);
        ui.add(
            egui::TextEdit::singleline(&mut self.sidebar.sheet_filter)
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(8, 6))
                .hint_text("Cari nomor, judul, atau halaman…"),
        );
        ui.add_space(tokens::SPACE_2);
        let empty = Data::default();
        let data = self.project.as_ref().map_or(&empty, |p| &p.sheets);
        let shown = data.filter(count, &self.sidebar.sheet_filter);
        let mut jump = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW, shown.len(), |ui, range| {
                for &page in &shown[range] {
                    let sheet = data.get(page);
                    let (row, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    if page == current {
                        ui.painter()
                            .rect_filled(row, tokens::RADIUS_CONTROL, color(t.accent_soft));
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(row, tokens::RADIUS_CONTROL, color(t.hover));
                    }
                    let (no, title) = sheet.map_or((String::new(), String::new()), |s| {
                        (s.no.clone(), s.title.clone())
                    });
                    let first = if no.is_empty() {
                        sheets::label(page, sheet)
                    } else {
                        no
                    };
                    let faint = sheet.is_some_and(|s| s.auto);
                    let ink = if faint {
                        color(t.text_2)
                    } else {
                        color(t.text)
                    };
                    ui.painter().text(
                        row.left_top() + vec2(8.0, 6.0),
                        egui::Align2::LEFT_TOP,
                        first,
                        egui::FontId::proportional(tokens::FONT_BODY),
                        ink,
                    );
                    let second = if title.is_empty() {
                        format!("Halaman {}", page + 1)
                    } else {
                        format!("{title} · hal. {}", page + 1)
                    };
                    ui.painter().text(
                        row.left_top() + vec2(8.0, 22.0),
                        egui::Align2::LEFT_TOP,
                        second,
                        egui::FontId::proportional(tokens::FONT_CAPTION),
                        color(t.text_2),
                    );
                    if response.clicked() {
                        jump = Some(page);
                    }
                    if response.double_clicked() {
                        open_form = Some(SheetForm::Edit {
                            page,
                            no: sheet.map(|s| s.no.clone()).unwrap_or_default(),
                            title: sheet.map(|s| s.title.clone()).unwrap_or_default(),
                        });
                    }
                    response.on_hover_text("Klik ganda untuk mengubah nama");
                }
            });
        if let Some(page) = jump {
            self.go_to(page);
        }
        if open_form.is_some() {
            self.sheet_form = open_form;
        }
    }

    pub(crate) fn lembar_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.sheet_form.take() else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        let title = match form {
            SheetForm::Edit { .. } => "Nama lembar",
            SheetForm::Rename { .. } => "Ganti nama massal",
        };
        let response = dialog::show(ctx, "lembar", Size::Medium, title, |ui| {
            let width = ui.available_width();
            match &mut form {
                SheetForm::Edit { page, no, title } => {
                    dialog::text(
                        ui,
                        &format!(
                            "Halaman {}. Kosongkan keduanya untuk menghapus nama.",
                            *page + 1
                        ),
                    );
                    ui.label("Nomor lembar");
                    dialog::field(ui, no, "mis. A-101", width);
                    ui.label("Judul lembar");
                    dialog::field(ui, title, "mis. DENAH LANTAI 1", width);
                }
                SheetForm::Rename {
                    pages,
                    pattern,
                    start,
                    error,
                } => {
                    dialog::text(
                        ui,
                        "{n} = nomor urut, {p} = nomor halaman. Nomor lembar tidak berubah.",
                    );
                    ui.label("Halaman");
                    dialog::field(ui, pages, "1-3, 5", width);
                    ui.label("Pola judul");
                    dialog::field(ui, pattern, "Lantai {n}", width);
                    ui.label("Mulai dari");
                    dialog::field(ui, start, "1", width);
                    dialog::error(ui, error);
                }
            }
            apply |= dialog::enter(ui);
            ui.add_space(tokens::SPACE_2);
            let (no, yes) = dialog::actions(ui, "Batal", ("Simpan", true));
            apply |= yes;
            cancel = no;
        });
        if cancel || response.should_close() {
            return;
        }
        if apply {
            let count = self.sizes.len();
            match &mut form {
                SheetForm::Edit { page, no, title } => {
                    if let Some(project) = &mut self.project {
                        project.sheets.set(*page, no, title, false);
                        project.sheets_rev += 1;
                    }
                    return;
                }
                SheetForm::Rename {
                    pages,
                    pattern,
                    start,
                    error,
                } => match crate::pages::parse_pages(pages, count) {
                    Ok(list) if !pattern.trim().is_empty() => {
                        let first = start.trim().parse::<i64>().unwrap_or(1);
                        let list: Vec<usize> = list.into_iter().map(|n| n as usize - 1).collect();
                        if let Some(project) = &mut self.project {
                            sheets::rename_pattern(
                                &mut project.sheets,
                                &list,
                                pattern.trim(),
                                first,
                            );
                            project.sheets_rev += 1;
                        }
                        return;
                    }
                    Ok(_) => *error = "Isi pola judulnya".into(),
                    Err(message) => *error = message,
                },
            }
        }
        self.sheet_form = Some(form);
    }
}
