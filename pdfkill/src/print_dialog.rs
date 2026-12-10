//! Dialog Cetak: printer, halaman, kertas, skala, warna, salinan, dan apa saja yang ikut tercetak.
//! Mencetak langsung lewat `print.rs`; tanpa printer, salinan dibuka di penampil PDF (cara lama).

use eframe::egui::{self, Align, Layout};

use crate::app_extra::PrintWith;
use crate::background::Task;
use crate::dialog::{self, Size};
use crate::print::{self, ColorMode, Duplex, Orient, Paper, Scale};
use crate::theme::tokens;
use crate::viewer::Viewer;
use crate::{mapping_view, markup_export, markup_view, pdf_export};

/// Lebih dari ini ditanyakan dulu.
const MANY: usize = 40;

pub struct PrintForm {
    printers: Vec<String>,
    printer: usize,
    /// Tab opsi: 0 Umum, 1 Halaman, 2 Skala, 3 Isi.
    tab: usize,
    /// Rentang halaman dipakai (bila tidak, semua halaman).
    range: bool,
    pages: String,
    paper: Paper,
    orient: Orient,
    duplex: Duplex,
    /// 0 pas kertas, 1 ukuran asli, 2 persen.
    scale_kind: u8,
    percent: String,
    margin: String,
    center: bool,
    per_sheet: u8,
    color: ColorMode,
    /// Resolusi render: 150, 300, atau 600 dpi.
    dpi: u16,
    copies: String,
    collate: bool,
    markup: bool,
    takeoff: bool,
    progress: bool,
    test: bool,
    legend: bool,
    /// Cap halaman: "hal. n/N" di kanan bawah tiap halaman cetak.
    stamp: bool,
    /// Halaman pratinjau: urutan di antara halaman yang akan dicetak.
    nav: usize,
    zoom: f32,
    error: String,
    preview: Option<egui::TextureHandle>,
    preview_key: String,
    preview_rx: Option<std::sync::mpsc::Receiver<Option<egui::ColorImage>>>,
    /// Menunggu jawaban "Cetak banyak halaman?".
    asking: Option<usize>,
}

impl PrintForm {
    fn page_text(&self) -> &str {
        if self.range { &self.pages } else { "" }
    }

    fn scale(&self) -> Result<Scale, String> {
        Ok(match self.scale_kind {
            0 => Scale::Fit,
            1 => Scale::Actual,
            _ => Scale::Percent(
                self.percent
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|p| (10..=400).contains(p))
                    .ok_or("Persen harus 10 sampai 400")?,
            ),
        })
    }

    fn margin_mm(&self) -> Result<f32, String> {
        self.margin
            .trim()
            .replace(',', ".")
            .parse::<f32>()
            .ok()
            .filter(|m| (0.0..=50.0).contains(m))
            .ok_or_else(|| "Margin harus 0 sampai 50 mm".to_owned())
    }
}

impl Viewer {
    pub(crate) fn open_print(&mut self) {
        if let Some(form) = self.default_print_form() {
            self.app_form = Some(crate::app_extra::AppForm::Print(Box::new(form)));
        }
    }

    /// Pilih tab opsi dialog Cetak (untuk foto uji).
    #[cfg(test)]
    pub(crate) fn print_tab(&mut self, tab: usize) {
        if let Some(crate::app_extra::AppForm::Print(form)) = &mut self.app_form {
            form.tab = tab;
            form.per_sheet = 2;
        }
    }

    /// Isian cetak awal; `None` bila belum ada dokumen.
    fn default_print_form(&self) -> Option<PrintForm> {
        let project = self.project.as_ref()?;
        let (printers, default) = print::printers();
        let printer = default
            .and_then(|d| printers.iter().position(|p| *p == d))
            .unwrap_or(0);
        let has = |n: usize| n > 0;
        Some(PrintForm {
            printers,
            printer,
            tab: 0,
            range: false,
            pages: String::new(),
            paper: Paper::Default,
            orient: Orient::Auto,
            duplex: Duplex::Off,
            scale_kind: 0,
            percent: "100".into(),
            margin: "0".into(),
            center: true,
            per_sheet: 1,
            color: ColorMode::Color,
            dpi: 300,
            copies: "1".into(),
            collate: true,
            markup: has(project.markup.data.items.len()),
            takeoff: has(project.takeoff.data.measures.len()),
            progress: false,
            test: has(project.mapping.data.items.len()),
            legend: true,
            stamp: false,
            nav: 0,
            zoom: 1.0,
            error: String::new(),
            preview: None,
            preview_key: String::new(),
            preview_rx: None,
            asking: None,
        })
    }

