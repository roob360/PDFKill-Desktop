//! Dialog dan tombol untuk alat dokumen (`doc_ops.rs`). Berkas sumber tidak pernah ditimpa.

use std::path::{Path, PathBuf};

use eframe::egui;
use hayro::hayro_syntax::Pdf;

use crate::background::{Progress, Task};
use crate::dialog::{self, Kind as Button, Size};
use crate::doc_ops::{self, Field, FieldKind};
use crate::overlay_text;
use crate::project::{Bytes, Opened};
use crate::theme::tokens;
use crate::viewer::Viewer;

struct ImageJob {
    pdf: Bytes,
    folder: PathBuf,
    stem: String,
    count: usize,
}

impl ImageJob {
    fn target(&self, page: usize) -> PathBuf {
        self.folder
            .join(format!("{}-hal-{:03}.png", self.stem, page + 1))
    }

    /// Bila dibatalkan atau gagal, gambar yang sudah ditulis dihapus lagi.
    fn run(&self, progress: &Progress) -> Result<usize, String> {
        let pdf = Pdf::new(self.pdf.clone()).map_err(|e| format!("{e:?}"))?;
        let count = pdf.pages().len();
        let mut written = Vec::new();
        let result = (0..count).try_for_each(|i| {
            if progress.cancelled() {
                return Err("Dibatalkan; tidak ada gambar yang disimpan".to_owned());
            }
            let png = doc_ops::page_png(&pdf, i, 150.0)?;
            std::fs::write(self.target(i), png).map_err(|e| e.to_string())?;
            written.push(self.target(i));
            progress.step();
            Ok(())
        });
        if let Err(error) = result {
            // Hanya berkas yang baru saja dibuat; nama-namanya dipastikan belum ada tadi.
            for path in written {
                let _ = std::fs::remove_file(path);
            }
            return Err(error);
        }
        Ok(count)
    }
}

