//! Dialog Takeoff tambahan: kelompok, tampilan dan satuan, salin ke halaman,
//! verifikasi skala, dan ekspor CSV.

use std::cell::RefCell;
use std::path::Path;

use eframe::egui::{self, Rect, Vec2};

use crate::coords;
use crate::dialog::{self, Kind as Button, Size};
use crate::pages::parse_pages;
use crate::takeoff::{NumberFormat, Point, Unit, format_number, format_quantity, parse_length};
use crate::takeoff_list::{self, View};
use crate::takeoff_more::{self, MeasureForm};
use crate::viewer::Viewer;

/// Keadaan daftar takeoff; tidak disimpan di proyek.
#[derive(Default)]
pub struct TakeoffState {
    pub view: View,
    pub query: String,
    /// Hanya item ini yang ditampilkan di gambar.
    pub solo: Option<u64>,
    pub form: Option<Form>,
    /// Letak legenda di layar pada bingkai terakhir.
    pub legend_areas: RefCell<Vec<(usize, Rect)>>,
    /// (halaman, titik pegang di legenda, letak sekarang)
    pub legend_drag: Option<(usize, Vec2, Point)>,
}

pub enum Form {
    Measure(MeasureForm),
    Region {
        page: usize,
        pts: [Point; 2],
        name: String,
        ratio: String,
        error: String,
    },
    Triangle([String; 3]),
    Components {
        id: u64,
        text: String,
        error: String,
    },
    Library,
    /// `id` kosong = kelompok baru.
    Group {
        id: Option<u64>,
        name: String,
    },
    Options,
    CopyPages {
        pages: String,
        error: String,
    },
    /// Panjang garis menurut skala halaman, dalam meter.
    Coordinate {
        page: usize,
        pt: Point,
        text: String,
        zone: String,
        error: String,
    },
    Verify {
        page: usize,
        measured: f64,
        actual: String,
        error: String,
    },
}

/// Selisih skala yang masih dianggap benar, dalam persen.
const SCALE_TOLERANCE: f64 = 1.0;

/// Selisih panjang terukur terhadap panjang sebenarnya, dalam persen.
pub fn scale_difference(measured: f64, actual: f64) -> f64 {
    (measured - actual) / actual * 100.0
}

impl Viewer {
    pub(crate) fn open_group_form(&mut self, id: Option<u64>) {
        let name = id
            .and_then(|id| {
                let groups = &self.project.as_ref()?.takeoff.data.groups;
                groups.iter().find(|g| g.id == id).map(|g| g.name.clone())
            })
            .unwrap_or_default();
        self.takeoff_state.form = Some(Form::Group { id, name });
    }

    pub(crate) fn open_takeoff_options(&mut self) {
        self.takeoff_state.form = Some(Form::Options);
    }

    pub(crate) fn open_copy_pages(&mut self) {
        self.takeoff_state.form = Some(Form::CopyPages {
            pages: String::new(),
            error: String::new(),
        });
    }

    /// Dipanggil sesudah dua titik alat verifikasi diklik.
    pub(crate) fn open_verify(&mut self, page: usize, length: f64) {
        let scale = self.project.as_ref().and_then(|p| p.takeoff.scale_of(page));
        match scale {
            Some(scale) => {
                self.takeoff_state.form = Some(Form::Verify {
                    page,
                    measured: length * scale,
                    actual: String::new(),
                    error: String::new(),
                });
            }
            None => self.toast("Atur skala halaman ini dulu".into(), false),
        }
    }

    /// Salin ukuran halaman yang tampil ke halaman `pages`, mis. "2-4, 7".
    pub(crate) fn copy_measures(&mut self, from: usize, pages: &str) -> Result<usize, String> {
        let targets: Vec<usize> = parse_pages(pages, self.sizes.len())?
            .into_iter()
            .map(|n| n as usize - 1)
            .collect();
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        match project.takeoff.copy_to_pages(from, &targets) {
            0 => Err("Tidak ada ukuran yang bisa disalin dari halaman ini".into()),
            count => Ok(count),
        }
    }

    /// Dipanggil sesudah titik acuan diklik.
    pub(crate) fn open_coordinate(&mut self, page: usize, pt: Point) {
        let zone = self
            .project
            .as_ref()
            .and_then(|p| p.takeoff.coord_system().zone)
            .map(|z| z.to_string())
            .unwrap_or_default();
        self.takeoff_state.form = Some(Form::Coordinate {
            page,
            pt,
            text: String::new(),
            zone,
            error: String::new(),
        });
    }

