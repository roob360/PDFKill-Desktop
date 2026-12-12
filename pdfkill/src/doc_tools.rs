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
    dpi: u32,
    jpg: bool,
}

/// Pilihan resolusi di dialog dan batas untuk perintah `doc.images`.
pub const IMAGE_DPIS: [u32; 4] = [72, 150, 300, 600];

impl ImageJob {
    fn target(&self, page: usize) -> PathBuf {
        self.folder.join(format!(
            "{}-hal-{:03}.{}",
            self.stem,
            page + 1,
            if self.jpg { "jpg" } else { "png" }
        ))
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
            let data = doc_ops::page_image(&pdf, i, self.dpi as f32, self.jpg)?;
            std::fs::write(self.target(i), data).map_err(|e| e.to_string())?;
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
    Insert {
        what: Insert,
        value: String,
        error: String,
    },
    Images {
        jpg: bool,
        dpi: u32,
        marks: bool,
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

/// Tempel tanda tangan yang terlihat ke salinan `pdf`. `markup_view::drawings` tidak
/// memuatnya (gambar, bukan garis), jadi setiap keluaran harus memanggil ini juga.
pub(crate) fn burn_signatures(pdf: Vec<u8>, data: &crate::markup::Data) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    let mut out = pdf;
    let shown = |a: &&crate::markup::Annot| data.show && a.kind == "sign" && !a.hidden;
    for a in data.items.iter().filter(shown) {
        let png = a
            .extra
            .get("img")
            .and_then(|v| v.as_str())
            .and_then(|url| url.split_once(',').map(|(_, b64)| b64))
            .and_then(|b64| base64::engine::general_purpose::STANDARD.decode(b64).ok())
            .ok_or("Tanda tangan tidak terbaca")?;
        out = doc_ops::add_image(&std::sync::Arc::new(out), a.page, a.bounds(), &png)?;
    }
    Ok(out)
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
        self.toast_file("PDF baru disimpan".into(), &path);
        Ok(true)
    }

    /// Ratakan anotasi PDF, isian formulir, serta markup dan tanda tangan buatan aplikasi
    /// ke isi halaman. Bekerja di memori dan bisa diurungkan. Markup aplikasi lalu
    /// disembunyikan (datanya tetap) agar tidak tergambar dua kali.
    pub(crate) fn flatten_document(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let mut pdf = (*project.pdf).clone();
        let mut count = 0;
        if let Ok((bytes, n)) = doc_ops::flatten(&pdf) {
            pdf = bytes;
            count += n;
        }
        let data = &project.markup.data;
        let burned = data.show && data.items.iter().any(|a| !a.hidden);
        let result = if burned {
            self.bake_markup(pdf)
        } else {
            Ok(pdf)
        };
        let pdf = match result {
            Ok(pdf) => pdf,
            Err(error) => return self.toast(error, false),
        };
        if burned {
            count += self.project.as_ref().map_or(0, |p| {
                p.markup.data.items.iter().filter(|a| !a.hidden).count()
            });
        }
        if count == 0 {
            return self.toast(
                "Tidak ada anotasi, isian, atau markup yang bisa diratakan".into(),
                false,
            );
        }
        match self.apply_bytes(pdf) {
            Ok(()) => {
                if burned && let Some(project) = &mut self.project {
                    project.markup.set_show(false);
                }
                self.toast(format!("{count} elemen diratakan"), true);
            }
            Err(error) => self.toast(error, false),
        }
    }

    /// Gambar markup (garis, awan, stempel) dan tanda tangan ke salinan `pdf`.
    pub(crate) fn bake_markup(&self, pdf: Vec<u8>) -> Result<Vec<u8>, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let data = &project.markup.data;
        let mut out = pdf;
        let pages = crate::markup_view::drawings(data);
        if !pages.is_empty() {
            out = crate::pdf_export::burn(&std::sync::Arc::new(out), &pages)?;
        }
        burn_signatures(out, data)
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
    fn image_job(
        &mut self,
        folder: &Path,
        dpi: u32,
        jpg: bool,
        marks: bool,
    ) -> Result<ImageJob, String> {
        if !(36..=1200).contains(&dpi) {
            return Err("Resolusi harus antara 36 dan 1200 dpi".into());
        }
        let pdf = if marks {
            std::sync::Arc::new(self.baked_pdf()?)
        } else {
            self.project
                .as_ref()
                .ok_or("Belum ada dokumen")?
                .pdf
                .clone()
        };
        let stem = Path::new(&self.name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let job = ImageJob {
            pdf,
            folder: folder.to_owned(),
            stem,
            count: self.sizes.len(),
            dpi,
            jpg,
        };
        if (0..job.count).any(|i| job.target(i).exists()) {
            return Err("Sudah ada gambar bernama sama di folder itu".into());
        }
        Ok(job)
    }

    /// Semua halaman sebagai gambar. Berkas yang sudah ada tidak ditimpa.
    pub(crate) fn export_images(
        &mut self,
        folder: &Path,
        dpi: u32,
        jpg: bool,
        marks: bool,
    ) -> Result<usize, String> {
        self.image_job(folder, dpi, jpg, marks)?
            .run(&Progress::default())
    }

    /// Tombol "PDF ke gambar": buka dialog format dan resolusi.
    pub(crate) fn ask_export_images(&mut self) {
        if self.project.is_some() {
            self.doc_form = Some(DocForm::Images {
                jpg: false,
                dpi: 150,
                marks: false,
                error: String::new(),
            });
        }
    }

    fn images_form(
        &mut self,
        ctx: &egui::Context,
        jpg: &mut bool,
        dpi: &mut u32,
        marks: &mut bool,
        error: &mut String,
    ) -> bool {
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "pdf-ke-gambar", Size::Medium, "PDF ke gambar", |ui| {
            dialog::text(
                ui,
                "Setiap halaman jadi satu gambar di folder pilihanmu. Berkas yang sudah ada tidak ditimpa.",
            );
            dialog::choices(ui, jpg, &[(false, "PNG"), (true, "JPG")]);
            let options: Vec<_> = IMAGE_DPIS
                .iter()
                .map(|d| (*d, format!("{d} dpi")))
                .collect();
            let options: Vec<_> = options.iter().map(|(d, l)| (*d, l.as_str())).collect();
            dialog::choices(ui, dpi, &options);
            dialog::check(ui, marks, "Sertakan takeoff, progres, dan markup");
            dialog::caption(
                ui,
                if *jpg {
                    "JPG lebih kecil, tanpa latar bening. Cocok untuk dikirim."
                } else {
                    "PNG tajam untuk garis gambar kerja. Berkasnya lebih besar."
                },
            );
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply = dialog::button(ui, Button::Primary, "Pilih folder…").clicked();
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
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return true;
        };
        match self.image_job(&folder, *dpi, *jpg, *marks) {
            Ok(job) => {
                let ctx = ctx.clone();
                self.start_task(move || {
                    Task::spawn("Membuat gambar", job.count, ctx, move |progress| {
                        job.run(progress).map(|n| format!("{n} gambar disimpan"))
                    })
                });
                false
            }
            Err(message) => {
                *error = message;
                true
            }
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
        // Berlapis (tiga lintasan) hanya untuk lembar gambar; dokumen setinggi F4 cukup sekali.
        let layered = pages
            .iter()
            .any(|&p| self.sizes.get(p).is_some_and(|&(w, h)| w.max(h) > 1100.0));
        let slot = self.ocr_slot.clone();
        let ctx = ctx.clone();
        self.start_task(move || {
            Task::spawn("Membaca teks (OCR)", pages.len(), ctx, move |progress| {
                let mut first = true;
                let read = crate::ocr::read_pages_part(
                    &pdf,
                    &pages,
                    1600,
                    layered,
                    Some(progress.part.clone()),
                    |_| {
                        // Halaman sebelumnya sudah selesai; hitung saat halaman berikutnya mulai.
                        if !std::mem::take(&mut first) {
                            progress.step();
                        }
                        !progress.cancelled()
                    },
                )?;
                progress.step();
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
        self.doc_form = Some(DocForm::Insert {
            what,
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
        style: overlay_text::BoxStyle,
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
                // Tinggi kotak menentukan ukuran huruf terbesar; teks panjang membungkus
                // dan mengecil sampai muat.
                overlay_text::place_box(
                    &project.pdf,
                    page,
                    rect,
                    value.trim(),
                    (rect[3] - rect[1]) * 0.8,
                    style,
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
            DocForm::Insert { what, value, error } => self.insert_form(ctx, *what, value, error),
            DocForm::Images {
                jpg,
                dpi,
                marks,
                error,
            } => self.images_form(ctx, jpg, dpi, marks, error),
            DocForm::Ocr {
                scope,
                layer,
                error,
            } => self.ocr_form(ctx, scope, layer, error),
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
                        } else if field.kind == FieldKind::Radio {
                            ui.label(&field.name);
                            ui.horizontal_wrapped(|ui| {
                                for option in field.options.clone() {
                                    let chosen = field.value == option;
                                    if ui.radio(chosen, &option).clicked() {
                                        field.value = if chosen { String::new() } else { option };
                                    }
                                }
                            });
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
                    apply = dialog::button(ui, Button::Primary, "Terapkan").clicked();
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
            .and_then(|bytes| self.apply_bytes(bytes));
        match result {
            Ok(()) => {
                self.toast("Formulir terisi".into(), true);
                false
            }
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
            let body = format!(
                "Di halaman {}. Letaknya diatur langsung di halaman: seret, tarik titik untuk ukuran.",
                page + 1
            );
            dialog::text(ui, &body);
            match what {
                Insert::Text => {
                    dialog::wide_field(ui, value, "Tulisan");
                }
                Insert::Link => {
                    dialog::wide_field(ui, value, "https://…");
                }
                Insert::Image => {
                    let width = ui.available_width();
                    if dialog::wide_button(ui, Button::Plain, "Pilih gambar…", width).clicked()
                        && let Some(file) = rfd::FileDialog::new()
                            .add_filter("Gambar", &["png", "jpg", "jpeg"])
                            .pick_file()
                    {
                        *value = file.display().to_string();
                    }
                    if !value.is_empty() {
                        ui.add(egui::Label::new(value.as_str()).truncate());
                    }
                }
            }
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply = dialog::button(ui, Button::Primary, "Tempatkan").clicked();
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
        let ready = match what {
            Insert::Text if value.trim().is_empty() => Err("Isi tulisannya dulu"),
            Insert::Link if value.trim().is_empty() => Err("Isi alamat tautan dulu"),
            Insert::Image if value.trim().is_empty() => Err("Pilih gambarnya dulu"),
            Insert::Image if std::fs::read(value.trim()).is_err() => Err("Gambar tidak terbaca"),
            _ => Ok(()),
        };
        match ready {
            Ok(()) => {
                self.start_placement(what, value.clone());
                false
            }
            Err(message) => {
                *error = message.to_owned();
                true
            }
        }
    }
}