pub enum DocForm {
    Protect {
        password: String,
        again: String,
        error: String,
    },
    Unlock {
        path: PathBuf,
        password: String,
        error: String,
    },
    Fields {
        fields: Vec<Field>,
        error: String,
    },
    Ocr {
        scope: OcrScope,
        layer: bool,
        error: String,
    },
    Grid {
        page: usize,
        grid: crate::grid::Grid,
        /// Pasang juga titik acuan koordinat lokal.
        refs: bool,
    },
    Insert {
        what: Insert,
        /// Kiri, atas, lebar, tinggi dalam mm.
        place: [String; 4],
        value: String,
        error: String,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum OcrScope {
    Page,
    Blank,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Insert {
    Text,
    Image,
    Link,
}

const MM: f64 = 72.0 / 25.4;

fn millimetres(place: &[String; 4]) -> Result<[f64; 4], String> {
    let mut values = [0.0; 4];
    for (slot, text) in values.iter_mut().zip(place) {
        let value = text.trim().replace(',', ".").parse::<f64>().ok();
        *slot = value
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or("Letak dan ukuran harus angka mm")?
            * MM;
    }
    let [x, y, w, h] = values;
    if w <= 0.0 || h <= 0.0 {
        return Err("Lebar dan tinggi harus lebih dari 0".into());
    }
    Ok([x, y, x + w, y + h])
}

impl Viewer {
    /// Tulis hasil ke berkas baru; berkas sumber tidak boleh tertimpa.
    pub(crate) fn write_copy(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        if path.exists() && path.canonicalize().ok() == project.source_path.canonicalize().ok() {
            return Err("Pilih nama lain; berkas sumber tidak boleh ditimpa".into());
        }
        std::fs::write(path, bytes)
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka): {e}"))
    }

    /// Tanya tempat simpan lalu tulis. `false` bila batal.
    fn save_copy_as(&mut self, kind: &str, bytes: &[u8]) -> Result<bool, String> {
        let Some(path) = self.save_picker(kind, "pdf") else {
            return Ok(false);
        };
        self.write_copy(&path, bytes)?;
        self.toast("PDF baru disimpan".into(), false);
        Ok(true)
    }

    pub(crate) fn compress_document(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let before = project.pdf.len();
        match doc_ops::compress(&project.pdf) {
            Ok(bytes) if bytes.len() >= before => {
                self.toast("Sudah padat; tidak ada yang bisa diperkecil".into(), false);
            }
            Ok(bytes) => {
                let after = bytes.len();
                match self.save_copy_as("kompres", &bytes) {
                    Ok(true) => {
                        let kb = |n: usize| n / 1024;
                        self.toast(format!("{} KB menjadi {} KB", kb(before), kb(after)), false);
                    }
                    Ok(false) => {}
                    Err(error) => self.toast(error, false),
                }
            }
            Err(error) => self.toast(error, false),
        }
    }

    /// Pekerjaan PDF ke gambar, siap dijalankan di mana saja.
    fn image_job(&self, folder: &Path) -> Result<ImageJob, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let stem = Path::new(&self.name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let job = ImageJob {
            pdf: project.pdf.clone(),
            folder: folder.to_owned(),
            stem,
            count: self.sizes.len(),
        };
        if (0..job.count).any(|i| job.target(i).exists()) {
            return Err("Sudah ada gambar bernama sama di folder itu".into());
        }
        Ok(job)
    }

    /// Semua halaman sebagai PNG 150 dpi. Berkas yang sudah ada tidak ditimpa.
    #[cfg(test)]
    pub(crate) fn export_images(&mut self, folder: &Path) -> Result<usize, String> {
        self.image_job(folder)?.run(&Progress::default())
    }

    pub(crate) fn ask_export_images(&mut self, ctx: &egui::Context) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        match self.image_job(&folder) {
            Ok(job) => {
                let ctx = ctx.clone();
                self.start_task(move || {
                    Task::spawn("Membuat gambar", job.count, ctx, move |progress| {
                        job.run(progress).map(|n| format!("{n} gambar disimpan"))
                    })
                });
            }
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn ask_images_to_pdf(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("Gambar", &["png", "jpg", "jpeg"])
            .pick_files()
        else {
            return;
        };
        let built = files
            .iter()
            .map(|f| std::fs::read(f).map_err(|e| format!("{}: {e}", f.display())))
            .collect::<Result<Vec<_>, _>>()
            .and_then(|data| doc_ops::images_to_pdf(&data));
        let result = built.and_then(|bytes| {
            let Some(path) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .set_file_name("gambar.pdf")
                .save_file()
            else {
                return Ok(None);
            };
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Ok(Some(path))
        });
        match result {
            Ok(Some(path)) => self.request_open(path),
            Ok(None) => {}
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn open_ocr(&mut self) {
        self.doc_form = Some(DocForm::Ocr {
            scope: OcrScope::Page,
            layer: true,
            error: String::new(),
        });
    }

    /// Deteksi grid halaman yang sedang dilihat, lalu tampilkan hasilnya (templat Daftar hasil).
    pub(crate) fn open_grid(&mut self) {
        let page = self.page_at(self.center.1);
        match self.detect_grid(page) {
            Ok(grid) => {
                self.doc_form = Some(DocForm::Grid {
                    page,
                    grid,
                    refs: true,
                });
            }
            Err(error) => self.toast(error, false),
        }
    }

    /// Hasil deteksi grid: jumlah as, skala, dan tawaran menerapkan skala serta titik acuan.
    fn grid_form(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        grid: &crate::grid::Grid,
        refs: &mut bool,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let scale = grid.scale.as_ref();
        let points = scale
            .map(|s| crate::grid::local_refs(grid, s.mm_per_pt))
            .unwrap_or_default();
        let response = dialog::show(ctx, "grid", Size::Small, "Hasil deteksi grid", |ui| {
            let names = |axes: &[crate::grid::Axis]| {
                axes.iter()
                    .map(|a| a.label.as_deref().unwrap_or("?"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            dialog::text(
                ui,
                &format!(
                    "As tegak: {} ({})\nAs mendatar: {} ({})",
                    grid.axes.vertical.len(),
                    names(&grid.axes.vertical),
                    grid.axes.horizontal.len(),
                    names(&grid.axes.horizontal),
                ),
            );
            match scale {
                Some(s) => {
                    let ratio = s.mm_per_pt / 1000.0 / crate::takeoff::M_PER_PAPER_PT;
                    dialog::text(
                        ui,
                        &format!(
                            "Skala dari angka dimensi: 1:{ratio:.0} ({} dari {} angka sepakat, simpangan {:.1}%)",
                            s.votes, s.total, s.spread
                        ),
                    );
                    if !points.is_empty() {
                        dialog::check(ui, refs, "Pasang 4 titik acuan koordinat lokal");
                    }
                }
                None => dialog::caption(ui, "Skala tidak terbaca dari angka dimensi."),
            }
            ui.add_space(tokens::SPACE_2);
            let (no, yes) = dialog::actions(ui, "Tutup", ("Terapkan", scale.is_some()));
            apply |= yes;
            cancel = no;
        });
        if cancel || response.should_close() {
            return false;
        }
        let Some(scale) = scale.filter(|_| apply) else {
            return true;
        };
        let count = self.sizes.len();
        if let Some(project) = &mut self.project {
            project
                .takeoff
                .set_scale(page, scale.mm_per_pt / 1000.0, count);
            if *refs {
                for r in &points {
                    project
                        .takeoff
                        .add_coord_ref(page, r.pt, r.north, r.east, None);
                }
            }
        }
        false
    }

    /// Dialog OCR menurut desain: halaman ini atau semua halaman tanpa teks, lalu Mulai.
    fn ocr_form(
        &mut self,
        ctx: &egui::Context,
        scope: &mut OcrScope,
        layer: &mut bool,
        error: &mut String,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "ocr", Size::Small, "OCR", |ui| {
            dialog::text(
                ui,
                "Kenali teks pada halaman hasil pindai agar bisa dicari (Indonesia + Inggris, offline).",
            );
            dialog::choices(
                ui,
                scope,
                &[
                    (OcrScope::Page, "Halaman ini"),
                    (OcrScope::Blank, "Semua tanpa teks"),
                ],
            );
            dialog::check(ui, layer, "Simpan sebagai lapisan teks");
            dialog::caption(ui, "Area terpilih: belum tersedia.");
            dialog::error(ui, error);
            ui.add_space(tokens::SPACE_2);
            let (no, yes) = dialog::actions(ui, "Batal", ("Mulai", true));
            apply |= yes;
            cancel = no;
        });
        if cancel || response.should_close() {
            return false;
        }
        if !apply {
            return true;
        }
        match self.start_ocr(ctx, *scope, *layer) {
            Ok(()) => false,
            Err(message) => {
                *error = message;
                true
            }
        }
    }

    /// Pilih tempat simpan, lalu baca halaman di utas lain dan tulis salinan PDF berlapis teks.
    fn start_ocr(
        &mut self,
        ctx: &egui::Context,
        scope: OcrScope,
        layer: bool,
    ) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let pdf = project.pdf.clone();
        let pages = match scope {
            OcrScope::Page => vec![self.page_at(self.center.1)],
            OcrScope::Blank => {
                let blank = crate::ocr::pages_without_text(pdf.clone())?;
                if blank.is_empty() {
                    return Err("Semua halaman sudah punya teks".into());
                }
                blank
            }
        };
        if crate::ocr::Engine::locate().is_none() {
            return Err(
                "Model OCR tidak ditemukan (folder model/ppocr di samping aplikasi)".into(),
            );
        }
        let slot = self.ocr_slot.clone();
        let ctx = ctx.clone();
        self.start_task(move || {
            Task::spawn("Membaca teks (OCR)", pages.len(), ctx, move |progress| {
                let read = crate::ocr::read_pages(&pdf, &pages, 1600, |_| {
                    progress.step();
                    !progress.cancelled()
                })?;
                let count: usize = read.iter().map(|(_, l)| l.len()).sum();
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some((layer, read));
                }
                Ok(format!(
                    "{count} baris terbaca; periksa di panel Tinjau OCR"
                ))
            })
        });
        Ok(())
    }

    pub(crate) fn open_protect(&mut self) {
        self.doc_form = Some(DocForm::Protect {
            password: String::new(),
            again: String::new(),
            error: String::new(),
        });
    }

    pub(crate) fn open_fields(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        match doc_ops::fields(&project.pdf) {
            Ok(fields) if fields.is_empty() => {
                self.toast("Dokumen ini tidak punya isian formulir".into(), false);
            }
            Ok(fields) => {
                self.doc_form = Some(DocForm::Fields {
                    fields,
                    error: String::new(),
                });
            }
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn open_insert(&mut self, what: Insert) {
        let size = match what {
            Insert::Text => ["20", "20", "80", "8"],
            Insert::Image => ["20", "20", "60", "40"],
            Insert::Link => ["20", "20", "60", "8"],
        };
        self.doc_form = Some(DocForm::Insert {
            what,
            place: size.map(str::to_owned),
            value: String::new(),
            error: String::new(),
        });
    }

    /// Sisipkan di halaman yang tampil; hasilnya byte PDF baru.
    pub(crate) fn inserted(
        &self,
        what: Insert,
        page: usize,
        rect: [f64; 4],
        value: &str,
    ) -> Result<Vec<u8>, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        match what {
            Insert::Link => doc_ops::add_link(&project.pdf, page, rect, value),
            Insert::Image => {
                let data = std::fs::read(value.trim()).map_err(|e| format!("Gambar: {e}"))?;
                doc_ops::add_image(&project.pdf, page, rect, &data)
            }
            Insert::Text => {
                if value.trim().is_empty() {
                    return Err("Isi tulisannya dulu".into());
                }
                // Tinggi kotak menentukan ukuran huruf.
                let size = (rect[3] - rect[1]) * 0.8;
                overlay_text::place_text(
                    &project.pdf,
                    page,
                    [rect[0], rect[1] + size],
                    value.trim(),
                    size,
                )
            }
        }
    }

    /// Dipanggil saat berkas gagal dibuka: bila terkunci sandi, tanyakan sandinya.
    pub(crate) fn offer_unlock(&mut self, path: PathBuf) -> bool {
        let locked = std::fs::read(&path)
            .ok()
            .and_then(|bytes| lopdf::Document::load_mem(&bytes).ok())
            .is_some_and(|doc| doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok());
        if locked {
            self.doc_form = Some(DocForm::Unlock {
                path,
                password: String::new(),
                error: String::new(),
            });
        }
        locked
    }

    pub(crate) fn unlock_and_open(&mut self, path: &Path, password: &str) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let open = doc_ops::unlock(&bytes, password)?;
        // Pastikan benar-benar terbaca sebelum dokumen sekarang diganti.
        Pdf::new(std::sync::Arc::new(open.clone())).map_err(|_| "Sandi salah".to_owned())?;
        self.open_bytes(Opened::from_pdf(open, path), path);
        Ok(())
    }

    pub(crate) fn doc_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.doc_form.take() else {
            return;
        };
        let open = match &mut form {
            DocForm::Protect {
                password,
                again,
                error,
            } => self.protect_form(ctx, password, again, error),
            DocForm::Unlock {
                path,
                password,
                error,
            } => self.unlock_form(ctx, path, password, error),
            DocForm::Fields { fields, error } => self.fields_form(ctx, fields, error),
            DocForm::Insert {
                what,
                place,
                value,
                error,
            } => self.insert_form(ctx, *what, place, value, error),
            DocForm::Ocr {
                scope,
                layer,
                error,
            } => self.ocr_form(ctx, scope, layer, error),
            DocForm::Grid { page, grid, refs } => self.grid_form(ctx, *page, grid, refs),
        };
        if open && self.doc_form.is_none() {
            self.doc_form = Some(form);
        }
    }

    fn protect_form(
        &mut self,
        ctx: &egui::Context,
        password: &mut String,
        again: &mut String,
        error: &mut String,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "sandi", Size::Medium, "Kata sandi", |ui| {
            dialog::text(
                ui,
                "Salinan baru dikunci AES-256. Sandi yang lupa tidak bisa dipulihkan.",
            );
            for (hint, value) in [("Sandi", &mut *password), ("Ulangi sandi", &mut *again)] {
                dialog::password_field(ui, value, hint);
            }
            apply |= dialog::enter(ui);
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Simpan sebagai…").clicked();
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
        if password != again {
            *error = "Kedua isian sandi tidak sama".into();
            return true;
        }
        let result = self
            .project
            .as_ref()
            .ok_or_else(|| "Belum ada dokumen".to_owned())
            .and_then(|p| doc_ops::protect(&p.pdf, password))
            .and_then(|bytes| self.save_copy_as("terkunci", &bytes));
        match result {
            Ok(saved) => !saved,
            Err(message) => {
                *error = message;
                true
            }
        }
    }

    fn unlock_form(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        password: &mut String,
        error: &mut String,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let response = dialog::show(ctx, "buka-sandi", Size::Small, "PDF terkunci", |ui| {
            dialog::text(ui, &format!("Masukkan sandi untuk “{name}”."));
            dialog::caption(
                ui,
                "Isi dibuka di memori. Menyimpan proyek .pkp menyimpan isinya tanpa sandi.",
            );
            let field = dialog::password_field(ui, password, "Sandi");
            apply |= dialog::enter(ui);
            dialog::autofocus(ui, &field);
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Buka").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            return false;
        }
        if apply {
            match self.unlock_and_open(path, password) {
                Ok(()) => return false,
                Err(message) => *error = message,
            }
        }
        true
    }

    fn fields_form(
        &mut self,
        ctx: &egui::Context,
        fields: &mut [Field],
        error: &mut String,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "formulir", Size::Medium, "Isi formulir", |ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for field in fields.iter_mut() {
                        if field.kind == FieldKind::Check {
                            let mut on = !field.value.is_empty();
                            if dialog::check(ui, &mut on, &field.name).changed() {
                                field.value = if on { "ya".into() } else { String::new() };
                            }
                        } else {
                            dialog::form_row(ui, &field.name, &mut field.value);
                        }
                    }
                });
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply = dialog::button(ui, Button::Primary, "Simpan sebagai…").clicked();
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
        let result = self
            .project
            .as_ref()
            .ok_or_else(|| "Belum ada dokumen".to_owned())
            .and_then(|p| doc_ops::fill(&p.pdf, fields))
            .and_then(|bytes| self.save_copy_as("terisi", &bytes));
        match result {
            Ok(saved) => !saved,
            Err(message) => {
                *error = message;
                true
            }
        }
    }

    fn insert_form(
        &mut self,
        ctx: &egui::Context,
        what: Insert,
        place: &mut [String; 4],
        value: &mut String,
        error: &mut String,
    ) -> bool {
        let page = self.page_at(self.center.1);
        let title = match what {
            Insert::Text => "Sisipkan teks",
            Insert::Image => "Sisipkan gambar",
            Insert::Link => "Sisipkan tautan",
        };
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "sisipkan", Size::Medium, title, |ui| {
            let body = format!("Di halaman {}. Hasilnya berkas PDF baru.", page + 1);
            dialog::text(ui, &body);
            match what {
                Insert::Text => {
                    dialog::wide_field(ui, value, "Tulisan");
                }
                Insert::Link => {
                    dialog::wide_field(ui, value, "https://…");
                }
                Insert::Image => {
                    ui.horizontal(|ui| {
                        if dialog::button(ui, Button::Plain, "Pilih gambar…").clicked()
                            && let Some(file) = rfd::FileDialog::new()
                                .add_filter("Gambar", &["png", "jpg", "jpeg"])
                                .pick_file()
                        {
                            *value = file.display().to_string();
                        }
                        ui.add(egui::Label::new(value.as_str()).truncate());
                    });
                }
            }
            for (label, slot) in [
                "Dari kiri (mm)",
                "Dari atas (mm)",
                "Lebar (mm)",
                "Tinggi (mm)",
            ]
            .iter()
            .zip(place.iter_mut())
            // Tinggi gambar mengikuti perbandingan aslinya.
            .take(if what == Insert::Image { 3 } else { 4 })
            {
                dialog::form_row(ui, label, slot);
            }
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply = dialog::button(ui, Button::Primary, "Simpan sebagai…").clicked();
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
        let result = millimetres(place)
            .and_then(|rect| self.inserted(what, page, rect, value))
            .and_then(|bytes| self.save_copy_as("disisipi", &bytes));
        match result {
            Ok(saved) => !saved,
            Err(message) => {
                *error = message;
                true
            }
        }
    }
}
