//! Cetak langsung ke printer lewat GDI Windows (tanpa penampil PDF luar): halaman dirender oleh
//! hayro pada resolusi printer lalu dikirim sebagai bitmap. Mac menyusul.

use std::path::PathBuf;
use std::sync::Arc;

/// Nomor halaman (mulai 1) dari teks seperti `1-3, 5`; kosong atau "semua" berarti semua halaman.
pub fn parse_pages(text: &str, count: usize) -> Result<Vec<usize>, String> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("semua") {
        return Ok((0..count).collect());
    }
    let bad = || "Halaman harus berupa angka seperti 1-3, 5".to_owned();
    let mut out = Vec::new();
    for part in text.split(',') {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a.trim(), b.trim()),
            None => (part.trim(), part.trim()),
        };
        let (a, b): (usize, usize) = (a.parse().map_err(|_| bad())?, b.parse().map_err(|_| bad())?);
        if a == 0 || b < a || b > count {
            return Err(format!("Halaman di luar 1 sampai {count}"));
        }
        out.extend((a - 1)..b);
    }
    out.dedup();
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paper {
    Default,
    A4,
    A3,
}

pub struct Job {
    pub printer: String,
    pub pdf: Arc<Vec<u8>>,
    /// Indeks halaman mulai 0.
    pub pages: Vec<usize>,
    pub paper: Paper,
    /// Pas ke kertas; bila tidak, ukuran asli (100%).
    pub fit: bool,
    pub color: bool,
    pub copies: u16,
    /// Tulis ke berkas, bukan ke printer (printer "Print to PDF"); untuk pengujian.
    pub output: Option<PathBuf>,
}

#[cfg(windows)]
mod gdi {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Graphics::Printing::*;
    use windows_sys::Win32::Storage::Xps::*;

