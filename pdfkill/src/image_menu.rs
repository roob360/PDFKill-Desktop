//! Menu klik kanan untuk gambar raster di halaman PDF: salin, simpan, ganti.
//! Rancangan: desain/penempatan/PDFKill-Penempatan.figcraft (menu konteks gambar).

use eframe::egui;

use crate::canvas_menu::Row;
use crate::icons::Icon;
use crate::viewer::Viewer;
use crate::worker::{Grab, Request};

/// Baris menu; urutannya sama dengan nomor di `image_action`.
pub(crate) const IMAGE_ROWS: [Row<'static>; 8] = [
    Row::Item(Icon::ImageCopy, "Salin gambar", "", None),
    Row::Item(Icon::ImageSave, "Simpan gambar sebagai…", "", None),
    Row::Sep,
    Row::Item(Icon::Image, "Ganti dari clipboard", "", None),
    Row::Item(Icon::Open, "Ganti dari berkas…", "", None),
    Row::Sep,
    Row::Item(Icon::Image, "Ubah posisi dan ukuran", "", None),
    Row::Item(Icon::Delete, "Hapus gambar", "", None),
];

/// Isi tanpa memperbesar: gambar `size` dimuat di dalam `rect` dan diletakkan di tengahnya.
pub(crate) fn fit_in(rect: [f64; 4], size: (u32, u32)) -> [f64; 4] {
    let (rw, rh) = (rect[2] - rect[0], rect[3] - rect[1]);
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let k = (rw / w).min(rh / h);
    let (fw, fh) = (w * k, h * k);
    let x = rect[0] + (rw - fw) / 2.0;
    let y = rect[1] + (rh - fh) / 2.0;
    [x, y, x + fw, y + fh]
}

impl Viewer {
    /// Saat tombol kanan ditekan di kanvas, tanyakan gambar apa yang ada di titik itu
    /// agar jawabannya siap sebelum menu terbuka.
    pub(crate) fn probe_image(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        view: &crate::measure::Projection,
    ) {
        if !response.hovered()
            || !ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary))
        {
            return;
        }
        self.image_hit = None;
        if let Some(at) = ctx.input(|i| i.pointer.press_origin())
            && let Some((page, p)) = self.locate(view, at)
        {
            self.send(Request::Grab(page, [p[0], p[1], p[0], p[1]], Grab::ImageAt));
        }
    }

    /// Pilihan dari `IMAGE_ROWS` (indeks baris, pemisah ikut terhitung).
    pub(crate) fn image_action(&mut self, row: usize) {
        let Some((page, rect)) = self.image_hit else {
            return;
        };
        match row {
            0 => self.send(Request::Grab(page, rect, Grab::Image)),
            1 => self.send(Request::Grab(page, rect, Grab::Png)),
            3 => match clipboard_png() {
                Ok(png) => self.replace_image(page, rect, &png),
                Err(e) => self.toast(e, false),
            },
            4 => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Gambar", &["png", "jpg", "jpeg"])
                    .pick_file()
                {
                    match std::fs::read(&path) {
                        Ok(data) => self.replace_image(page, rect, &data),
                        Err(e) => self.toast(format!("Gambar: {e}"), false),
                    }
                }
            }
            6 => {
                self.placement = Some(crate::placement::Placement::moving(page, rect));
                self.send(Request::Grab(page, rect, Grab::Lift));
            }
            7 => match self
                .edited_image(page, rect, None)
                .and_then(|bytes| self.apply_in_view(bytes))
            {
                Ok(()) => self.toast("Gambar dihapus".into(), true),
                Err(e) => self.toast(e, false),
            },
            _ => {}
        }
    }

    pub(crate) fn edited_image(
        &self,
        page: usize,
        at: [f64; 4],
        to: Option<[f64; 4]>,
    ) -> Result<Vec<u8>, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        crate::doc_ops::edit_image(&project.pdf, page, at, to)
    }

    /// Letakkan `data` menutupi kotak gambar lama (muat di dalamnya); bisa diurungkan.
    fn replace_image(&mut self, page: usize, rect: [f64; 4], data: &[u8]) {
        let Some(project) = &self.project else {
            return;
        };
        let result = crate::doc_ops::image_size(data)
            .ok_or_else(|| "Gambar tidak terbaca (PNG atau JPEG)".to_owned())
            .and_then(|size| {
                // Yang lama dibuang agar tidak mengintip di tepi; yang tidak bisa dibuang
                // (bagian bentuk lain) cukup ditutupi.
                let base = self
                    .edited_image(page, rect, None)
                    .map_or_else(|_| project.pdf.clone(), std::sync::Arc::new);
                crate::doc_ops::add_image(&base, page, fit_in(rect, size), data)
            })
            .and_then(|bytes| self.apply_in_view(bytes));
        match result {
            Ok(()) => self.toast("Gambar diganti".into(), true),
            Err(e) => self.toast(e, false),
        }
    }
}

/// Gambar di clipboard sebagai PNG.
fn clipboard_png() -> Result<Vec<u8>, String> {
    let data = arboard::Clipboard::new()
        .and_then(|mut c| c.get_image())
        .map_err(|_| "Tidak ada gambar di clipboard".to_owned())?;
    let image = image::RgbaImage::from_raw(
        data.width as u32,
        data.height as u32,
        data.bytes.into_owned(),
    )
    .ok_or("Gambar clipboard tidak sah")?;
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_fits_inside_the_old_box_and_stays_centred() {
        // Kotak 200 x 100; gambar persegi 50 x 50 menjadi 100 x 100 di tengah.
        assert_eq!(
            fit_in([0.0, 0.0, 200.0, 100.0], (50, 50)),
            [50.0, 0.0, 150.0, 100.0]
        );
        // Gambar lebar 400 x 100 memenuhi lebar.
        assert_eq!(
            fit_in([0.0, 0.0, 200.0, 100.0], (400, 100)),
            [0.0, 25.0, 200.0, 75.0]
        );
    }
}
