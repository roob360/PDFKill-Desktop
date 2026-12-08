//! Tombol, dialog, dan penulisan berkas untuk RAB, laporan PDF, PDF bermarkup, anotasi,
//! serta pola nama berkas ekspor.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui;

use crate::dialog::{self, Kind as Button, Size};
use crate::report::export_name;
use crate::report_pdf;
use crate::viewer::Viewer;
use crate::{mapping_view, markup_export, markup_view, pdf_export, rab, xlsx};

pub enum ReportForm {
    Rab {
        /// id item ke isian harga.
        prices: BTreeMap<u64, String>,
        ppn: String,
        step: String,
        error: String,
    },
    Naming {
        pattern: String,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Output {
    Rab,
    Report,
    Markup,
    Annotations,
}

impl Output {
    fn suffix(self) -> &'static str {
        match self {
            Output::Rab => "rab",
            Output::Report => "laporan",
            Output::Markup => "markup",
            Output::Annotations => "ukuran",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Output::Rab => "xlsx",
            _ => "pdf",
        }
    }
}

fn number(text: &str) -> f64 {
    let value = text.trim().replace(',', ".").parse::<f64>().ok();
    value.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
}

impl Viewer {
    /// PPN (persen) dan kelipatan pembulatan yang tersimpan di proyek.
    fn rab_options(&self) -> (f64, f64) {
        let rab = self
            .project
            .as_ref()
            .and_then(|p| p.takeoff.data.extra.get("rab"));
        let value = |key: &str| rab.and_then(|r| r[key].as_f64()).unwrap_or(0.0);
        (value("ppnPct"), value("roundStep"))
    }

    /// Susun satu keluaran dan tulis ke `path`. Dipakai tombol dan perintah.
    pub(crate) fn write_output(&mut self, kind: Output, path: &Path) -> Result<String, String> {
        let (ppn, step) = self.rab_options();
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        if path.exists() && path.canonicalize().ok() == project.source_path.canonicalize().ok() {
            return Err("Pilih nama lain; berkas sumber tidak boleh ditimpa".into());
        }
        let takeoff = &project.takeoff;
        let mut notes = markup_view::drawings(&project.markup.data);
        notes.extend(mapping_view::drawings(&project.mapping));
        let markup = &project.markup.data;
        // Tanda tangan bukan bagian `notes`; dokumen yang hanya bertanda tangan tetap bisa diekspor.
        let signed = markup.show && markup.items.iter().any(|a| a.kind == "sign" && !a.hidden);
        if takeoff.data.measures.is_empty()
            && (kind != Output::Markup || (notes.is_empty() && !signed))
        {
            return Err("Belum ada ukuran takeoff".into());
        }
        let mut done = "Berkas disimpan".to_owned();
        let bytes = match kind {
            Output::Rab => {
                let built = rab::build(takeoff, ppn, step);
                if built.missing_price > 0 {
                    done = format!("RAB disimpan; {} item belum berharga", built.missing_price);
                }
                xlsx::build(&[rab::sheet(&built, ppn, step)])
            }
            Output::Report => {
                let tables = report_pdf::takeoff_tables(takeoff, ppn, step);
                let when = crate::progress_dialog::local_time(&crate::project::iso_time(
                    std::time::SystemTime::now(),
                ));
                report_pdf::render(
                    &format!("Laporan takeoff: {}", self.name),
                    &format!("Dibuat {when}"),
                    &tables,
                )?
            }
            Output::Markup => {
                let mut pages = markup_export::drawings(takeoff);
                pages.extend(notes);
                let bytes = pdf_export::burn(&project.pdf, &markup_export::merged(pages))?;
                crate::doc_tools::burn_signatures(bytes, &project.markup.data)?
            }
            Output::Annotations => {
                let (bytes, written, skipped) = markup_export::annotate(&project.pdf, takeoff)?;
                done = format!("{written} anotasi disimpan, {skipped} dilewati");
                bytes
            }
        };
        std::fs::write(path, bytes)
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka): {e}"))?;
        Ok(done)
    }

    /// Dialog simpan dengan nama dan folder bawaan dari pengaturan.
    pub(crate) fn save_picker(&self, kind: &str, extension: &str) -> Option<PathBuf> {
        let mut picker = rfd::FileDialog::new()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(export_name(&self.name, kind, extension));
        if let Some(folder) = &self.ribbon.settings.export_folder {
            picker = picker.set_directory(folder);
        }
        picker.save_file()
    }

    pub(crate) fn ask_output(&mut self, kind: Output) {
        if let Some(path) = self.save_picker(kind.suffix(), kind.extension()) {
            let message = self.write_output(kind, &path).unwrap_or_else(|e| e);
            self.toast(message, false);
        }
    }

    pub(crate) fn open_rab(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let prices = project
            .takeoff
            .data
            .items
            .iter()
            .map(|item| {
                let price = rab::price_of(item);
                let text = price.map_or(String::new(), |p| p.to_string().replace('.', ","));
                (item.id, text)
            })
            .collect();
        let (ppn, step) = self.rab_options();
        self.report_form = Some(ReportForm::Rab {
            prices,
            ppn: ppn.to_string(),
            step: step.to_string(),
            error: String::new(),
        });
    }

