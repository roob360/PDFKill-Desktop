//! Daftar alat per mode (susunan awal `desain/README.md`) dan tindakan yang dijalankannya.
//! Tampilannya ada di `ribbon.rs`.
//! Alat tanpa `Action` belum diporting dan tampil redup.

use eframe::egui;

use crate::icons::Icon;
use crate::measure::Tool as Active;
use crate::pages::PageOp;
use crate::progress::MarkTool;
use crate::report::Report;
use crate::sidebar;
use crate::takeoff::DimKind;
use crate::theme::tokens;
use crate::viewer::{Mode, PanelTab, Viewer};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Select,
    Hand,
    Count,
    Linear,
    Area,
    Segment,
    Circle,
    Arc,
    Diameter,
    Angle,
    Dimension,
    Deduct,
    Calibrate,
    Mark(MarkTool),
    SheetSetup,
    Export,
    ExcelTakeoff,
    ExcelProgress,
    ExportPdf,
    CopyTable,
    ActiveStage,
    Radius,
    Ratio,
    Project,
    Fullscreen,
    Find,
    Page(PageOp),
}

pub struct Tool {
    pub icon: Icon,
    pub label: &'static str,
    pub action: Option<Action>,
}

pub struct Group {
    pub icon: Icon,
    pub label: &'static str,
    pub tools: &'static [Tool],
}

macro_rules! tools {
    ($($icon:ident $label:literal $(=> $action:ident $(($mark:ident))?)?,)*) => {
        &[$(Tool {
            icon: Icon::$icon,
            label: $label,
            action: tools!(@action $($action $($mark)?)?),
        },)*]
    };
    (@action) => { None };
    (@action $action:ident) => { Some(Action::$action) };
    (@action $action:ident $mark:ident) => { Some(Action::$action(MarkTool::$mark)) };
}

const VIEW: Group = Group {
    icon: Icon::Eye,
    label: "Tampilan",
    tools: tools![
        Text "Pilih teks",
        Speaker "Baca nyaring",
        RotateRight "Putar tampilan",
        Layers "Layer PDF",
        Fullscreen "Layar penuh" => Fullscreen,
        Extents "Mode fokus",
        ImageCopy "Salin atau simpan area",
        ZoomArea "Zoom area",
    ],
};

const READ: &[Group] = &[VIEW];

const EDIT: &[Group] = &[
    Group {
        icon: Icon::Duplicate,
        label: "Halaman",
        tools: tools![
            Merge "Gabung",
            Extract "Ekstrak",
            ImageSave "PDF ke gambar",
            Image "Gambar ke PDF",
            Blank "Halaman kosong",
            InsertPdf "Sisipkan dari PDF",
            Duplicate "Duplikat",
            CropPage "Potong jadi halaman",
            RotateRight "Putar",
            Delete "Hapus halaman",
            Crop "Pangkas",
            Deskew "Luruskan dan ratakan",
            Compare "Cermin kiri-kanan",
            Compare "Cermin atas-bawah",
        ],
    },
    Group {
        icon: Icon::InsertImage,
        label: "Sisipkan",
        tools: tools![
            Text "Teks",
            InsertImage "Gambar",
            Bookmark "Tautan",
            PageNumber "Nomor halaman",
            Header "Header dan footer",
            Watermark "Watermark",
        ],
    },
    Group {
        icon: Icon::Highlight,
        label: "Anotasi",
        tools: tools![
            Highlight "Sorot, garis, coret",
            Pen "Gambar dan catatan",
            Sign "Tanda tangan",
        ],
    },
    Group {
        icon: Icon::Lock,
        label: "Dokumen",
        tools: tools![
            Form "Isi formulir",
            Compress "Kompres",
            Lock "Kata sandi",
            Ocr "OCR",
            Verify "Tinjau OCR",
            Bookmark "Bookmark dari lembar",
        ],
    },
    VIEW,
];