    fn coordinate_form(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        pt: Point,
        text: &mut String,
        zone: &mut String,
        error: &mut String,
    ) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let mut system = project.takeoff.coord_system();
        let refs = project.takeoff.coord_refs(page);
        let fit = project.takeoff.coord_fit(page);
        let summary = project.takeoff.coord_summary();
        let (mut apply, mut cancel, mut removed, mut clear) = (false, false, None, false);
        let response = dialog::show(ctx, "titik-acuan", Size::Medium, "Titik acuan", |ui| {
            dialog::text(ui, "Sistem koordinat");
            dialog::choices(
                ui,
                &mut system.utm,
                &[(false, "Lokal proyek"), (true, "UTM")],
            );
            if system.utm {
                dialog::choices(
                    ui,
                    &mut system.south,
                    &[(true, "Selatan"), (false, "Utara")],
                );
                dialog::text(ui, "Zona UTM (Indonesia 46 sampai 54)");
                dialog::wide_field(ui, zone, "mis. 49");
                system.zone = zone.trim().parse().ok();
            }
            dialog::text(ui, "Urutan isian");
            dialog::choices(
                ui,
                &mut system.enz,
                &[(false, "N, E, Z"), (true, "E, N, Z")],
            );
            dialog::text(
                ui,
                if system.enz {
                    "Koordinat titik yang diklik: E, N, Z (Z boleh kosong)."
                } else {
                    "Koordinat titik yang diklik: N, E, Z (Z boleh kosong)."
                },
            );
            let field = dialog::wide_field(ui, text, "9123456.78 456789.12 12.5");
            apply |= dialog::enter(ui);
            dialog::autofocus(ui, &field);
            dialog::error(ui, error);
            if let Some(fit) = &fit {
                let (n, e) = fit.apply(pt);
                let here = format!(
                    "Menurut acuan sekarang: N {}  E {}",
                    format_number(n, 3),
                    format_number(e, 3)
                );
                dialog::text(ui, &here);
                if refs.len() > 2 {
                    let rms = format!("Selisih rata-rata {} m", format_number(fit.rms, 3));
                    dialog::text(ui, &rms);
                }
            }
            if !summary.is_empty() {
                let list: Vec<String> = summary
                    .iter()
                    .map(|(p, n)| format!("hal. {} ({n} titik)", p + 1))
                    .collect();
                dialog::text(ui, &format!("Acuan di dokumen: {}", list.join(", ")));
            }
            if !refs.is_empty()
                && dialog::row_button(ui, "Hapus semua acuan halaman ini", true).clicked()
            {
                clear = true;
            }
            for r in &refs {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "N {}  E {}",
                        format_number(r.n, 3),
                        format_number(r.e, 3)
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if dialog::row_button(ui, "Buang", true).clicked() {
                            removed = Some(r.id);
                        }
                    });
                });
            }
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Tambah").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if let Some(project) = &mut self.project {
            project.takeoff.set_coord_system(&system);
            if let Some(id) = removed {
                project.takeoff.remove_coord_ref(page, id);
            }
            if clear {
                project.takeoff.clear_coord_refs(page);
            }
        }
        if cancel || response.should_close() {
            return false;
        }
        if apply {
            match coords::parse_nez(text) {
                Ok((first, second, z)) => {
                    let (n, e) = if system.enz {
                        (second, first)
                    } else {
                        (first, second)
                    };
                    let warnings = coords::utm_warnings(&system, n, e);
                    if let Some(note) = warnings.first() {
                        self.toast(format!("Periksa koordinat: {note}"), false);
                    }
                    if let Some(project) = &mut self.project {
                        project.takeoff.add_coord_ref(page, pt, n, e, z);
                    }
                    return false;
                }
                Err(message) => *error = message,
            }
        }
        true
    }

    pub(crate) fn export_points(&self, path: &Path) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let text = coords::points_csv(&project.takeoff)?;
        std::fs::write(path, text)
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka di Excel): {e}"))
    }

    pub(crate) fn ask_export_points(&mut self) {
        if let Some(path) = self.save_picker("titik", "csv") {
            let message = match self.export_points(&path) {
                Ok(()) => "Titik disimpan".to_owned(),
                Err(error) => error,
            };
            self.toast(message, false);
        }
    }

    pub(crate) fn export_csv(&self, path: &Path) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        std::fs::write(path, takeoff_list::csv(&project.takeoff))
            .map_err(|e| format!("Tidak bisa menulis (mungkin sedang terbuka di Excel): {e}"))
    }

    pub(crate) fn ask_export_csv(&mut self) {
        let empty = self
            .project
            .as_ref()
            .is_none_or(|p| p.takeoff.data.items.is_empty());
        if empty {
            self.toast("Belum ada item takeoff".into(), false);
            return;
        }
        let Some(path) = self.save_picker("takeoff", "csv") else {
            return;
        };
        match self.export_csv(&path) {
            Ok(()) => self.toast_file("CSV disimpan".into(), &path),
            Err(error) => self.toast(error, false),
        }
    }

    pub(crate) fn takeoff_tool_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.takeoff_state.form.take() else {
            return;
        };
        let open = match &mut form {
            Form::Measure(detail) => self.measure_form(ctx, detail),
            Form::Region {
                page,
                pts,
                name,
                ratio,
                error,
            } => self.region_form(ctx, *page, *pts, name, ratio, error),
            Form::Triangle(sides) => takeoff_more::triangle_form(ctx, sides),
            Form::Components { id, text, error } => self.components_form(ctx, *id, text, error),
            Form::Library => self.library_form(ctx),
            Form::Group { id, name } => self.group_form(ctx, *id, name),
            Form::Options => self.options_form(ctx),
            Form::CopyPages { pages, error } => self.copy_form(ctx, pages, error),
            Form::Verify {
                page,
                measured,
                actual,
                error,
            } => {
                let open = verify_form(ctx, *measured, actual, error);
                let good = parse_length(actual)
                    .is_ok_and(|real| scale_difference(*measured, real).abs() <= SCALE_TOLERANCE);
                // Dicatat saat dialog ditutup dengan selisih yang masih dianggap benar.
                if !open
                    && good
                    && let Some(project) = &mut self.project
                {
                    project.takeoff.mark_verified(*page);
                }
                open
            }
            Form::Coordinate {
                page,
                pt,
                text,
                zone,
                error,
            } => self.coordinate_form(ctx, *page, *pt, text, zone, error),
        };
        if open {
            self.takeoff_state.form = Some(form);
        }
    }

    /// `false` bila dialog selesai.
    fn group_form(&mut self, ctx: &egui::Context, id: Option<u64>, name: &mut String) -> bool {
        let (mut apply, mut cancel, mut remove) = (false, false, false);
        let title = if id.is_some() {
            "Ubah kelompok"
        } else {
            "Kelompok baru"
        };
        let response = dialog::show(ctx, "kelompok", Size::Small, title, |ui| {
            let field = dialog::wide_field(ui, name, "mis. Pondasi");
            apply |= dialog::enter(ui);
            dialog::autofocus(ui, &field);
            dialog::footer(
                ui,
                |ui| {
                    if id.is_some() {
                        let button = dialog::button(ui, Button::Danger, "Hapus kelompok");
                        remove = button.on_hover_text("Item di dalamnya tetap ada").clicked();
                    }
                },
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Simpan").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            return false;
        }
        let Some(project) = &mut self.project else {
            return false;
        };
        if remove {
            if let Some(id) = id {
                project.takeoff.remove_group(id);
                self.toast("Kelompok dihapus".into(), true);
            }
            return false;
        }
        if apply {
            match id {
                Some(id) => project.takeoff.rename_group(id, name),
                None => {
                    project.takeoff.add_group(name);
                }
            }
            return false;
        }
        true
    }

    fn options_form(&mut self, ctx: &egui::Context) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let mut dims = project.takeoff.dimensions_shown();
        let mut deducts = project.takeoff.deduct_shown();
        let settings = &self.ribbon.settings;
        let mut crosshair = settings.crosshair;
        let mut format = settings.number_format();
        let before = (dims, deducts, crosshair, format);
        let mut labels = project.takeoff.labels_shown();
        let size_before = settings.label_percent();
        let mut size = size_before;
        let labels_before = labels;
        let regions = project.takeoff.regions();
        let mut removed = None;
        let mut done = false;
        let response = dialog::show(
            ctx,
            "tampilan-takeoff",
            Size::Medium,
            "Tampilan takeoff",
            |ui| {
                dialog::check(ui, &mut dims, "Tampilkan dimensi");
                dialog::check(ui, &mut deducts, "Tampilkan deduct");
                dialog::check(ui, &mut crosshair, "Garis silang penuh saat mengukur");
                dialog::check(ui, &mut labels, "Tampilkan angka di gambar");
                dialog::text(ui, "Ukuran angka");
                let sizes = [
                    (0, "Otomatis"),
                    (80, "Kecil"),
                    (100, "Biasa"),
                    (130, "Besar"),
                    (170, "Sangat besar"),
                ];
                dialog::choices(ui, &mut size, &sizes);
                for (id, page, _, name, _) in &regions {
                    ui.horizontal(|ui| {
                        if dialog::row_button(ui, "Buang", true).clicked() {
                            removed = Some(*id);
                        }
                        ui.label(format!("Region {name} · halaman {}", page + 1));
                    });
                }
                dialog::text(ui, "Satuan");
                dialog::choices(
                    ui,
                    &mut format.imperial,
                    &[(false, "Metrik"), (true, "Imperial")],
                );
                dialog::text(ui, "Desimal");
                let digits = [(0, "0"), (1, "1"), (2, "2"), (3, "3"), (4, "4")];
                dialog::choices(ui, &mut format.decimals, &digits);
                dialog::text(ui, "Pembulatan");
                let ways = [(0, "Terdekat"), (1, "Ke atas"), (-1, "Ke bawah")];
                dialog::choices(ui, &mut format.rounding, &ways);
                dialog::footer(
                    ui,
                    |_| {},
                    |ui| done = dialog::button(ui, Button::Primary, "Selesai").clicked(),
                );
            },
        );
        if labels != labels_before
            && let Some(project) = &mut self.project
        {
            project.takeoff.show_labels(labels);
        }
        if let Some(id) = removed
            && let Some(project) = &mut self.project
        {
            project.takeoff.remove_region(id);
        }
        if size != size_before {
            self.ribbon.set_label_percent(size);
        }
        if (dims, deducts, crosshair, format) != before {
            if let Some(project) = &mut self.project {
                project.takeoff.show_dimensions(dims);
                project.takeoff.show_deduct(deducts);
            }
            self.ribbon.set_takeoff_view(crosshair, format);
        }
        !(done || response.should_close())
    }

    fn copy_form(&mut self, ctx: &egui::Context, pages: &mut String, error: &mut String) -> bool {
        let from = self.page_at(self.center.1);
        let count = self.sizes.len();
        let (mut apply, mut cancel) = (false, false);
        let response = dialog::show(ctx, "salin-ukuran", Size::Small, "Salin ke halaman", |ui| {
            let body = format!(
                "Semua ukuran halaman {} disalin ke halaman berikut (dokumen punya {count}).",
                from + 1
            );
            dialog::text(ui, &body);
            let field = dialog::wide_field(ui, pages, "mis. 2-4, 7");
            apply |= dialog::enter(ui);
            dialog::autofocus(ui, &field);
            dialog::error(ui, error);
            dialog::footer(
                ui,
                |_| {},
                |ui| {
                    apply |= dialog::button(ui, Button::Primary, "Salin").clicked();
                    cancel = dialog::button(ui, Button::Text, "Batal").clicked();
                },
            );
        });
        if cancel || response.should_close() {
            return false;
        }
        if apply {
            match self.copy_measures(from, pages) {
                Ok(copied) => {
                    self.toast(format!("{copied} ukuran disalin"), true);
                    return false;
                }
                Err(message) => *error = message,
            }
        }
        true
    }
}