    pub(crate) fn open_naming(&mut self) {
        let pattern = self.ribbon.settings.export_pattern.clone();
        self.report_form = Some(ReportForm::Naming { pattern });
    }

    /// Simpan harga (satu langkah urungkan per item yang berubah), PPN, dan pembulatan.
    fn apply_rab(
        &mut self,
        prices: &BTreeMap<u64, String>,
        ppn: &str,
        step: &str,
    ) -> Result<(), String> {
        let parsed: Vec<(u64, Option<f64>)> = prices
            .iter()
            .map(|(&id, text)| Ok((id, rab::parse_price(text)?)))
            .collect::<Result<_, String>>()?;
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        for (id, price) in parsed {
            project.takeoff.update_item(id, |item| {
                match price {
                    // Angka yang sama tidak dianggap perubahan.
                    Some(p) if rab::price_of(item) == Some(p) => {}
                    Some(p) => {
                        item.extra.insert("price".into(), p.into());
                    }
                    None => {
                        item.extra.remove("price");
                    }
                }
            });
        }
        project
            .takeoff
            .set_rab(number(ppn).min(100.0), number(step));
        Ok(())
    }

    pub(crate) fn report_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.report_form.take() else {
            return;
        };
        let open = match &mut form {
            ReportForm::Rab {
                prices,
                ppn,
                step,
                error,
            } => self.rab_form(ctx, prices, ppn, step, error),
            ReportForm::Naming { pattern } => self.naming_form(ctx, pattern),
        };
        if open {
            self.report_form = Some(form);
        }
    }

    fn rab_form(
        &mut self,
        ctx: &egui::Context,
        prices: &mut BTreeMap<u64, String>,
        ppn: &mut String,
        step: &mut String,
        error: &mut String,
    ) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let rows: Vec<(u64, String)> = project
            .takeoff
            .data
            .items
            .iter()
            .map(|item| {
                let t = project.takeoff.totals(item.id);
                let unit = t.unit.unwrap_or(item.kind.unit());
                let amount = crate::takeoff::format_number(t.order, 2);
                (
                    item.id,
                    format!("{} · {amount} {}", item.name, unit.label()),
                )
            })
            .collect();
        let built = rab::build(&project.takeoff, number(ppn), number(step));
        let (mut save, mut export, mut cancel) = (false, false, false);
        let response = dialog::show(ctx, "rab", Size::Medium, "Estimating (RAB)", |ui| {
            if rows.is_empty() {
                dialog::text(ui, "Belum ada item takeoff.");
            }
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (id, label) in &rows {
                        if let Some(price) = prices.get_mut(id) {
                            dialog::form_row(ui, label, price);
                        }
                    }
                });
            dialog::form_row(ui, "PPN (%)", ppn);
            dialog::form_row(ui, "Bulatkan ke atas (Rp)", step);
            dialog::text(
                ui,
                &format!("Total tersimpan: Rp {}", rab::rupiah(built.rounded)),
            );
            dialog::error(ui, error);
            let width = ui.available_width();
            export = dialog::wide_button(ui, Button::Plain, "Ekspor Excel", width).clicked();
            (cancel, save) = dialog::actions(ui, "Batal", ("Simpan", true));
        });
        if cancel || response.should_close() {
            return false;
        }
        if save || export {
            if let Err(message) = self.apply_rab(prices, ppn, step) {
                *error = message;
                return true;
            }
            if export {
                self.ask_output(Output::Rab);
            }
            return false;
        }
        true
    }

    fn naming_form(&mut self, ctx: &egui::Context, pattern: &mut String) -> bool {
        let folder = self.ribbon.settings.export_folder.clone();
        let (mut save, mut cancel, mut pick, mut clear) = (false, false, false, false);
        let title = "Nama dan folder ekspor";
        let response = dialog::show(ctx, "nama-ekspor", Size::Medium, title, |ui| {
            dialog::text(ui, "Pola nama: {nama}, {jenis}, {tanggal}.");
            dialog::wide_field(ui, pattern, "{nama}-{jenis}");
            let shown = folder
                .as_ref()
                .map_or("Mengikuti Windows".to_owned(), |f| f.display().to_string());
            dialog::caption(ui, &format!("Folder bawaan: {shown}"));
            (pick, clear) = dialog::pair_plain(ui, ("Pilih folder…", true), ("Kosongkan", true));
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    save = dialog::button(ui, Button::Primary, "Simpan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if pick && let Some(chosen) = rfd::FileDialog::new().pick_folder() {
            self.ribbon.set_export_folder(Some(chosen));
        }
        if clear {
            self.ribbon.set_export_folder(None);
        }
        if save {
            self.ribbon.set_export_pattern(pattern.trim());
        }
        !(save || cancel || response.should_close())
    }
}