    /// PDF dengan takeoff, markup, titik uji, dan progres bertanggal (bila ada) tergambar.
    pub(crate) fn baked_pdf(&mut self) -> Result<Vec<u8>, String> {
        let mut form = self.default_print_form().ok_or("Belum ada dokumen")?;
        form.progress = true;
        match self.print_document(&form) {
            Err(e) if e.starts_with("Belum ada penanda bertanggal") => {
                form.progress = false;
                self.print_document(&form)
            }
            other => other,
        }
    }

    /// Perintah `print.send`: cetak sekarang dan tunggu selesai.
    pub(crate) fn command_print(
        &mut self,
        p: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let mut form = self.default_print_form().ok_or("Belum ada dokumen")?;
        let text = |k: &str| p.get(k).and_then(|v| v.as_str()).map(str::to_lowercase);
        let number = |k: &str| p.get(k).and_then(serde_json::Value::as_f64);
        let flag = |k: &str| p.get(k).and_then(serde_json::Value::as_bool);
        if let Some(name) = text("printer") {
            let at = form
                .printers
                .iter()
                .position(|n| n.to_lowercase() == name)
                .ok_or_else(|| format!("Printer tidak ada: {name}"))?;
            form.printer = at;
        }
        if let Some(pages) = p
            .get("pages")
            .and_then(|v| v.as_str())
            .filter(|v| !v.trim().is_empty())
        {
            form.range = true;
            form.pages = pages.to_owned();
        }
        if let Some(v) = text("paper") {
            form.paper = match v.as_str() {
                "default" => Paper::Default,
                "a4" => Paper::A4,
                "a3" => Paper::A3,
                "a2" => Paper::A2,
                "letter" => Paper::Letter,
                "legal" => Paper::Legal,
                _ => return Err("paper: default, a4, a3, a2, letter, legal".into()),
            };
        }
        if let Some(v) = text("orient") {
            form.orient = match v.as_str() {
                "auto" => Orient::Auto,
                "portrait" => Orient::Portrait,
                "landscape" => Orient::Landscape,
                _ => return Err("orient: auto, portrait, landscape".into()),
            };
        }
        if let Some(v) = text("color") {
            form.color = match v.as_str() {
                "color" => ColorMode::Color,
                "gray" => ColorMode::Gray,
                "bw" => ColorMode::BlackWhite,
                _ => return Err("color: color, gray, bw".into()),
            };
        }
        if let Some(v) = number("dpi") {
            form.dpi = match v as u16 {
                150 | 300 | 600 => v as u16,
                _ => return Err("dpi: 150, 300, atau 600".into()),
            };
        }
        if let Some(v) = text("duplex") {
            form.duplex = match v.as_str() {
                "off" => Duplex::Off,
                "long" => Duplex::LongEdge,
                "short" => Duplex::ShortEdge,
                _ => return Err("duplex: off, long, short".into()),
            };
        }
        if let Some(v) = p.get("scale") {
            let raw = v
                .as_str()
                .map(str::to_lowercase)
                .or_else(|| v.as_f64().map(|n| n.to_string()));
            match raw.as_deref() {
                Some("fit") => form.scale_kind = 0,
                Some("actual") => form.scale_kind = 1,
                Some(n) => {
                    form.scale_kind = 2;
                    form.percent = n.trim_end_matches(".0").to_owned();
                }
                None => {}
            }
        }
        if let Some(v) = number("margin_mm") {
            form.margin = v.to_string();
        }
        if let Some(v) = flag("center") {
            form.center = v;
        }
        if let Some(v) = number("per_sheet") {
            form.per_sheet = match v as u8 {
                1 | 2 | 4 => v as u8,
                _ => return Err("per_sheet: 1, 2, atau 4".into()),
            };
        }
        if let Some(v) = number("copies") {
            form.copies = (v as u32).to_string();
        }
        if let Some(v) = flag("collate") {
            form.collate = v;
        }
        if let Some(list) = p.get("content").and_then(|v| v.as_array()) {
            let has = |k: &str| list.iter().any(|v| v.as_str() == Some(k));
            form.markup = has("markup");
            form.takeoff = has("takeoff");
            form.progress = has("progress");
            form.test = has("test");
            form.legend = has("legend");
            form.stamp = has("stamp");
        }
        let job = self.print_job(&form)?;
        let (printer, count) = (job.printer.clone(), job.pages.len());
        let mut job = job;
        job.output = text("output").map(std::path::PathBuf::from);
        print::print(&job, &crate::background::Progress::default())?;
        Ok(serde_json::json!({ "printer": printer, "pages": count }))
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
        let burned = if form.markup {
            crate::doc_tools::burn_signatures(burned, &project.markup.data)?
        } else {
            burned
        };
        if form.stamp {
            stamp_pages(&burned)
        } else {
            Ok(burned)
        }
    }