fn verify_form(
    ctx: &egui::Context,
    measured: f64,
    actual: &mut String,
    error: &mut String,
) -> bool {
    let (mut check, mut close) = (false, false);
    let response = dialog::show(ctx, "verifikasi", Size::Small, "Verifikasi skala", |ui| {
        let body = format!(
            "Menurut skala halaman, garis itu {}.",
            format_quantity(measured, Unit::Metre)
        );
        dialog::text(ui, &body);
        let field = dialog::wide_field(ui, actual, "Panjang sebenarnya, mis. 6 m");
        check |= dialog::enter(ui);
        dialog::autofocus(ui, &field);
        dialog::error(ui, error);
        if let Ok(real) = parse_length(actual) {
            let difference = scale_difference(measured, real);
            let sign = if difference > 0.0 { "+" } else { "" };
            let text = format!("Selisih {sign}{}%", format_number(difference, 1));
            if difference.abs() > SCALE_TOLERANCE {
                dialog::warning(ui, &format!("{text}. Periksa skala halaman ini."));
            } else {
                dialog::text(ui, &format!("{text}. Skala sesuai."));
            }
        }
        dialog::footer(
            ui,
            |_| {},
            |ui| close = dialog::button(ui, Button::Primary, "Tutup").clicked(),
        );
    });
    if check {
        *error = parse_length(actual).err().unwrap_or_default();
    }
    !(close || response.should_close())
}

/// Bawaan dua desimal, dibulatkan ke terdekat, metrik.
pub fn number_format(imperial: bool, decimals: Option<u32>, rounding: i8) -> NumberFormat {
    NumberFormat {
        imperial,
        decimals: decimals.unwrap_or(2).min(4),
        rounding: rounding.clamp(-1, 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_difference_and_format_defaults() {
        assert_eq!(scale_difference(11.0, 10.0), 10.0);
        assert_eq!(number_format(false, None, 0), NumberFormat::default());
        assert_eq!(number_format(false, Some(9), 5).decimals, 4);
    }
}
