//! Render sebagian halaman PDF dengan `hayro`.

use std::panic::{AssertUnwindSafe, catch_unwind};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};

/// Persegi dalam piksel pada halaman yang sudah diperbesar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u16,
    pub h: u16,
}

/// Render `region` dari halaman pada skala `scale` (piksel per satuan PDF).
/// Panic di dalam pustaka dikembalikan sebagai galat agar aplikasi tidak ikut mati.
pub fn render_region<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    settings: &InterpreterSettings,
    scale: f32,
    region: Region,
) -> Result<Pixmap, String> {
    catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = RenderContext::new(region.w, region.h);
        let transform = Affine::translate((-(region.x as f64), -(region.y as f64)))
            * Affine::scale(scale as f64)
            * page.initial_transform(true).to_kurbo();
        render_into(
            page,
            cache,
            settings,
            &RenderSettings::default(),
            &mut ctx,
            transform,
        );
        ctx.flush();

        let mut pixmap = Pixmap::new(region.w, region.h);
        ctx.render_with(
            &mut pixmap,
            &mut Resources::default(),
            RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        pixmap
    }))
    .map_err(|panic| {
        panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic saat render".into())
    })
}

/// Render satu halaman utuh ke gambar RGB; sisi terpanjang `max_side` piksel (untuk OCR).
/// Hasilnya gambar dan skalanya (piksel per satuan PDF).
pub fn page_to_pic(
    data: std::sync::Arc<Vec<u8>>,
    index: usize,
    max_side: u32,
) -> Result<(crate::ocr::Pic, f32), String> {
    page_to_pic_with(data, index, |w, h| max_side as f32 / w.max(h))
}

/// Seperti `page_to_pic`, skala (piksel per satuan PDF) dihitung dari ukuran halaman.
pub fn page_to_pic_with(
    data: std::sync::Arc<Vec<u8>>,
    index: usize,
    scale_for: impl FnOnce(f32, f32) -> f32,
) -> Result<(crate::ocr::Pic, f32), String> {
    use hayro::hayro_syntax::Pdf;
    let pdf = Pdf::new(data).map_err(|e| format!("{e:?}"))?;
    let pages = pdf.pages();
    let page = pages.get(index).ok_or("halaman tidak ada")?;
    let (w, h) = page.render_dimensions();
    let scale = scale_for(w, h);
    let (pw, ph) = ((w * scale).round() as u16, (h * scale).round() as u16);
    let region = Region {
        x: 0,
        y: 0,
        w: pw,
        h: ph,
    };
    let pixmap = render_region(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        scale,
        region,
    )?;
    let pic = crate::ocr::Pic::from_rgba(pixmap.data_as_u8_slice(), pw as usize, ph as usize);
    Ok((pic, scale))
}
