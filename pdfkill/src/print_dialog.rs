//! Dialog Cetak: printer, halaman, kertas, skala, warna, salinan, dan apa saja yang ikut tercetak.
//! Mencetak langsung lewat `print.rs`; tanpa printer, salinan dibuka di penampil PDF (cara lama).

use eframe::egui::{self, Align, Layout};

use crate::app_extra::PrintWith;
use crate::background::Task;
use crate::dialog::{self, Size};
use crate::print::{self, Paper};
use crate::theme::tokens;
use crate::viewer::Viewer;
use crate::{mapping_view, markup_export, markup_view, pdf_export};

/// Lebih dari ini ditanyakan dulu.
const MANY: usize = 40;

pub struct PrintForm {
    printers: Vec<String>,
    printer: usize,
    pages: String,
    paper: Paper,
    fit: bool,
    color: bool,
    copies: String,
    markup: bool,
    takeoff: bool,
    progress: bool,
    test: bool,
    error: String,
    /// Menunggu jawaban "Cetak banyak halaman?".
    asking: Option<usize>,
}

impl Viewer {
    pub(crate) fn open_print(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let (printers, default) = print::printers();
        let printer = default
            .and_then(|d| printers.iter().position(|p| *p == d))
            .unwrap_or(0);
        let has = |n: usize| n > 0;
        self.app_form = Some(crate::app_extra::AppForm::Print(Box::new(PrintForm {
            printers,
            printer,
            pages: String::new(),
            paper: Paper::Default,
            fit: true,
            color: true,
            copies: "1".into(),
            markup: has(project.markup.data.items.len()),
            takeoff: has(project.takeoff.data.measures.len()),
            progress: false,
            test: has(project.mapping.data.items.len()),
            error: String::new(),
            asking: None,
        })));
    }