    /// Susun pekerjaan cetak dari isian (memeriksa semua isian).
    fn print_job(&mut self, form: &PrintForm) -> Result<print::Job, String> {
        let copies = form
            .copies
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|c| (1..=99).contains(c))
            .ok_or("Salinan harus 1 sampai 99")?;
        let pages = print::parse_pages(form.page_text(), self.sizes.len())?;
        let scale = form.scale()?;
        let margin_mm = form.margin_mm()?;
        let bytes = self.print_document(form)?;
        let printer = form
            .printers
            .get(form.printer)
            .ok_or("Pilih printer")?
            .clone();
        Ok(print::Job {
            printer,
            pdf: std::sync::Arc::new(bytes),
            pages,
            paper: form.paper,
            orient: form.orient,
            scale,
            color: form.color,
            dpi: form.dpi,
            duplex: form.duplex,
            copies,
            collate: form.collate,
            margin_mm,
            center: form.center,
            per_sheet: form.per_sheet,
            output: None,
        })
    }

    fn start_print(&mut self, ctx: &egui::Context, form: &PrintForm) -> Result<(), String> {
        let job = self.print_job(form)?;
        let printer = job.printer.clone();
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
        let listed = print::parse_pages(form.page_text(), self.sizes.len()).unwrap_or_default();
        let shown = listed.len();
        form.nav = form.nav.min(shown.saturating_sub(1));
        // Pratinjau dibuat sendiri tiap pilihan isi, halaman, atau warna berubah.
        let key = format!(
            "{}|{}|{}{}{}{}{}|{:?}",
            form.page_text(),
            form.nav,
            form.markup,
            form.takeoff,
            form.test,
            form.legend,
            form.stamp,
            form.color
        );
        if key != form.preview_key && form.preview_rx.is_none() {
            form.preview_key = key;
            self.start_preview(ctx, form);
        }
        let label = if shown == 1 {
            "Cetak 1 halaman".to_owned()
        } else {
            format!("Cetak {shown} halaman")
        };
        let t = crate::theme::palette(ctx);
        let response = dialog::show(ctx, "cetak", Size::Wide, "Cetak", |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::SPACE_4;
                let left = 560.0_f32.min(ui.available_width() * 0.6);
                ui.allocate_ui_with_layout(
                    egui::vec2(left, 480.0),
                    Layout::top_down(Align::Center),
                    |ui| preview_panel(ui, ctx, form, shown),
                );
                ui.vertical(|ui| {
                    ui.set_min_height(530.0);
                    let tabs = [(0, "Umum"), (1, "Halaman"), (2, "Skala"), (3, "Isi")];
                    dialog::choices(ui, &mut form.tab, &tabs);
                    ui.add_space(tokens::SPACE_1);
                    options(ui, form, any_printer);
                });
            });
            ui.add_space(tokens::SPACE_1);
            if !any_printer {
                dialog::caption(
                    ui,
                    "Tidak ada printer terpasang; salinan dibuka di penampil PDF.",
                );
            } else if shown > MANY {
                dialog::caption(ui, "Lebih dari 40 halaman: dikonfirmasi dulu.");
            }
            dialog::error(ui, &form.error);
            let (no, yes) = dialog::actions(ui, "Batal", (&label, shown > 0));
            apply |= yes;
            cancel = no;
        });
        let _ = t;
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
        match print::parse_pages(form.page_text(), self.sizes.len()) {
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

    /// Render halaman pratinjau (dengan isi pilihan dan warna) di utas lain.
    fn start_preview(&mut self, ctx: &egui::Context, form: &mut PrintForm) {
        form.error.clear();
        let page = match print::parse_pages(form.page_text(), self.sizes.len()) {
            Ok(pages) => pages.get(form.nav).copied().unwrap_or(0),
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
        let color = form.color;
        std::thread::spawn(move || {
            let _ = tx.send(render_preview(&bytes, page, 1100.0, color));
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

/// Pratinjau besar berlatar `surface_2`, dengan bilah halaman dan zoom di bawahnya.
fn preview_panel(ui: &mut egui::Ui, ctx: &egui::Context, form: &mut PrintForm, shown: usize) {
    let t = crate::theme::palette(ctx);
    let width = ui.available_width();
    egui::Frame::new()
        .fill(crate::theme::color(t.surface_2))
        .corner_radius(tokens::RADIUS_LG)
        .inner_margin(tokens::SPACE_4)
        .show(ui, |ui| {
            ui.set_width(width - 2.0 * tokens::SPACE_4);
            let area = egui::vec2(ui.available_width(), 396.0);
            ui.allocate_ui_with_layout(area, Layout::top_down(Align::Center), |ui| {
                egui::ScrollArea::both()
                    .max_height(area.y)
                    .show(ui, |ui| match &form.preview {
                        Some(tex) => {
                            let size = tex.size_vec2();
                            let fit = (area.x / size.x).min(area.y / size.y);
                            let image =
                                ui.add(egui::Image::new((tex.id(), size * fit * form.zoom)));
                            ui.painter().rect_stroke(
                                image.rect,
                                0.0,
                                egui::Stroke::new(1.0, crate::theme::color(t.line)),
                                egui::StrokeKind::Outside,
                            );
                        }
                        None => {
                            dialog::caption(ui, "Membuat pratinjau…");
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::SPACE_2;
                let step = |ui: &mut egui::Ui, text: &str, enabled: bool| {
                    ui.add_enabled(
                        enabled,
                        egui::Button::new(text).min_size(egui::vec2(28.0, 28.0)),
                    )
                    .clicked()
                };
                if step(ui, "‹", form.nav > 0) {
                    form.nav -= 1;
                }
                dialog::text(ui, &format!("{} / {}", form.nav + 1, shown.max(1)));
                if step(ui, "›", form.nav + 1 < shown) {
                    form.nav += 1;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if step(ui, "Pas", form.zoom != 1.0) {
                        form.zoom = 1.0;
                    }
                    if step(ui, "+", form.zoom < 4.0) {
                        form.zoom = (form.zoom * 1.25).min(4.0);
                    }
                    dialog::text(ui, &format!("{:.0}%", form.zoom * 100.0));
                    if step(ui, "−", form.zoom > 1.0) {
                        form.zoom = (form.zoom / 1.25).max(1.0);
                    }
                });
            });
        });
}

/// Isi satu tab opsi.
fn options(ui: &mut egui::Ui, form: &mut PrintForm, any_printer: bool) {
    let combo =
        |ui: &mut egui::Ui, id: &str, current: &str, pick: &mut dyn FnMut(&mut egui::Ui)| {
            egui::ComboBox::from_id_salt(id)
                .selected_text(current)
                .width(ui.available_width())
                .show_ui(ui, |ui| pick(ui));
        };
    match form.tab {
        0 => {
            dialog::text(ui, "Printer");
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
            dialog::text(ui, "Warna");
            let colors = [
                (ColorMode::Color, "Berwarna"),
                (ColorMode::Gray, "Skala abu-abu"),
                (ColorMode::BlackWhite, "Hitam putih"),
            ];
            dialog::choices(ui, &mut form.color, &colors);
            dialog::text(ui, "Kualitas");
            let quality = [(150, "Draf 150"), (300, "Normal 300"), (600, "Tinggi 600")];
            dialog::choices(ui, &mut form.dpi, &quality);
            dialog::text(ui, "Kertas");
            let paper = Paper::ALL
                .iter()
                .find(|(p, _)| *p == form.paper)
                .map_or("", |(_, n)| *n);
            combo(ui, "kertas", paper, &mut |ui| {
                for (p, name) in Paper::ALL {
                    ui.selectable_value(&mut form.paper, p, name);
                }
            });
            dialog::text(ui, "Arah kertas");
            let orient = [
                (Orient::Auto, "Otomatis"),
                (Orient::Portrait, "Potret"),
                (Orient::Landscape, "Lanskap"),
            ];
            dialog::choices(ui, &mut form.orient, &orient);
            dialog::text(ui, "Dua sisi");
            let duplex = match form.duplex {
                Duplex::Off => "Satu sisi",
                Duplex::LongEdge => "Dua sisi, balik di sisi panjang",
                Duplex::ShortEdge => "Dua sisi, balik di sisi pendek",
            };
            combo(ui, "duplex", duplex, &mut |ui| {
                ui.selectable_value(&mut form.duplex, Duplex::Off, "Satu sisi");
                ui.selectable_value(
                    &mut form.duplex,
                    Duplex::LongEdge,
                    "Dua sisi, balik di sisi panjang",
                );
                ui.selectable_value(
                    &mut form.duplex,
                    Duplex::ShortEdge,
                    "Dua sisi, balik di sisi pendek",
                );
            });
            dialog::text(ui, "Salinan");
            dialog::wide_field(ui, &mut form.copies, "1");
            dialog::check(ui, &mut form.collate, "Susun per set (1, 2, 3, 1, 2, 3)");
        }
        1 => {
            dialog::text(ui, "Halaman yang dicetak");
            dialog::choices(ui, &mut form.range, &[(false, "Semua"), (true, "Rentang")]);
            if form.range {
                dialog::wide_field(ui, &mut form.pages, "mis. 1-3, 5");
            }
            dialog::text(ui, "Halaman per lembar kertas");
            dialog::choices(ui, &mut form.per_sheet, &[(1, "1"), (2, "2"), (4, "4")]);
            dialog::caption(
                ui,
                "2 dan 4 halaman per lembar menyusun halaman berdampingan.",
            );
        }
        2 => {
            dialog::text(ui, "Skala");
            let scales = [(0, "Pas kertas"), (1, "Ukuran asli"), (2, "Persen")];
            dialog::choices(ui, &mut form.scale_kind, &scales);
            if form.scale_kind == 2 {
                dialog::text(ui, "Persen dari ukuran asli (10 sampai 400)");
                dialog::wide_field(ui, &mut form.percent, "100");
            }
            dialog::text(ui, "Margin tambahan (mm)");
            dialog::wide_field(ui, &mut form.margin, "0");
            dialog::check(ui, &mut form.center, "Di tengah kertas");
        }
        _ => {
            dialog::text(ui, "Yang ikut dicetak");
            dialog::check(ui, &mut form.markup, "Markup");
            dialog::check(ui, &mut form.takeoff, "Pengukuran");
            dialog::check(ui, &mut form.progress, "Progres");
            dialog::check(ui, &mut form.test, "Titik uji");
            dialog::check(ui, &mut form.legend, "Legenda");
            dialog::check(ui, &mut form.stamp, "Cap halaman (hal. n/N)");
        }
    }
}

/// Halaman `page` (indeks dari 0) sebagai gambar selebar `width` piksel.
fn render_preview(
    bytes: &std::sync::Arc<Vec<u8>>,
    page: usize,
    width: f32,
    color: ColorMode,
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
    let mut out = egui::ColorImage::from_rgba_premultiplied(
        [region.w as usize, region.h as usize],
        image.data_as_u8_slice(),
    );
    if color != ColorMode::Color {
        for pixel in &mut out.pixels {
            let [r, g, b] = color.apply([pixel.r(), pixel.g(), pixel.b()]);
            *pixel = egui::Color32::from_rgb(r, g, b);
        }
    }
    Some(out)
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
