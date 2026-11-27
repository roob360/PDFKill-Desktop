//! Ukur tanpa jendela: `pdfkill --bench berkas.pdf folder-hasil`.
//! Mencetak satu baris per ukuran dan menyimpan PNG untuk dibandingkan.

use std::path::Path;
use std::time::Instant;

use hayro::RenderCache;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;

use crate::render::{Region, render_region};

/// Ukuran kanvas acuan.
const VIEW_W: f32 = 1600.0;
const VIEW_H: f32 = 900.0;

pub fn run(file: &Path, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;

    let start = Instant::now();
    let data = std::fs::read(file).map_err(|e| e.to_string())?;
    let pdf = Pdf::new(data).map_err(|e| format!("{e:?}"))?;
    let pages = pdf.pages();
    let count = pages.len();
    println!("buka_ms={} halaman={count}", start.elapsed().as_millis());
    if count == 0 {
        return Err("tidak ada halaman".into());
    }

    let cache = RenderCache::new();
    let settings = InterpreterSettings::default();
    let mut picks = vec![0, count / 2, count - 1];
    picks.dedup();

    for index in picks {
        let page = &pages[index];
        let (w, h) = page.render_dimensions();
        let fit = (VIEW_W / w).min(VIEW_H / h);
        // Pas halaman, lalu zoom 4x di tengah halaman.
        for (label, scale) in [("pas", fit), ("zoom4x", fit * 4.0)] {
            let (full_w, full_h) = (w * scale, h * scale);
            let width = full_w.min(VIEW_W);
            let height = full_h.min(VIEW_H);
            let region = Region {
                x: ((full_w - width) / 2.0) as u32,
                y: ((full_h - height) / 2.0) as u32,
                w: width as u16,
                h: height as u16,
            };
            let start = Instant::now();
            let result = render_region(page, &cache, &settings, scale, region);
            let ms = start.elapsed().as_millis();
            let name = format!("h{}-{label}", index + 1);
            match result {
                Ok(pixmap) => {
                    println!(
                        "{name} ms={ms} skala={scale:.4} x={} y={} w={} h={}",
                        region.x, region.y, region.w, region.h
                    );
                    let png = pixmap.into_png().map_err(|e| format!("{e:?}"))?;
                    std::fs::write(out.join(format!("{name}.png")), png)
                        .map_err(|e| e.to_string())?;
                }
                Err(error) => println!("{name} ms={ms} GALAT={error}"),
            }
        }
    }
    Ok(())
}