const ENGINEERING: &[Group] = &[
    Group {
        icon: Icon::Scale,
        label: "Siapkan",
        tools: tools![
            SaveBox "Proyek .pkp" => Project,
            Scale "Kalibrasi skala" => Calibrate,
            Ratio "Skala 1:n" => Ratio,
            Search "Deteksi skala",
            Verify "Verifikasi skala",
            ZoomArea "Region berskala",
            Crosshair "Acuan dan koordinat",
            Csv "Ekspor titik CSV",
            OcrAll "Baca area semua lembar",
            Bookmark "Tautan rujukan lembar",
            Compare "Bandingkan revisi",
            Open "Ganti lembar revisi",
            Overlay "Overlay disiplin",
        ],
    },
    Group {
        icon: Icon::Ruler,
        label: "Ukur",
        tools: tools![
            Count "Hitung" => Count,
            Linear "Garis" => Linear,
            Area "Luas" => Area,
            Segment "Ruas" => Segment,
            Circle "Lingkaran" => Circle,
            Arc "Busur" => Arc,
            Diameter "Diameter" => Diameter,
            Angle "Sudut" => Angle,
            Dimension "Dimensi" => Dimension,
            Deduct "Deduct" => Deduct,
            Area "Segitiga 3 sisi",
            CutFill "Galian dan timbunan",
            Slope "Kemiringan",
            Eye "Tampil label dan dimensi",
            Duplicate "Salin ke halaman",
            Library "Pustaka item",
            CopyTable "Daftar pengukuran",
        ],
    },
    Group {
        icon: Icon::Pattern,
        label: "Otomatis",
        tools: tools![
            Search "Cari simbol",
            Grid "Deteksi grid",
            Tag "Baca tag",
            SplitTag "Pisah per tag",
            Pattern "Pola tag",
            TagDistance "Jarak tag",
            Vectorize "Vektorkan",
            RasterLayer "Lapisan vektor",
            Deskew "Luruskan",
            Perspective "Koreksi perspektif",
        ],
    },
    Group {
        icon: Icon::Calendar,
        label: "Progres",
        tools: tools![
            Gear "Atur lembar dan tahap" => SheetSetup,
            Count "Titik" => Mark(Point),
            Line "Garis penanda" => Mark(Line),
            Area "Area penanda" => Mark(Area),
            Arc "Garis lengkung" => Mark(Arc),
            Pen "Garis bebas" => Mark(Free),
            Rectangle "Persegi" => Mark(Rect),
            Circle "Lingkaran penanda" => Mark(Circle),
            Crosshair "Area otomatis",
            CalendarEdit "Beri atau hapus tanggal",
            SplitTag "Pecah jadi dua sisi",
            Eye "Legenda, warna, persen",
            CalendarFilter "Sampai tanggal",
            Excel "Rekap dan ekspor" => Export,
        ],
    },
    Group {
        icon: Icon::Pen,
        label: "Markup",
        tools: tools![
            Pen "Pena",
            Cloud "Awan revisi",
            Stamp "Stempel",
            Note "Catatan",
            Sign "Tanda tangan",
            EyeOff "Tampil atau sembunyi",
        ],
    },
    Group {
        icon: Icon::Report,
        label: "Laporan",
        tools: tools![
            Estimate "Estimating (RAB)",
            Excel "Ekspor Excel" => Export,
            Csv "Ekspor CSV",
            CopyTable "Salin tabel",
            Report "Laporan PDF",
            PdfMarkup "PDF dengan markup",
            Note "Ukuran jadi anotasi",
        ],
    },
    VIEW,
];

pub fn groups(mode: Mode) -> &'static [Group] {
    match mode {
        Mode::Read => READ,
        Mode::Edit => EDIT,
        Mode::Engineering => ENGINEERING,
    }
}

impl Viewer {
    /// Lebar kiri kanvas yang tertutup panel lembar; halaman dipusatkan di sisa ruangnya.
    pub(crate) fn left_inset(&self) -> f32 {
        if self.sidebar.shown {
            tokens::SPACE_3 + sidebar::WIDTH + tokens::SPACE_4
        } else {
            tokens::SPACE_4
        }
    }

