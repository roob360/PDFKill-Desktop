//! Kemiringan: dua titik di gambar dan elevasinya. Layar: desain bab 21 "Kemiringan".

use eframe::egui;

use crate::dialog::{self, Size};
use crate::takeoff::{Point, format_number};
use crate::viewer::Viewer;

pub struct Slope {
    pub percent: f64,
    pub degrees: f64,
    /// Panjang sisi miring (m).
    pub slant: f64,
}

/// Kemiringan dari jarak datar `run` dan beda tinggi `rise` (m). Jarak datar 0 = tegak lurus.
pub fn slope(run: f64, rise: f64) -> Slope {
    Slope {
        percent: if run > 0.0 {
            rise.abs() / run * 100.0
        } else {
            f64::INFINITY
        },
        degrees: rise.abs().atan2(run).to_degrees(),
        slant: run.hypot(rise),
    }
}

pub struct SlopeForm {
    page: usize,
    a: Point,
    b: Point,
    /// Jarak datar dari gambar (m); `None` = skala belum diatur.
    run: Option<f64>,
    z1: String,
    z2: String,
}

fn number(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
}

impl Viewer {
    pub(crate) fn open_slope(&mut self, page: usize, a: Point, b: Point) {
        let Some(project) = &self.project else {
            return;
        };
        let run = project.takeoff.run_between(page, a, b);
        if run.is_none() {
            self.toast(
                "Atur skala halaman dulu (Kalibrasi atau Skala 1:n)".into(),
                false,
            );
            return;
        }
        self.open_app_form(crate::app_extra::AppForm::Slope(Box::new(SlopeForm {
            page,
            a,
            b,
            run,
            z1: "0,00".into(),
            z2: String::new(),
        })));
        self.set_tool(crate::measure::Tool::Select);
    }

    pub(crate) fn slope_form(&mut self, ctx: &egui::Context, form: &mut SlopeForm) -> bool {
        let (z1, z2) = (number(&form.z1), number(&form.z2));
        let result = form
            .run
            .zip(z1)
            .zip(z2)
            .map(|((run, a), b)| (slope(run, b - a), [a, b]));
        let (mut close, mut save) = (false, false);
        let response = dialog::show(ctx, "kemiringan", Size::Medium, "Kemiringan", |ui| {
            dialog::text(ui, "Klik dua titik di gambar, lalu isi elevasinya.");
            dialog::form_row(ui, "Elevasi titik 1 (m)", &mut form.z1);
            dialog::form_row(ui, "Elevasi titik 2 (m)", &mut form.z2);
            let mut run = form.run.map_or_else(
                || "tanpa skala".to_owned(),
                |r| format!("{} (dari gambar)", format_number(r, 2)),
            );
            ui.add_enabled_ui(false, |ui| {
                dialog::form_row(ui, "Jarak datar (m)", &mut run)
            });
            if let Some((s, _)) = &result {
                let percent = if s.percent.is_finite() {
                    format!("{}%", format_number(s.percent, 1))
                } else {
                    "tegak lurus".to_owned()
                };
                dialog::caption(
                    ui,
                    &format!("Kemiringan {percent} · {}°", format_number(s.degrees, 1)),
                );
                dialog::caption(
                    ui,
                    &format!("Panjang miring {} m", format_number(s.slant, 2)),
                );
            } else {
                dialog::caption(ui, "Isi kedua elevasi untuk melihat kemiringan.");
            }
            let (c, s) = dialog::actions(ui, "Tutup", ("Simpan di gambar", result.is_some()));
            close = c;
            save = s;
        });
        if save
            && let Some((_, z)) = result
            && let Some(project) = &mut self.project
        {
            project.takeoff.add_slope(form.page, form.a, form.b, z);
            project.takeoff.show_dimensions(true);
            self.toast("Kemiringan disimpan di gambar".into(), false);
            return false;
        }
        !(close || response.should_close())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_design_example() {
        let s = slope(8.20, 2.35);
        assert!((s.percent - 28.66).abs() < 0.01 && (s.degrees - 16.0).abs() < 0.05);
        assert!((s.slant - 8.53).abs() < 0.01);
        assert!(slope(0.0, 1.0).percent.is_infinite());
    }
}