    /// Satu dokumen PDF berisi apa yang dipilih ikut tercetak.
    fn print_document(&mut self, form: &PrintForm) -> Result<Vec<u8>, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let mut base = project.pdf.to_vec();
        if form.progress {
            let path = std::env::temp_dir().join("PDFKill-Rust-progres-cetak.pdf");
            self.export_progress_pdf(&path)?;
            base = std::fs::read(&path).map_err(|e| e.to_string())?;
        }
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let mut drawings = Vec::new();
        if form.takeoff {
            drawings.extend(markup_export::drawings(&project.takeoff));
        }
        if form.markup {
            drawings.extend(markup_view::drawings(&project.markup.data));
        }
        if form.test {
            drawings.extend(mapping_view::drawings(&project.mapping));
        }
        if drawings.is_empty() {
            return Ok(base);
        }
        pdf_export::burn(&std::sync::Arc::new(base), &markup_export::merged(drawings))
    }

    fn start_print(&mut self, ctx: &egui::Context, form: &PrintForm) -> Result<(), String> {
        let copies = form
            .copies
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|c| (1..=99).contains(c))
            .ok_or("Salinan harus 1 sampai 99")?;
        let pages = print::parse_pages(&form.pages, self.sizes.len())?;
        let bytes = self.print_document(form)?;
        let printer = form
            .printers
            .get(form.printer)
            .ok_or("Pilih printer")?
            .clone();
        let job = print::Job {
            printer: printer.clone(),
            pdf: std::sync::Arc::new(bytes),
            pages,
            paper: form.paper,
            fit: form.fit,
            color: form.color,
            copies,
            output: None,
        };
        let ctx = ctx.clone();
        self.start_task(move || {
            Task::spawn("Mencetak", job.pages.len(), ctx, move |progress| {
                print::print(&job, progress)?;
                Ok(format!("Dikirim ke {printer}"))
            })
        });
        Ok(())
    }

    pub(crate) fn print_form(&mut self, ctx: &egui::Context, form: &mut PrintForm) -> bool {
        if let Some(count) = form.asking {
            return self.print_confirm(ctx, form, count);
        }
        let any_printer = !form.printers.is_empty();
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "cetak", Size::Medium, "Cetak", |ui| {
            row(ui, "Printer", |ui| {
                let current = form.printers.get(form.printer).cloned().unwrap_or_default();
                egui::ComboBox::from_id_salt("printer")
                    .selected_text(if any_printer {
                        current
                    } else {
                        "Tidak ada".into()
                    })
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for (i, name) in form.printers.iter().enumerate() {
                            ui.selectable_value(&mut form.printer, i, name);
                        }
                    });
            });
            dialog::form_row(ui, "Halaman", &mut form.pages);
            row(ui, "Kertas", |ui| {
                dialog::choices(
                    ui,
                    &mut form.paper,
                    &[
                        (Paper::Default, "Bawaan"),
                        (Paper::A4, "A4"),
                        (Paper::A3, "A3"),
                    ],
                );
            });
            row(ui, "Skala", |ui| {
                dialog::choices(
                    ui,
                    &mut form.fit,
                    &[(true, "Pas ke kertas"), (false, "Ukuran asli")],
                );
            });
            row(ui, "Warna", |ui| {
                dialog::choices(
                    ui,
                    &mut form.color,
                    &[(true, "Berwarna"), (false, "Hitam putih")],
                );
            });
            dialog::form_row(ui, "Salinan", &mut form.copies);
            dialog::caption(ui, "Yang ikut dicetak");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::SPACE_4;
                dialog::check(ui, &mut form.markup, "Markup");
                dialog::check(ui, &mut form.takeoff, "Pengukuran");
                dialog::check(ui, &mut form.progress, "Progres");
                dialog::check(ui, &mut form.test, "Titik uji");
            });
            if !any_printer {
                dialog::caption(
                    ui,
                    "Tidak ada printer terpasang; salinan dibuka di penampil PDF.",
                );
            } else {
                dialog::caption(ui, "Lebih dari 40 halaman: dikonfirmasi dulu.");
            }
            dialog::error(ui, &form.error);
            ui.add_space(tokens::SPACE_2);
            let (no, yes) = dialog::actions(ui, "Batal", ("Cetak", true));
            apply |= yes;
            cancel = no;
        });
        if cancel || response.should_close() {
            return false;
        }
        if !apply {
            return true;
        }
        if !any_printer {
            let with = if form.progress {
                PrintWith::Progress
            } else if form.markup || form.takeoff || form.test {
                PrintWith::Takeoff
            } else {
                PrintWith::Plain
            };
            self.print(with);
            return false;
        }
        match print::parse_pages(&form.pages, self.sizes.len()) {
            Ok(pages) if pages.len() > MANY => {
                form.error.clear();
                form.asking = Some(pages.len());
                true
            }
            Ok(_) => self.finish_print(ctx, form),
            Err(error) => {
                form.error = error;
                true
            }
        }
    }

    fn finish_print(&mut self, ctx: &egui::Context, form: &mut PrintForm) -> bool {
        match self.start_print(ctx, form) {
            Ok(()) => false,
            Err(error) => {
                form.error = error;
                true
            }
        }
    }

    fn print_confirm(&mut self, ctx: &egui::Context, form: &mut PrintForm, count: usize) -> bool {
        let name = form.printers.get(form.printer).cloned().unwrap_or_default();
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(
            ctx,
            "cetak-banyak",
            Size::Small,
            "Cetak banyak halaman?",
            |ui| {
                dialog::text(ui, &format!("{count} halaman akan dikirim ke {name}."));
                ui.add_space(tokens::SPACE_2);
                let (no, yes) = dialog::actions(ui, "Batal", ("Cetak", true));
                apply = yes;
                cancel = no;
            },
        );
        if cancel || response.should_close() {
            form.asking = None;
            return true;
        }
        if apply {
            return self.finish_print(ctx, form);
        }
        true
    }
}

/// Satu baris: label di kiri, kendali di kanan.
fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let size = egui::vec2(dialog::LABEL_WIDTH, tokens::CONTROL_MD);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(dialog::LABEL_WIDTH);
            dialog::text(ui, label);
        });
        add(ui);
    });
}
