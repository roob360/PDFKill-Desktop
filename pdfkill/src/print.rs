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
    A2,
    Letter,
    Legal,
}

impl Paper {
    pub const ALL: [(Paper, &'static str); 6] = [
        (Paper::Default, "Bawaan printer"),
        (Paper::A4, "A4"),
        (Paper::A3, "A3"),
        (Paper::A2, "A2"),
        (Paper::Letter, "Letter"),
        (Paper::Legal, "Legal"),
    ];
}

/// Cara warna dikirim ke printer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ColorMode {
    Color,
    /// Skala abu-abu (luminans).
    Gray,
    /// Hitam putih murni: yang lebih gelap dari ambang jadi hitam (gambar teknik).
    BlackWhite,
}

impl ColorMode {
    /// Ubah satu piksel RGB sesuai mode.
    pub fn apply(self, [r, g, b]: [u8; 3]) -> [u8; 3] {
        let luma = ((u16::from(r) * 30 + u16::from(g) * 59 + u16::from(b) * 11) / 100) as u8;
        match self {
            ColorMode::Color => [r, g, b],
            ColorMode::Gray => [luma; 3],
            ColorMode::BlackWhite => [if luma < 220 { 0 } else { 255 }; 3],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Orient {
    /// Mengikuti bentuk halaman.
    Auto,
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Duplex {
    Off,
    LongEdge,
    ShortEdge,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scale {
    Fit,
    Actual,
    /// Persen dari ukuran asli (10 sampai 400).
    Percent(u16),
}

pub struct Job {
    pub printer: String,
    pub pdf: Arc<Vec<u8>>,
    /// Indeks halaman mulai 0.
    pub pages: Vec<usize>,
    pub paper: Paper,
    pub orient: Orient,
    pub scale: Scale,
    pub color: ColorMode,
    /// Resolusi tertinggi pada render halaman (dpi).
    pub dpi: u16,
    pub duplex: Duplex,
    pub copies: u16,
    /// Salinan disusun per set (1,2,3, 1,2,3) bukan per halaman.
    pub collate: bool,
    /// Margin tambahan di dalam area cetak printer (mm).
    pub margin_mm: f32,
    /// Tengahkan halaman di kertas; bila tidak, rapat ke kiri atas.
    pub center: bool,
    /// Halaman per lembar kertas: 1, 2, atau 4.
    pub per_sheet: u8,
    /// Tulis ke berkas, bukan ke printer (printer "Print to PDF"); untuk pengujian.
    pub output: Option<PathBuf>,
}

impl Job {
    /// Susunan kotak (kolom, baris) untuk `per_sheet` pada lembar berarah tertentu.
    pub fn grid(per_sheet: u8, landscape: bool) -> (usize, usize) {
        match per_sheet {
            2 if landscape => (2, 1),
            2 => (1, 2),
            4 => (2, 2),
            _ => (1, 1),
        }
    }
}

#[cfg(windows)]
mod gdi {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Graphics::Printing::*;
    use windows_sys::Win32::Storage::Xps::*;

    use super::{ColorMode, Duplex, Job, Orient, Paper, Scale};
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

    /// Isi kertas, salinan, warna, arah, dan dua sisi pada DEVMODE.
    fn apply(context: &mut Context, job: &Job, landscape: bool) {
        // SAFETY: devmode berisi DEVMODEW lengkap dari DocumentPropertiesW.
        let mode = unsafe { &mut *context.mode() };
        mode.dmFields |= DM_COPIES | DM_COLOR | DM_ORIENTATION | DM_DUPLEX | DM_COLLATE;
        mode.Anonymous1.Anonymous1.dmCopies = i16::try_from(job.copies.max(1)).unwrap_or(1);
        mode.dmCollate = if job.collate {
            DMCOLLATE_TRUE
        } else {
            DMCOLLATE_FALSE
        };
        mode.dmColor = if job.color == ColorMode::Color {
            DMCOLOR_COLOR
        } else {
            DMCOLOR_MONOCHROME
        };
        mode.dmDuplex = match job.duplex {
            Duplex::Off => DMDUP_SIMPLEX,
            Duplex::LongEdge => DMDUP_VERTICAL,
            Duplex::ShortEdge => DMDUP_HORIZONTAL,
        };
        mode.Anonymous1.Anonymous1.dmOrientation = if landscape {
            DMORIENT_LANDSCAPE
        } else {
            DMORIENT_PORTRAIT
        } as i16;
        let paper = match job.paper {
            Paper::A4 => Some(DMPAPER_A4),
            Paper::A3 => Some(DMPAPER_A3),
            Paper::A2 => Some(DMPAPER_A2),
            Paper::Letter => Some(DMPAPER_LETTER),
            Paper::Legal => Some(DMPAPER_LEGAL),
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
        for group in job.pages.chunks(usize::from(job.per_sheet.clamp(1, 4))) {
            if progress.cancelled() {
                unsafe { AbortDoc(context.hdc) };
                return Err("Dibatalkan".into());
            }
            if let Err(error) = print_sheet(&mut context, job, group, progress) {
                unsafe { AbortDoc(context.hdc) };
                return Err(error);
            }
        }
        unsafe { EndDoc(context.hdc) };
        Ok(())
    }

    /// Satu lembar kertas berisi 1, 2, atau 4 halaman.
    fn print_sheet(
        context: &mut Context,
        job: &Job,
        group: &[usize],
        progress: &Progress,
    ) -> Result<(), String> {
        let first = page_size(&job.pdf, group[0])?;
        let landscape = match job.orient {
            Orient::Auto => first.0 > first.1,
            Orient::Portrait => false,
            Orient::Landscape => true,
        };
        // ResetDC wajib di luar StartPage.
        apply(context, job, landscape);
        unsafe { ResetDCW(context.hdc, context.mode()) };
        let caps = |i| unsafe { GetDeviceCaps(context.hdc, i) } as f32;
        let (area_w, area_h) = (caps(HORZRES as i32), caps(VERTRES as i32));
        let dpi = caps(LOGPIXELSX as i32).max(1.0);
        let margin = (job.margin_mm / 25.4 * dpi).max(0.0);
        let (inner_w, inner_h) = (
            (area_w - 2.0 * margin).max(1.0),
            (area_h - 2.0 * margin).max(1.0),
        );
        let (cols, rows) = Job::grid(job.per_sheet, landscape);
        let (cell_w, cell_h) = (inner_w / cols as f32, inner_h / rows as f32);
        // Semua halaman dirender dulu; StartPage baru dipanggil setelah semuanya siap.
        let mut placed = Vec::new();
        for (n, &page) in group.iter().enumerate() {
            let size = page_size(&job.pdf, page)?;
            let fit = (cell_w / size.0).min(cell_h / size.1);
            let scale = match job.scale {
                Scale::Fit => fit,
                Scale::Actual => dpi / 72.0,
                Scale::Percent(p) => dpi / 72.0 * f32::from(p) / 100.0,
            };
            // Sisi terpanjang dibatasi 9000 px agar memori tidak jebol pada kertas besar.
            let render_scale = scale
                .min(f32::from(job.dpi) / 72.0)
                .min(9000.0 / size.0.max(size.1));
            let (pic, _) =
                crate::render::page_to_pic_with(job.pdf.clone(), page, |_, _| render_scale)?;
            let (dw, dh) = (size.0 * scale, size.1 * scale);
            let (col, row) = (n % cols, n / cols);
            let (cx, cy) = (margin + col as f32 * cell_w, margin + row as f32 * cell_h);
            let (x, y) = if job.center {
                (
                    cx + (cell_w - dw).max(0.0) / 2.0,
                    cy + (cell_h - dh).max(0.0) / 2.0,
                )
            } else {
                (cx, cy)
            };
            let cell = (
                cx as i32,
                cy as i32,
                (cx + cell_w) as i32,
                (cy + cell_h) as i32,
            );
            placed.push((pic, (x as i32, y as i32, dw as i32, dh as i32), cell));
        }
        unsafe {
            if StartPage(context.hdc) <= 0 {
                return Err("Printer menolak halaman".into());
            }
            SetStretchBltMode(context.hdc, HALFTONE);
        }
        for (pic, dest, cell) in &placed {
            draw_pic(context, job.color, pic, *dest, *cell);
            progress.step();
        }
        unsafe { EndPage(context.hdc) };
        Ok(())
    }

    /// Gambar `pic` ke `dest` (x, y, lebar, tinggi), dipotong pada `cell`.
    fn draw_pic(
        context: &mut Context,
        color: ColorMode,
        pic: &crate::ocr::Pic,
        dest: (i32, i32, i32, i32),
        cell: (i32, i32, i32, i32),
    ) {
        let (w, h) = (pic.w as i32, pic.h as i32);
        // DIB 24 bit: BGR, baris dibulatkan ke 4 byte, dari atas ke bawah (tinggi negatif).
        let stride = (pic.w * 3).div_ceil(4) * 4;
        let mut bits = vec![0u8; stride * pic.h];
        for (row, src) in pic.data.chunks_exact(pic.w * 3).enumerate() {
            for (x, p) in src.as_chunks::<3>().0.iter().enumerate() {
                let [r, g, b] = color.apply([p[0], p[1], p[2]]);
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
            SaveDC(context.hdc);
            IntersectClipRect(context.hdc, cell.0, cell.1, cell.2, cell.3);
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
            RestoreDC(context.hdc, -1);
        }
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
    fn color_modes_and_grid() {
        assert_eq!(ColorMode::Gray.apply([255, 0, 0]), [76; 3]);
        assert_eq!(ColorMode::BlackWhite.apply([200, 200, 200]), [0; 3]);
        assert_eq!(ColorMode::BlackWhite.apply([250, 250, 250]), [255; 3]);
        assert_eq!(ColorMode::Color.apply([1, 2, 3]), [1, 2, 3]);
        assert_eq!(Job::grid(2, true), (2, 1));
        assert_eq!(Job::grid(2, false), (1, 2));
        assert_eq!(Job::grid(4, false), (2, 2));
        assert_eq!(Job::grid(1, true), (1, 1));
    }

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
            orient: Orient::Auto,
            scale: Scale::Fit,
            color: ColorMode::Color,
            dpi: 300,
            duplex: Duplex::Off,
            copies: 1,
            collate: false,
            margin_mm: 0.0,
            center: true,
            per_sheet: 1,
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

    /// Dua halaman per lembar, hitam putih, dua sisi, margin: `PDFKILL_PRINT_PDF` (minimal 2 halaman).
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn prints_two_up_black_white() {
        let path = std::env::var("PDFKILL_PRINT_PDF").expect("set PDFKILL_PRINT_PDF");
        let out = std::env::temp_dir().join("pdfkill-cetak-2up.pdf");
        let _ = std::fs::remove_file(&out);
        let job = Job {
            printer: "Microsoft Print to PDF".into(),
            pdf: Arc::new(std::fs::read(path).unwrap()),
            pages: vec![0, 1],
            paper: Paper::A3,
            orient: Orient::Landscape,
            scale: Scale::Percent(80),
            color: ColorMode::BlackWhite,
            dpi: 150,
            duplex: Duplex::LongEdge,
            copies: 1,
            collate: true,
            margin_mm: 10.0,
            center: true,
            per_sheet: 2,
            output: Some(out.clone()),
        };
        print(&job, &crate::background::Progress::default()).unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 1000);
    }
}
