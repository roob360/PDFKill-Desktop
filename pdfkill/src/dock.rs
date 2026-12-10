//! Daftar alat per mode (susunan awal `desain/README.md`) dan tindakan yang dijalankannya.
//! Tampilannya ada di `ribbon.rs`.
//! Alat tanpa `Action` belum diporting dan tampil redup.

use eframe::egui;

use crate::app_extra::DragTool;
use crate::doc_tools::Insert;
use crate::icons::Icon;
use crate::mapping::Form;
use crate::markup_view::MarkupTool;
use crate::measure::Tool as Active;
use crate::pages::PageOp;
use crate::progress::MarkTool;
use crate::report::Report;
use crate::report_tools::Output;
use crate::revision::Overlay;
use crate::sidebar;
use crate::takeoff::DimKind;
use crate::text_edit_view::TextTool;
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
    Verify,
    ExportCsv,
    TakeoffOptions,
    CopyPages,
    PageBlank,
    PageInsert,
    PageCrop,
    PageLevel,
    ProgressTable,
    Sign,
    Slope,
    Earthwork,
    SplitByTag,
    DetectScale,
    Vectorize,
    RasterLayer,
    ZoneRead,
    XrefLinks,
    PageBookmarks,
    PageSlice,
    PageMirrorX,
    PageMirrorY,
    PageNumber,
    PageHeader,
    PageWatermark,
    SelectMarks,
    SelectPending,
    FromCount,
    SplitSides,
    MarkSize,
    Library,
    Triangle,
    Region,
    TakeoffLegend,
    Components,
    Rab,
    ReportPdf,
    MarkupPdf,
    Annotations,
    Naming,
    MapSelect,
    MapPoint,
    MapLine,
    MapArea,
    MapParams,
    PickText,
    Highlight,
    Underline,
    Strike,
    CopyArea,
    SaveArea,
    ZoomArea,
    FocusMode,
    MarkPen,
    MarkCloud,
    MarkShape(crate::markup::ShapeKind),
    MarkStamp,
    MarkCheck,
    Comments,
    EditText,
    DeleteText,
    FindReplace,
    FormatText,
    SwapImage,
    RemoveImage,
    MarkNote,
    MarkShown,
    MarkColor,
    ImagesOut,
    ImagesIn,
    InsertText,
    InsertImage,
    InsertLink,
    FillForm,
    Compress,
    Flatten,
    Ocr,
    Grid,
    Tags,
    FindSymbol,
    Rectify,
    Deskew,
    Room,
    RoomMark,
    Layers,
    TurnView,
    Print,
    TagPattern,
    TagDistance,
    Protect,
    Coordinate,
    ExportPoints,
    Compare,
    ReplaceSheet,
    Discipline,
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
        Text "Pilih teks" => PickText,
        RotateRight "Putar tampilan" => TurnView,
        Layers "Layer PDF" => Layers,
        Fullscreen "Layar penuh" => Fullscreen,
        Extents "Mode fokus" => FocusMode,
        ImageCopy "Salin atau simpan area" => CopyArea,
        ImageSave "PDF ke gambar" => ImagesOut,
        ZoomArea "Zoom area" => ZoomArea,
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
            ImageSave "PDF ke gambar" => ImagesOut,
            Image "Gambar ke PDF" => ImagesIn,
            Blank "Halaman kosong" => PageBlank,
            InsertPdf "Sisipkan dari PDF" => PageInsert,
            Duplicate "Duplikat",
            CropPage "Potong jadi halaman" => PageSlice,
            RotateRight "Putar",
            Delete "Hapus halaman",
            Crop "Pangkas" => PageCrop,
            Deskew "Luruskan dan ratakan" => PageLevel,
            Compare "Cermin kiri-kanan" => PageMirrorX,
            Compare "Cermin atas-bawah" => PageMirrorY,
        ],
    },
    Group {
        icon: Icon::InsertImage,
        label: "Sisipkan",
        tools: tools![
            Text "Teks" => InsertText,
            InsertImage "Gambar" => InsertImage,
            Bookmark "Tautan" => InsertLink,
            PageNumber "Nomor halaman" => PageNumber,
            Header "Header dan footer" => PageHeader,
            Watermark "Watermark" => PageWatermark,
        ],
    },
    Group {
        icon: Icon::Highlight,
        label: "Anotasi",
        tools: tools![
            Highlight "Sorot, garis, coret",
            Pen "Gambar dan catatan",
            Sign "Tanda tangan" => Sign,
        ],
    },
    Group {
        icon: Icon::Lock,
        label: "Dokumen",
        tools: tools![
            Form "Isi formulir" => FillForm,
            Compress "Kompres" => Compress,
            Layers "Ratakan anotasi" => Flatten,
            Lock "Kata sandi" => Protect,
            Ocr "OCR" => Ocr,
            Verify "Tinjau OCR",
            Bookmark "Bookmark dari lembar" => PageBookmarks,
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
            Search "Deteksi skala" => DetectScale,
            Verify "Verifikasi skala" => Verify,
            ZoomArea "Region berskala" => Region,
            Crosshair "Acuan dan koordinat" => Coordinate,
            Csv "Ekspor titik CSV" => ExportPoints,
            OcrAll "Baca area semua lembar" => ZoneRead,
            Bookmark "Tautan rujukan lembar" => XrefLinks,
            Compare "Bandingkan revisi" => Compare,
            Open "Ganti lembar revisi" => ReplaceSheet,
            Overlay "Overlay disiplin" => Discipline,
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
            Area "Segitiga 3 sisi" => Triangle,
            CutFill "Galian dan timbunan" => Earthwork,
            Slope "Kemiringan" => Slope,
            Eye "Tampil label dan dimensi" => TakeoffOptions,
            Duplicate "Salin ke halaman" => CopyPages,
            Library "Pustaka item" => Library,
            CopyTable "Daftar pengukuran",
        ],
    },
    Group {
        icon: Icon::Pattern,
        label: "Otomatis",
        tools: tools![
            Search "Cari simbol" => FindSymbol,
            Grid "Deteksi grid" => Grid,
            Tag "Baca tag" => Tags,
            SplitTag "Pisah per tag" => SplitByTag,
            Pattern "Pola tag" => TagPattern,
            TagDistance "Jarak tag" => TagDistance,
            Vectorize "Vektorkan" => Vectorize,
            RasterLayer "Lapisan vektor" => RasterLayer,
            Deskew "Luruskan" => Deskew,
            Perspective "Koreksi perspektif" => Rectify,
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
            Crosshair "Area otomatis" => RoomMark,
            CalendarEdit "Beri atau hapus tanggal",
            SplitTag "Pecah jadi dua sisi" => SplitSides,
            Eye "Legenda, warna, persen",
            CalendarFilter "Sampai tanggal",
            Excel "Rekap dan ekspor" => Export,
        ],
    },
    Group {
        icon: Icon::Pen,
        label: "Markup",
        tools: tools![
            Pen "Pena" => MarkPen,
            Cloud "Awan revisi" => MarkCloud,
            Stamp "Stempel" => MarkStamp,
            Note "Catatan" => MarkNote,
            Sign "Tanda tangan",
            EyeOff "Tampil atau sembunyi" => MarkShown,
        ],
    },
    Group {
        icon: Icon::Report,
        label: "Laporan",
        tools: tools![
            Estimate "Estimating (RAB)" => Rab,
            Excel "Ekspor Excel" => Export,
            Csv "Ekspor CSV" => ExportCsv,
            CopyTable "Salin tabel" => CopyTable,
            Report "Laporan PDF" => ReportPdf,
            PdfMarkup "PDF dengan markup" => MarkupPdf,
            Note "Ukuran jadi anotasi" => Annotations,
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
            tokens::SPACE_4 + sidebar::width() + tokens::SPACE_4
        } else {
            tokens::SPACE_4
        }
    }

    /// Alat Uji yang menyala: hanya bila tab Uji sedang terbuka.
    fn test_tool_is(&self, form: Option<Form>) -> bool {
        self.mode == Mode::Engineering
            && self.tab == PanelTab::Test
            && self.mapping_state.tool == form
    }

    pub(crate) fn is_active(&self, action: Option<Action>) -> bool {
        let tool = self.drawing.tool;
        match action {
            Some(Action::Select) => tool == Active::Select && self.text_edit.is_none(),
            Some(Action::Hand) => tool == Active::Hand && self.text_edit.is_none(),
            Some(Action::Count) => tool == Active::Count,
            Some(Action::Linear) => tool == Active::Linear,
            Some(Action::Area) => tool == Active::Area,
            Some(Action::ZoneRead) => tool == Active::Zone,
            Some(Action::FindSymbol) => tool == Active::Find,
            Some(Action::Slope) => tool == Active::Slope,
            Some(Action::Rectify) => tool == Active::Rectify,
            Some(Action::Room) => tool == Active::Room,
            Some(Action::RoomMark) => tool == Active::RoomMark,
            Some(Action::Segment) => tool == Active::Segment,
            Some(Action::Circle) => tool == Active::Circle,
            Some(Action::Arc) => tool == Active::Arc,
            Some(Action::Diameter) => tool == Active::Dimension(DimKind::Diameter),
            Some(Action::Angle) => tool == Active::Dimension(DimKind::Angle),
            Some(Action::Dimension) => tool == Active::Dimension(DimKind::Distance),
            Some(Action::Calibrate) => tool == Active::Calibrate,
            Some(Action::Verify) => tool == Active::Verify,
            Some(Action::Region) => tool == Active::Region,
            Some(Action::Coordinate) => tool == Active::Coordinate,
            Some(Action::MarkPen) => self.markup_state.tool == Some(MarkupTool::Pen),
            Some(Action::MarkCloud) => self.markup_state.tool == Some(MarkupTool::Cloud),
            Some(Action::MarkShape(s)) => self.markup_state.tool == Some(MarkupTool::Shape(s)),
            Some(Action::Comments) => self.comments.is_some(),
            Some(Action::EditText) => self.text_tool_is(TextTool::Edit),
            Some(Action::DeleteText) => self.text_tool_is(TextTool::Delete),
            Some(Action::SwapImage) => self.text_tool_is(TextTool::SwapImage),
            Some(Action::RemoveImage) => self.text_tool_is(TextTool::RemoveImage),
            Some(Action::MarkCheck) => self.markup_state.tool == Some(MarkupTool::Check),
            Some(Action::MarkStamp) => self.markup_state.tool == Some(MarkupTool::Stamp),
            Some(Action::MarkNote) => self.markup_state.tool == Some(MarkupTool::Note),
            Some(Action::Sign) => self.markup_state.tool == Some(MarkupTool::Sign),
            Some(Action::PickText) => self.drag_tool == Some(DragTool::Text),
            Some(Action::Highlight) => self.drag_tool == Some(DragTool::Highlight),
            Some(Action::Underline) => self.drag_tool == Some(DragTool::Underline),
            Some(Action::Strike) => self.drag_tool == Some(DragTool::Strike),
            Some(Action::MapSelect) => self.test_tool_is(None),
            Some(Action::MapPoint) => self.test_tool_is(Some(Form::Point)),
            Some(Action::MapLine) => self.test_tool_is(Some(Form::Line)),
            Some(Action::MapArea) => self.test_tool_is(Some(Form::Area)),
            Some(Action::CopyArea) => self.drag_tool == Some(DragTool::Image),
            Some(Action::SaveArea) => self.drag_tool == Some(DragTool::SaveImage),
            Some(Action::ZoomArea) => self.drag_tool == Some(DragTool::Zoom),
            Some(Action::Mark(mark)) => tool == Active::Mark(mark),
            Some(Action::Radius) => tool == Active::Dimension(DimKind::Radius),
            Some(Action::Deduct) => self.drawing.deduct,
            Some(Action::Page(PageOp::Reorder)) => self.page_grid.is_some(),
            _ => false,
        }
    }

    pub(crate) fn run(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::ExcelProgress => self.ask_export(Report::Progress),
            Action::ExportPdf => self.ask_export_pdf(),
            Action::CopyTable => self.copy_takeoff_table(ctx),
            Action::ActiveStage => {
                self.show_tab(PanelTab::Progress);
                self.toggle_brush();
            }
            Action::Radius => self.set_tool(Active::Dimension(DimKind::Radius)),
            Action::Select => {
                self.set_tool(Active::Select);
                // Satu alat Pilih: di Edit dan tab Markup, klik tanda juga memilihnya.
                let markup_tab = self.ribbon.other == Some(crate::ribbon::Tab::Markup);
                if (markup_tab || self.mode == Mode::Edit)
                    && self.markup_state.tool != Some(MarkupTool::Select)
                {
                    self.set_markup_tool(MarkupTool::Select);
                }
            }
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
                PanelTab::Takeoff | PanelTab::Test => Report::Takeoff,
                PanelTab::Progress => Report::Progress,
            }),
            Action::SheetSetup => {
                self.show_tab(PanelTab::Progress);
                self.right_panel = true;
                self.open_sheet_setup();
            }
            Action::Deduct => self.drawing.deduct = !self.drawing.deduct,
            Action::Find => self.open_find(),
            Action::Verify => self.set_tool(Active::Verify),
            Action::ExportCsv => self.ask_export_csv(),
            Action::TakeoffOptions => self.open_takeoff_options(),
            Action::CopyPages => self.open_copy_pages(),
            Action::Page(PageOp::Reorder) => self.toggle_page_grid(),
            Action::Page(op) => self.open_page_tool(op),
            Action::PageBlank => self.open_page_tool(PageOp::Blank),
            Action::PageInsert => self.open_page_tool(PageOp::InsertPdf),
            Action::PageCrop => self.open_page_tool(PageOp::Crop),
            Action::PageBookmarks => self.open_bookmarks(),
            Action::XrefLinks => self.toggle_xref(),
            Action::ZoneRead => self.set_tool(Active::Zone),
            Action::Vectorize => self.vectorize_page(ctx),
            Action::RasterLayer => self.toggle_vector_layer(),
            Action::DetectScale => self.detect_scales(ctx),
            Action::SplitByTag => {
                let made = self
                    .project
                    .as_mut()
                    .and_then(|p| {
                        let id = p.takeoff.active()?.id;
                        Some(p.takeoff.split_by_tag(id))
                    })
                    .unwrap_or(0);
                let note = if made > 0 {
                    format!("{made} item dibuat dari tag")
                } else {
                    "Item aktif belum punya pengukuran bertag; pakai Baca tag dulu".to_owned()
                };
                self.toast(note, false);
            }
            Action::Earthwork => self.open_app_form(crate::app_extra::AppForm::Earthwork {
                message: String::new(),
            }),
            Action::Sign => self.open_sign(),
            Action::ProgressTable => self.open_progress_table(),
            Action::PageLevel => self.open_page_tool(PageOp::Level),
            Action::PageSlice => self.open_page_tool(PageOp::Slice),
            Action::MapSelect => self.mapping_tool(None),
            Action::MapPoint => self.mapping_tool(Some(Form::Point)),
            Action::MapLine => self.mapping_tool(Some(Form::Line)),
            Action::MapArea => self.mapping_tool(Some(Form::Area)),
            Action::MapParams => self.open_mapping_settings(),
            Action::PageMirrorX => self.open_page_tool(PageOp::MirrorX),
            Action::PageMirrorY => self.open_page_tool(PageOp::MirrorY),
            Action::PageNumber => self.open_page_tool(PageOp::Number),
            Action::PageHeader => self.open_page_tool(PageOp::Header),
            Action::PageWatermark => self.open_page_tool(PageOp::Watermark),
            Action::SelectMarks => self.select_marks(false, false),
            Action::SelectPending => self.select_marks(false, true),
            Action::FromCount => self.take_count_points(),
            Action::SplitSides => self.open_split(),
            Action::MarkSize => self.open_mark_size(),
            Action::Library => self.open_library(),
            Action::Rab => self.open_rab(),
            Action::ReportPdf => self.ask_output(Output::Report),
            Action::MarkupPdf => self.ask_output(Output::Markup),
            Action::Annotations => self.ask_output(Output::Annotations),
            Action::Naming => self.open_naming(),
            Action::PickText => self.set_drag_tool(DragTool::Text),
            Action::Highlight => self.set_drag_tool(DragTool::Highlight),
            Action::Underline => self.set_drag_tool(DragTool::Underline),
            Action::Strike => self.set_drag_tool(DragTool::Strike),
            Action::CopyArea => self.set_drag_tool(DragTool::Image),
            Action::SaveArea => self.set_drag_tool(DragTool::SaveImage),
            Action::ZoomArea => self.set_drag_tool(DragTool::Zoom),
            Action::FocusMode => self.toggle_focus_mode(),
            Action::ImagesOut => self.ask_export_images(),
            Action::ImagesIn => self.ask_images_to_pdf(),
            Action::InsertText => self.open_insert(Insert::Text),
            Action::InsertImage => self.open_insert(Insert::Image),
            Action::InsertLink => self.open_insert(Insert::Link),
            Action::FillForm => self.open_fields(),
            Action::Compress => self.compress_document(),
            Action::Flatten => self.flatten_document(),
            Action::Ocr => self.open_ocr(),
            Action::Grid => self.open_grid(ctx),
            Action::TurnView => self.turn_view(),
            Action::Print => self.open_print(),
            Action::Layers => self.open_layers(),
            Action::FindSymbol => {
                self.set_tool(Active::Find);
                self.begin_find();
            }
            Action::Slope => self.set_tool(Active::Slope),
            Action::Rectify => self.set_tool(Active::Rectify),
            Action::Room => self.set_tool(Active::Room),
            Action::RoomMark => self.set_tool(Active::RoomMark),
            Action::Deskew => self.auto_deskew(),
            Action::Tags => self.open_tags(ctx),
            Action::TagPattern => self.open_tag_setting(crate::tag_view::TagSetting::Pattern),
            Action::TagDistance => self.open_tag_setting(crate::tag_view::TagSetting::Distance),
            Action::Protect => self.open_protect(),
            Action::Coordinate => self.set_tool(Active::Coordinate),
            Action::ExportPoints => self.ask_export_points(),
            Action::Compare => self.ask_overlay(Overlay::Compare),
            Action::ReplaceSheet => self.open_page_tool(PageOp::Replace),
            Action::Discipline => self.ask_overlay(Overlay::Discipline),
            Action::MarkPen => self.set_markup_tool(MarkupTool::Pen),
            Action::MarkCloud => self.set_markup_tool(MarkupTool::Cloud),
            Action::MarkShape(s) => self.set_markup_tool(MarkupTool::Shape(s)),
            Action::Comments => self.toggle_comments(),
            Action::EditText => self.set_text_tool(TextTool::Edit),
            Action::DeleteText => self.set_text_tool(TextTool::Delete),
            Action::FindReplace => self.open_find_replace(),
            Action::FormatText => self.format_text(),
            Action::SwapImage => self.set_text_tool(TextTool::SwapImage),
            Action::RemoveImage => self.set_text_tool(TextTool::RemoveImage),
            Action::MarkCheck => self.set_markup_tool(MarkupTool::Check),
            Action::MarkStamp => self.set_markup_tool(MarkupTool::Stamp),
            Action::MarkNote => self.set_markup_tool(MarkupTool::Note),
            Action::MarkShown => self.toggle_markup_shown(),
            Action::MarkColor => self.open_markup_colors(),
            Action::Triangle => self.open_triangle(),
            Action::Region => self.set_tool(Active::Region),
            Action::TakeoffLegend => self.toggle_takeoff_legend(),
            Action::Components => {
                let active = self
                    .project
                    .as_ref()
                    .and_then(|p| p.takeoff.data.active_item);
                match active {
                    Some(id) => self.open_components(id),
                    None => self.toast("Pilih item takeoff dulu".into(), false),
                }
            }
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
                ("Dokumen", 7),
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
