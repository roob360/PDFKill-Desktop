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
    legend: bool,
    /// Cap halaman: "hal. n/N" di kanan bawah tiap halaman cetak.
    stamp: bool,
    error: String,
    preview: Option<egui::TextureHandle>,
    preview_key: String,
    preview_rx: Option<std::sync::mpsc::Receiver<Option<egui::ColorImage>>>,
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
            legend: true,
            stamp: false,
            error: String::new(),
            preview: None,
            preview_key: String::new(),
            preview_rx: None,
            asking: None,
        })));
    }

    /// Satu dokumen PDF berisi apa yang dipilih ikut tercetak.
    fn print_document(&mut self, form: &PrintForm) -> Result<Vec<u8>, String> {
        self.print_document_with(form, true)
    }

    /// `progress` = false melewati ekspor progres (untuk pratinjau cepat).
    fn print_document_with(&mut self, form: &PrintForm, progress: bool) -> Result<Vec<u8>, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let mut base = project.pdf.to_vec();
        if form.progress && progress {
            let path = std::env::temp_dir().join("PDFKill-Rust-progres-cetak.pdf");
            self.export_progress_pdf(&path)?;
            base = std::fs::read(&path).map_err(|e| e.to_string())?;
        }
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let mut drawings = Vec::new();
        if form.takeoff {
            drawings.extend(markup_export::drawings_with(&project.takeoff, form.legend));
        }
        if form.markup {
            drawings.extend(markup_view::drawings(&project.markup.data));
        }
        if form.test {
            drawings.extend(mapping_view::drawings(&project.mapping));
        }
        let burned = if drawings.is_empty() {
            base
        } else {
            pdf_export::burn(&std::sync::Arc::new(base), &markup_export::merged(drawings))?
        };
        if form.stamp {
            stamp_pages(&burned)
        } else {
            Ok(burned)
        }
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
        if let Some(rx) = &form.preview_rx
            && let Ok(image) = rx.try_recv()
        {
            form.preview_rx = None;
            form.preview =
                image.map(|i| ctx.load_texture("pratinjau-cetak", i, egui::TextureOptions::LINEAR));
            if form.preview.is_none() {
                form.error = "Pratinjau gagal dibuat".into();
            }
        }
        // Pratinjau dibuat sendiri tiap pilihan isi atau halaman berubah.
        let key = format!(
            "{}|{}{}{}{}{}|{}",
            form.pages, form.markup, form.takeoff, form.test, form.legend, form.stamp, form.color
        );
        if key != form.preview_key && form.preview_rx.is_none() {
            form.preview_key = key;
            self.start_preview(ctx, form);
        }
        let shown = print::parse_pages(&form.pages, self.sizes.len())
            .map(|p| p.len())
            .unwrap_or(0);
        let combo =
            |ui: &mut egui::Ui, id: &str, current: &str, pick: &mut dyn FnMut(&mut egui::Ui)| {
                egui::ComboBox::from_id_salt(id)
                    .selected_text(current)
                    .width(ui.available_width())
                    .show_ui(ui, |ui| pick(ui));
            };
        let response = dialog::show(ctx, "cetak", Size::Table, "Cetak", |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::SPACE_4;
                ui.allocate_ui_with_layout(
                    egui::vec2(236.0, 232.0),
                    Layout::top_down(Align::Center),
                    |ui| {
                        egui::Frame::new()
                            .fill(crate::theme::color(crate::theme::palette(ctx).surface_2))
                            .corner_radius(tokens::RADIUS_LG)
                            .inner_margin(tokens::SPACE_4)
                            .show(ui, |ui| {
                                ui.set_min_size(egui::vec2(204.0, 198.0));
                                match &form.preview {
                                    Some(t) => {
                                        let size = t.size_vec2();
                                        let k = (204.0 / size.x).min(180.0 / size.y);
                                        let shown = ui.add(egui::Image::new((t.id(), size * k)));
                                        ui.painter().rect_stroke(
                                            shown.rect,
                                            0.0,
                                            egui::Stroke::new(
                                                1.0,
                                                crate::theme::color(
                                                    crate::theme::palette(ctx).line,
                                                ),
                                            ),
                                            egui::StrokeKind::Outside,
                                        );
                                    }
                                    None => {
                                        dialog::caption(ui, "Membuat pratinjau…");
                                    }
                                }
                                dialog::caption(ui, &format!("1 / {shown}"));
                            });
                    },
                );
                ui.vertical(|ui| {
                    row(ui, "Printer", |ui| {
                        let current = form.printers.get(form.printer).cloned().unwrap_or_default();
                        combo(
                            ui,
                            "printer",
                            if any_printer { &current } else { "Tidak ada" },
                            &mut |ui| {
                                for (i, name) in form.printers.iter().enumerate() {
                                    ui.selectable_value(&mut form.printer, i, name);
                                }
                            },
                        );
                    });
                    dialog::form_row(ui, "Halaman", &mut form.pages);
                    row(ui, "Kertas", |ui| {
                        let label = match form.paper {
                            Paper::Default => "Bawaan",
                            Paper::A4 => "A4",
                            Paper::A3 => "A3",
                        };
                        combo(ui, "kertas", label, &mut |ui| {
                            ui.selectable_value(&mut form.paper, Paper::Default, "Bawaan");
                            ui.selectable_value(&mut form.paper, Paper::A4, "A4");
                            ui.selectable_value(&mut form.paper, Paper::A3, "A3");
                        });
                    });
                    row(ui, "Skala", |ui| {
                        combo(
                            ui,
                            "skala",
                            if form.fit {
                                "Pas ke kertas"
                            } else {
                                "Ukuran asli"
                            },
                            &mut |ui| {
                                ui.selectable_value(&mut form.fit, true, "Pas ke kertas");
                                ui.selectable_value(&mut form.fit, false, "Ukuran asli");
                            },
                        );
                    });
                    row(ui, "Warna", |ui| {
                        combo(
                            ui,
                            "warna",
                            if form.color {
                                "Berwarna"
                            } else {
                                "Hitam putih"
                            },
                            &mut |ui| {
                                ui.selectable_value(&mut form.color, true, "Berwarna");
                                ui.selectable_value(&mut form.color, false, "Hitam putih");
                            },
                        );
                    });
                    dialog::form_row(ui, "Salinan", &mut form.copies);
                });
            });
            dialog::caption(ui, "Yang ikut dicetak");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::SPACE_4;
                dialog::check(ui, &mut form.markup, "Markup");
                dialog::check(ui, &mut form.takeoff, "Pengukuran");
                dialog::check(ui, &mut form.progress, "Progres");
                dialog::check(ui, &mut form.test, "Titik uji");
                dialog::check(ui, &mut form.legend, "Legenda");
                dialog::check(ui, &mut form.stamp, "Cap halaman");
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

    /// Render halaman pertama yang akan tercetak (dengan isi pilihan) di utas lain.
    fn start_preview(&mut self, ctx: &egui::Context, form: &mut PrintForm) {
        form.error.clear();
        let page = match print::parse_pages(&form.pages, self.sizes.len()) {
            Ok(pages) => pages.first().copied().unwrap_or(0),
            Err(e) => {
                form.error = e;
                return;
            }
        };
        let bytes = match self.print_document_with(form, false) {
            Ok(b) => std::sync::Arc::new(b),
            Err(e) => {
                form.error = e;
                return;
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(render_preview(&bytes, page, 640.0));
            ctx.request_repaint();
        });
        form.preview_rx = Some(rx);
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

/// Halaman `page` (indeks dari 0) sebagai gambar selebar `width` piksel.
fn render_preview(
    bytes: &std::sync::Arc<Vec<u8>>,
    page: usize,
    width: f32,
) -> Option<egui::ColorImage> {
    use hayro::hayro_interpret::InterpreterSettings;
    let pdf = hayro::hayro_syntax::Pdf::new(bytes.clone()).ok()?;
    let page = pdf.pages().get(page)?;
    let (w, h) = page.render_dimensions();
    let scale = (width / w).min(2.0);
    let region = crate::render::Region {
        x: 0,
        y: 0,
        w: (w * scale).floor().max(1.0) as u16,
        h: (h * scale).floor().max(1.0) as u16,
    };
    let cache = hayro::RenderCache::new();
    let image =
        crate::render::render_region(page, &cache, &InterpreterSettings::default(), scale, region)
            .ok()?;
    Some(egui::ColorImage::from_rgba_premultiplied(
        [region.w as usize, region.h as usize],
        image.data_as_u8_slice(),
    ))
}

/// Tulis "hal. n/N" di kanan bawah tiap halaman.
fn stamp_pages(pdf: &[u8]) -> Result<Vec<u8>, String> {
    use crate::overlay_text::{self, Place};
    let mut doc = lopdf::Document::load_mem(pdf).map_err(|e| e.to_string())?;
    let ids: Vec<(u32, lopdf::ObjectId)> = doc.get_pages().into_iter().collect();
    let count = ids.len();
    for (n, id) in ids {
        let (area, rotate) = overlay_text::geometry(&doc, id)?;
        let text = format!("hal. {n}/{count}");
        overlay_text::stamp(
            &mut doc,
            n,
            area,
            rotate,
            &[(Place::BottomRight, text, 9.0)],
        )?;
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}