    pub(crate) fn is_active(&self, action: Option<Action>) -> bool {
        let tool = self.drawing.tool;
        match action {
            Some(Action::Select) => tool == Active::Select,
            Some(Action::Hand) => tool == Active::Hand,
            Some(Action::Count) => tool == Active::Count,
            Some(Action::Linear) => tool == Active::Linear,
            Some(Action::Area) => tool == Active::Area,
            Some(Action::Segment) => tool == Active::Segment,
            Some(Action::Circle) => tool == Active::Circle,
            Some(Action::Arc) => tool == Active::Arc,
            Some(Action::Diameter) => tool == Active::Dimension(DimKind::Diameter),
            Some(Action::Angle) => tool == Active::Dimension(DimKind::Angle),
            Some(Action::Dimension) => tool == Active::Dimension(DimKind::Distance),
            Some(Action::Calibrate) => tool == Active::Calibrate,
            Some(Action::Mark(mark)) => tool == Active::Mark(mark),
            Some(Action::Radius) => tool == Active::Dimension(DimKind::Radius),
            Some(Action::Deduct) => self.drawing.deduct,
            _ => false,
        }
    }

    pub(crate) fn run(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::ExcelTakeoff => self.ask_export(Report::Takeoff),
            Action::ExcelProgress => self.ask_export(Report::Progress),
            Action::ExportPdf => self.ask_export_pdf(),
            Action::CopyTable => self.copy_takeoff_table(ctx),
            Action::ActiveStage => {
                self.show_tab(PanelTab::Progress);
                self.toggle_brush();
            }
            Action::Radius => self.set_tool(Active::Dimension(DimKind::Radius)),
            Action::Select => self.set_tool(Active::Select),
            Action::Hand => self.set_tool(Active::Hand),
            Action::Count => self.set_tool(Active::Count),
            Action::Linear => self.set_tool(Active::Linear),
            Action::Area => self.set_tool(Active::Area),
            Action::Segment => self.set_tool(Active::Segment),
            Action::Circle => self.set_tool(Active::Circle),
            Action::Arc => self.set_tool(Active::Arc),
            Action::Diameter => self.set_tool(Active::Dimension(DimKind::Diameter)),
            Action::Angle => self.set_tool(Active::Dimension(DimKind::Angle)),
            Action::Dimension => self.set_tool(Active::Dimension(DimKind::Distance)),
            Action::Calibrate => self.set_tool(Active::Calibrate),
            Action::Mark(mark) => self.set_tool(Active::Mark(mark)),
            // Mengikuti tab yang sedang dibuka.
            Action::Export => self.ask_export(match self.tab {
                PanelTab::Takeoff => Report::Takeoff,
                PanelTab::Progress => Report::Progress,
            }),
            Action::SheetSetup => {
                self.show_tab(PanelTab::Progress);
                self.right_panel = true;
                self.open_sheet_setup();
            }
            Action::Deduct => self.drawing.deduct = !self.drawing.deduct,
            Action::Find => self.open_find(),
            Action::Page(op) => self.open_page_tool(op),
            Action::Ratio => self.open_ratio(),
            Action::Project => {
                self.save(false);
            }
            Action::Fullscreen => {
                let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_counts_follow_design_lists() {
        let count = |mode: Mode| -> Vec<(&str, usize)> {
            groups(mode)
                .iter()
                .map(|g| (g.label, g.tools.len()))
                .collect()
        };
        assert_eq!(count(Mode::Read), [("Tampilan", 8)]);
        assert_eq!(
            count(Mode::Edit),
            [
                ("Halaman", 14),
                ("Sisipkan", 6),
                ("Anotasi", 3),
                ("Dokumen", 6),
                ("Tampilan", 8)
            ]
        );
        assert_eq!(
            count(Mode::Engineering),
            [
                ("Siapkan", 13),
                ("Ukur", 17),
                ("Otomatis", 10),
                ("Progres", 14),
                ("Markup", 6),
                ("Laporan", 7),
                ("Tampilan", 8),
            ]
        );
    }
}