    use super::{Job, Paper};
    use crate::background::Progress;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        // SAFETY: Windows mengembalikan string berakhir nol.
        let len = (0..).take_while(|&i| unsafe { *ptr.add(i) } != 0).count();
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
    }

    /// Nama printer terpasang dan nama printer bawaan (bila ada).
    pub fn printers() -> (Vec<String>, Option<String>) {
        let (mut need, mut count) = (0u32, 0u32);
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        // SAFETY: panggilan pertama hanya menanyakan ukuran penyangga.
        unsafe { EnumPrintersW(flags, null(), 4, null_mut(), 0, &mut need, &mut count) };
        let mut names = Vec::new();
        if need > 0 {
            let mut buffer = vec![0u8; need as usize];
            // SAFETY: penyangga sebesar yang diminta Windows.
            let ok = unsafe {
                EnumPrintersW(
                    flags,
                    null(),
                    4,
                    buffer.as_mut_ptr(),
                    need,
                    &mut need,
                    &mut count,
                )
            };
            if ok != 0 {
                let infos = buffer.as_ptr().cast::<PRINTER_INFO_4W>();
                for i in 0..count as usize {
                    // SAFETY: `count` entri PRINTER_INFO_4W berurutan di penyangga.
                    let info = unsafe { std::ptr::read_unaligned(infos.add(i)) };
                    names.push(from_wide(info.pPrinterName));
                }
            }
        }
        let mut size = 0u32;
        // SAFETY: tanya ukuran, lalu isi.
        unsafe { GetDefaultPrinterW(null_mut(), &mut size) };
        let default = (size > 0).then(|| {
            let mut buf = vec![0u16; size as usize];
            let ok = unsafe { GetDefaultPrinterW(buf.as_mut_ptr(), &mut size) };
            (ok != 0).then(|| from_wide(buf.as_ptr()))
        });
        (names, default.flatten())
    }

    struct Context {
        hdc: HDC,
        devmode: Vec<u8>,
    }

    impl Context {
        fn mode(&mut self) -> *mut DEVMODEW {
            self.devmode.as_mut_ptr().cast()
        }
    }

    impl Drop for Context {
        fn drop(&mut self) {
            // SAFETY: hdc dibuat oleh CreateDCW dan hanya dilepas di sini.
            unsafe { DeleteDC(self.hdc) };
        }
    }

    fn open(job: &Job) -> Result<Context, String> {
        let name = wide(&job.printer);
        let mut handle = PRINTER_HANDLE { Value: null_mut() };
        // SAFETY: nama berakhir nol; handle dilepas di bawah.
        if unsafe { OpenPrinterW(name.as_ptr().cast_mut(), &mut handle, null()) } == 0 {
            return Err(format!("Printer {} tidak bisa dibuka", job.printer));
        }
        let size = unsafe {
            DocumentPropertiesW(
                null_mut(),
                handle,
                name.as_ptr().cast_mut(),
                null_mut(),
                null(),
                0,
            )
        };
        let result = if size <= 0 {
            Err("Pengaturan printer tidak terbaca".to_owned())
        } else {
            let mut devmode = vec![0u8; size as usize];
            let ok = unsafe {
                DocumentPropertiesW(
                    null_mut(),
                    handle,
                    name.as_ptr().cast_mut(),
                    devmode.as_mut_ptr().cast(),
                    null(),
                    DM_OUT_BUFFER,
                )
            };
            if ok < 0 {
                Err("Pengaturan printer tidak terbaca".to_owned())
            } else {
                Ok(devmode)
            }
        };
        unsafe { ClosePrinter(handle) };
        let mut context = Context {
            hdc: null_mut(),
            devmode: result?,
        };
        apply(&mut context, job, false);
        // SAFETY: devmode valid dan hidup selama panggilan.
        let hdc = unsafe { CreateDCW(null(), name.as_ptr(), null(), context.mode()) };
        if hdc.is_null() {
            return Err("Printer tidak bisa dipakai (sedang offline?)".into());
        }
        context.hdc = hdc;
        Ok(context)
    }

    /// Isi kertas, salinan, warna, dan arah kertas pada DEVMODE.
    fn apply(context: &mut Context, job: &Job, landscape: bool) {
        // SAFETY: devmode berisi DEVMODEW lengkap dari DocumentPropertiesW.
        let mode = unsafe { &mut *context.mode() };
        mode.dmFields |= DM_COPIES | DM_COLOR | DM_ORIENTATION;
        mode.Anonymous1.Anonymous1.dmCopies = i16::try_from(job.copies.max(1)).unwrap_or(1);
        mode.dmColor = if job.color {
            DMCOLOR_COLOR
        } else {
            DMCOLOR_MONOCHROME
        };
        mode.Anonymous1.Anonymous1.dmOrientation = if landscape {
            DMORIENT_LANDSCAPE
        } else {
            DMORIENT_PORTRAIT
        } as i16;
        let paper = match job.paper {
            Paper::A4 => Some(DMPAPER_A4),
            Paper::A3 => Some(DMPAPER_A3),
            Paper::Default => None,
        };
        if let Some(paper) = paper {
            mode.dmFields |= DM_PAPERSIZE;
            mode.Anonymous1.Anonymous1.dmPaperSize = paper as i16;
        }
    }

    pub fn print(job: &Job, progress: &Progress) -> Result<(), String> {
        let mut context = open(job)?;
        let title = wide("PDFKill");
        let output = job.output.as_ref().map(|p| wide(&p.to_string_lossy()));
        let doc = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: title.as_ptr(),
            lpszOutput: output.as_ref().map_or(null(), |o| o.as_ptr()),
            lpszDatatype: null(),
            fwType: 0,
        };
        // SAFETY: semua penunjuk hidup selama panggilan.
        if unsafe { StartDocW(context.hdc, &doc) } <= 0 {
            return Err("Printer menolak pekerjaan cetak".into());
        }
        for &page in &job.pages {
            if progress.cancelled() {
                unsafe { AbortDoc(context.hdc) };
                return Err("Dibatalkan".into());
            }
            if let Err(error) = print_page(&mut context, job, page) {
                unsafe { AbortDoc(context.hdc) };
                return Err(error);
            }
            progress.step();
        }
        unsafe { EndDoc(context.hdc) };
        Ok(())
    }

    fn print_page(context: &mut Context, job: &Job, page: usize) -> Result<(), String> {
        const MAX_DPI: f32 = 300.0;
        // Ukuran halaman menentukan arah kertas; ResetDC wajib di luar StartPage.
        let (pic, scale_px_per_pt, dest) = {
            let size = page_size(&job.pdf, page)?;
            apply(context, job, size.0 > size.1);
            unsafe { ResetDCW(context.hdc, context.mode()) };
            let caps = |i| unsafe { GetDeviceCaps(context.hdc, i) } as f32;
            let (area_w, area_h) = (caps(HORZRES as i32), caps(VERTRES as i32));
            let dpi = caps(LOGPIXELSX as i32).max(1.0);
            let fit = (area_w / size.0).min(area_h / size.1);
            let scale = if job.fit { fit } else { dpi / 72.0 };
            let render_scale = scale.min(MAX_DPI / 72.0);
            let (pic, _) =
                crate::render::page_to_pic_with(job.pdf.clone(), page, |_, _| render_scale)?;
            let (dw, dh) = ((size.0 * scale) as i32, (size.1 * scale) as i32);
            let (x, y) = (
                ((area_w as i32 - dw) / 2).max(0),
                ((area_h as i32 - dh) / 2).max(0),
            );
            (
                pic,
                render_scale,
                (x, y, dw.min(area_w as i32), dh.min(area_h as i32)),
            )
        };
        let _ = scale_px_per_pt;
        let (w, h) = (pic.w as i32, pic.h as i32);
        // DIB 24 bit: BGR, baris dibulatkan ke 4 byte, dari atas ke bawah (tinggi negatif).
        let stride = (pic.w * 3).div_ceil(4) * 4;
        let mut bits = vec![0u8; stride * pic.h];
        for (row, src) in pic.data.chunks_exact(pic.w * 3).enumerate() {
            for (x, p) in src.as_chunks::<3>().0.iter().enumerate() {
                let (r, g, b) = (p[0], p[1], p[2]);
                let (r, g, b) = if job.color {
                    (r, g, b)
                } else {
                    let l =
                        ((u16::from(r) * 30 + u16::from(g) * 59 + u16::from(b) * 11) / 100) as u8;
                    (l, l, l)
                };
                let at = row * stride + x * 3;
                bits[at..at + 3].copy_from_slice(&[b, g, r]);
            }
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 24,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        // SAFETY: `bits` dan `info` hidup selama panggilan; ukuran sesuai header.
        unsafe {
            if StartPage(context.hdc) <= 0 {
                return Err("Printer menolak halaman".into());
            }
            SetStretchBltMode(context.hdc, HALFTONE);
            StretchDIBits(
                context.hdc,
                dest.0,
                dest.1,
                dest.2,
                dest.3,
                0,
                0,
                w,
                h,
                bits.as_ptr().cast::<c_void>(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            EndPage(context.hdc);
        }
        Ok(())
    }

    fn page_size(pdf: &std::sync::Arc<Vec<u8>>, index: usize) -> Result<(f32, f32), String> {
        use hayro::hayro_syntax::Pdf;
        let doc = Pdf::new(pdf.clone()).map_err(|e| format!("{e:?}"))?;
        let pages = doc.pages();
        let page = pages.get(index).ok_or("Halaman tidak ada")?;
        Ok(page.render_dimensions())
    }
}

#[cfg(windows)]
#[allow(unused_imports)]
pub use gdi::printers;

/// Printer terpasang dan bawaan; kosong di sistem tanpa dukungan cetak langsung.
#[cfg(not(windows))]
pub fn printers() -> (Vec<String>, Option<String>) {
    (Vec::new(), None)
}

/// Cetak `job`; `progress.step()` dipanggil sesudah tiap halaman.
pub fn print(job: &Job, progress: &crate::background::Progress) -> Result<(), String> {
    #[cfg(windows)]
    {
        if job.pages.is_empty() {
            return Err("Tidak ada halaman untuk dicetak".into());
        }
        gdi::print(job, progress)
    }
    #[cfg(not(windows))]
    {
        let _ = (job, progress);
        Err("Cetak langsung baru tersedia di Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ranges() {
        assert_eq!(parse_pages("", 4).unwrap(), [0, 1, 2, 3]);
        assert_eq!(parse_pages("1-2, 4", 4).unwrap(), [0, 1, 3]);
        assert!(parse_pages("5", 4).is_err());
        assert!(parse_pages("3-1", 4).is_err());
        assert!(parse_pages("a", 4).is_err());
    }

    /// Cetak nyata ke "Microsoft Print to PDF" dengan keluaran berkas: `PDFKILL_PRINT_PDF`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn prints_to_pdf_printer() {
        let path = std::env::var("PDFKILL_PRINT_PDF").expect("set PDFKILL_PRINT_PDF");
        let out = std::env::temp_dir().join("pdfkill-cetak-uji.pdf");
        let _ = std::fs::remove_file(&out);
        let job = Job {
            printer: "Microsoft Print to PDF".into(),
            pdf: Arc::new(std::fs::read(path).unwrap()),
            pages: vec![0],
            paper: Paper::A4,
            fit: true,
            color: true,
            copies: 1,
            output: Some(out.clone()),
        };
        print(&job, &crate::background::Progress::default()).unwrap();
        let size = std::fs::metadata(&out).unwrap().len();
        eprintln!("hasil cetak: {size} byte");
        assert!(size > 1000);
        let (pic, scale) =
            crate::render::page_to_pic(Arc::new(std::fs::read(&out).unwrap()), 0, 800).unwrap();
        let ink = pic.data.iter().filter(|v| **v < 200).count();
        eprintln!("hasil: {}x{} px, tinta {ink}, skala {scale}", pic.w, pic.h);
        assert!(ink > 1000, "halaman hasil cetak kosong");
    }
}
