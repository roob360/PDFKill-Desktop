//! Ribbon mode Engineering: penuh, atau diciutkan menjadi tombol kelompok yang membuka
//! flyout, ditambah akses cepat (di bar judul atau di bawah ribbon).
//! Desain: `PDFKill-Rust-UI-ribbon.figcraft`, halaman "5 Ribbon".

use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::app_extra;
use crate::dock::{self, Action};
use crate::icons::{self, Icon};
use crate::measure::{self, Tool};
use crate::pages::PageOp;
use crate::progress;
use crate::progress::MarkTool;
use crate::report;
use crate::takeoff::{self, NumberFormat};
use crate::takeoff_tools;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, PanelTab, Viewer};

const TABS_HEIGHT: f32 = 34.0;
const BODY_HEIGHT: f32 = 112.0;
const TAB_WIDTH: f32 = 88.0;
const COMPACT_HEIGHT: f32 = 36.0;
const QUICK_HEIGHT: f32 = 34.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Home,
    Takeoff,
    Progress,
    Test,
    Auto,
    Markup,
    Report,
    Pages,
    Insert,
    Annotate,
    Document,
    Text,
}

/// Tab tiap mode, urut kiri ke kanan.
pub fn tabs(mode: Mode) -> &'static [(Tab, &'static str)] {
    match mode {
        Mode::Read => &[(Tab::Home, "Beranda")],
        Mode::Edit => &[
            (Tab::Home, "Beranda"),
            (Tab::Text, "Edit"),
            (Tab::Pages, "Halaman"),
            (Tab::Insert, "Sisipkan"),
            (Tab::Annotate, "Anotasi"),
            (Tab::Document, "Dokumen"),
        ],
        Mode::Engineering => &[
            (Tab::Home, "Beranda"),
            (Tab::Takeoff, "Takeoff"),
            (Tab::Progress, "Progres"),
            (Tab::Test, "Uji"),
            (Tab::Auto, "Otomatis"),
            (Tab::Markup, "Markup"),
            (Tab::Report, "Laporan"),
        ],
    }
}

/// Apa yang dilakukan sebuah tombol.
#[derive(Clone, Copy, PartialEq)]
pub enum Act {
    Do(Action),
    /// Daftar "Sampai tanggal".
    Until,
    /// Warna, label, persen, dan legenda.
    Display,
    /// Daftar warna aksen.
    /// Belum diporting.
    Soon,
}

#[derive(Clone, Copy)]
pub struct Item {
    pub icon: Icon,
    pub label: &'static str,
    pub act: Act,
}

pub struct Group {
    pub title: &'static str,
    pub icon: Icon,
    /// Tombol besar di depan.
    pub big: Vec<Item>,
    /// Sisanya kecil, `rows` per kolom.
    pub small: Vec<Item>,
    pub rows: usize,
}

impl Group {
    fn items(&self) -> impl Iterator<Item = &Item> {
        self.big.iter().chain(&self.small)
    }
}

fn item(icon: Icon, label: &'static str, action: Action) -> Item {
    Item {
        icon,
        label,
        act: Act::Do(action),
    }
}

fn other(icon: Icon, label: &'static str, act: Act) -> Item {
    Item { icon, label, act }
}

fn soon(icon: Icon, label: &'static str) -> Item {
    other(icon, label, Act::Soon)
}

fn group(title: &'static str, icon: Icon, big: Vec<Item>, small: Vec<Item>) -> Group {
    Group {
        title,
        icon,
        big,
        small,
        rows: 3,
    }
}

/// desain 29: Kotak, Oval | Garis, Panah.
fn shape_group() -> Group {
    use crate::markup::ShapeKind::{Arrow, Line, Oval, Rect};
    let shape = |icon, s: crate::markup::ShapeKind| item(icon, s.label(), Action::MarkShape(s));
    Group {
        rows: 2,
        ..group(
            "Bentuk",
            Icon::Rectangle,
            Vec::new(),
            vec![
                shape(Icon::Rectangle, Rect),
                shape(Icon::Oval, Oval),
                shape(Icon::Line, Line),
                shape(Icon::Arrow, Arrow),
            ],
        )
    }
}

fn pointer_group() -> Group {
    group(
        "Pilih",
        Icon::Select,
        vec![
            item(Icon::Select, "Pilih", Action::Select),
            item(Icon::Hand, "Geser", Action::Hand),
        ],
        Vec::new(),
    )
}

/// Kelompok dock yang belum punya desain ribbon sendiri: semua alatnya kecil.
fn from_dock(mode: Mode, title: &'static str) -> Vec<Group> {
    dock::groups(mode)
        .iter()
        .filter(|g| g.label == title)
        .map(|g| {
            let small = g
                .tools
                .iter()
                .map(|t| other(t.icon, t.label, t.action.map_or(Act::Soon, Act::Do)))
                .collect();
            group(g.label, g.icon, Vec::new(), small)
        })
        .collect()
}

/// Tab Tampilan: alat dock.
fn view_tab(mode: Mode) -> Vec<Group> {
    from_dock(mode, "Tampilan")
}

/// Beranda mode Baca menurut desain: Pilih, Teks, Tampil, Salin.
fn read_home() -> Vec<Group> {
    vec![
        pointer_group(),
        group(
            "Teks",
            Icon::Text,
            vec![
                item(Icon::Text, "Pilih teks", Action::PickText),
                item(Icon::Search, "Cari", Action::Find),
            ],
            Vec::new(),
        ),
        group(
            "Tampil",
            Icon::Extents,
            vec![item(Icon::ZoomArea, "Zoom area", Action::ZoomArea)],
            vec![
                item(Icon::Extents, "Mode fokus", Action::FocusMode),
                item(Icon::Fullscreen, "Layar penuh", Action::Fullscreen),
                item(Icon::RotateRight, "Putar tampilan", Action::TurnView),
                item(Icon::Layers, "Layer PDF", Action::Layers),
            ],
        ),
        group(
            "Salin",
            Icon::ImageCopy,
            vec![
                item(Icon::ImageCopy, "Salin area", Action::CopyArea),
                item(Icon::ImageSave, "Simpan area", Action::SaveArea),
            ],
            Vec::new(),
        ),
    ]
}

fn edit_groups(tab: Tab) -> Vec<Group> {
    match tab {
        Tab::Pages => vec![
            pointer_group(),
            group(
                "Susun",
                Icon::Duplicate,
                vec![
                    item(Icon::Merge, "Gabung", Action::Page(PageOp::Merge)),
                    item(Icon::Extract, "Ekstrak", Action::Page(PageOp::Extract)),
                ],
                vec![
                    item(Icon::Duplicate, "Duplikat", Action::Page(PageOp::Duplicate)),
                    item(Icon::Delete, "Hapus halaman", Action::Page(PageOp::Delete)),
                    item(
                        Icon::Duplicate,
                        "Susun ulang",
                        Action::Page(PageOp::Reorder),
                    ),
                    item(Icon::RotateRight, "Putar", Action::Page(PageOp::Rotate)),
                    item(Icon::Blank, "Halaman kosong", Action::PageBlank),
                    item(Icon::InsertPdf, "Sisipkan dari PDF", Action::PageInsert),
                    item(Icon::CropPage, "Potong jadi halaman", Action::PageSlice),
                ],
            ),
            group(
                "Rapikan",
                Icon::Crop,
                vec![item(Icon::Crop, "Pangkas", Action::PageCrop)],
                vec![
                    item(Icon::Deskew, "Luruskan dan ratakan", Action::PageLevel),
                    item(Icon::Compare, "Cermin kiri-kanan", Action::PageMirrorX),
                    item(Icon::Compare, "Cermin atas-bawah", Action::PageMirrorY),
                ],
            ),
            group(
                "Konversi",
                Icon::Image,
                vec![
                    item(Icon::ImageSave, "PDF ke gambar", Action::ImagesOut),
                    item(Icon::Image, "Gambar ke PDF", Action::ImagesIn),
                ],
                Vec::new(),
            ),
        ],
        // desain halaman 38: satu alat Objek; sisanya ada di panel kanan
        Tab::Text => vec![
            group(
                "Objek",
                Icon::Select,
                vec![
                    item(Icon::Select, "Objek", Action::EditText),
                    item(Icon::Hand, "Geser", Action::Hand),
                ],
                Vec::new(),
            ),
            group(
                "Sisipkan",
                Icon::Text,
                vec![item(Icon::Text, "Teks baru", Action::InsertText)],
                Vec::new(),
            ),
            group(
                "Cari",
                Icon::Search,
                vec![item(Icon::Search, "Cari dan ganti", Action::FindReplace)],
                Vec::new(),
            ),
        ],
        Tab::Insert => vec![
            pointer_group(),
            group(
                "Sisipkan",
                Icon::InsertImage,
                vec![
                    item(Icon::Text, "Teks", Action::InsertText),
                    item(Icon::InsertImage, "Gambar", Action::InsertImage),
                ],
                vec![item(Icon::Bookmark, "Tautan", Action::InsertLink)],
            ),
            group(
                "Tiap halaman",
                Icon::Header,
                vec![
                    item(
                        Icon::PageNumber,
                        "Nomor halaman",
                        Action::Page(PageOp::Number),
                    ),
                    item(
                        Icon::Header,
                        "Header dan footer",
                        Action::Page(PageOp::Header),
                    ),
                    item(
                        Icon::Watermark,
                        "Watermark",
                        Action::Page(PageOp::Watermark),
                    ),
                ],
                Vec::new(),
            ),
        ],
        Tab::Annotate => vec![
            pointer_group(),
            group(
                "Sorot",
                Icon::Highlight,
                vec![item(Icon::Highlight, "Sorot", Action::Highlight)],
                vec![
                    item(Icon::Underline, "Garis bawah", Action::Underline),
                    item(Icon::Strike, "Coret", Action::Strike),
                ],
            ),
            group(
                "Gambar",
                Icon::Pen,
                vec![
                    item(Icon::Pen, "Pena", Action::MarkPen),
                    item(Icon::Note, "Catatan", Action::MarkNote),
                    item(Icon::Cloud, "Awan revisi", Action::MarkCloud),
                    item(Icon::Stamp, "Stempel", Action::MarkStamp),
                    item(Icon::Check, "Cap periksa", Action::MarkCheck),
                ],
                Vec::new(),
            ),
            shape_group(),
            group(
                "Tanda tangan",
                Icon::Sign,
                vec![item(Icon::Sign, "Tanda tangan", Action::Sign)],
                Vec::new(),
            ),
            group(
                "Tinjau",
                Icon::Comments,
                vec![item(Icon::Comments, "Komentar", Action::Comments)],
                Vec::new(),
            ),
        ],
        Tab::Document => vec![
            pointer_group(),
            group(
                "Formulir",
                Icon::Form,
                vec![item(Icon::Form, "Isi formulir", Action::FillForm)],
                Vec::new(),
            ),
            group(
                "Berkas",
                Icon::Lock,
                vec![
                    item(Icon::Compress, "Kompres", Action::Compress),
                    item(Icon::Layers, "Ratakan", Action::Flatten),
                    item(Icon::Lock, "Kata sandi", Action::Protect),
                ],
                Vec::new(),
            ),
            group(
                "Teks pindaian",
                Icon::Ocr,
                vec![
                    item(Icon::Ocr, "OCR", Action::Ocr),
                    soon(Icon::Verify, "Tinjau OCR"),
                ],
                Vec::new(),
            ),
            group(
                "Navigasi",
                Icon::Bookmark,
                vec![item(
                    Icon::Bookmark,
                    "Bookmark lembar",
                    Action::PageBookmarks,
                )],
                Vec::new(),
            ),
        ],
        // Beranda: alat yang paling sering dipakai, lalu alat tampilan.
        _ => {
            let mut list = vec![
                pointer_group(),
                group(
                    "Sering dipakai",
                    Icon::Pen,
                    vec![
                        item(Icon::Merge, "Gabung", Action::Page(PageOp::Merge)),
                        item(Icon::Crop, "Pangkas", Action::PageCrop),
                        item(Icon::Highlight, "Sorot", Action::Highlight),
                        item(Icon::Sign, "Tanda tangan", Action::Sign),
                    ],
                    Vec::new(),
                ),
            ];
            list.extend(view_tab(Mode::Edit));
            list
        }
    }
}

pub fn groups_for(mode: Mode, tab: Tab) -> Vec<Group> {
    match mode {
        Mode::Read => read_home(),
        Mode::Edit => edit_groups(tab),
        Mode::Engineering => groups(tab),
    }
}

/// Tab mode Engineering.
fn groups(tab: Tab) -> Vec<Group> {
    use MarkTool::{Arc, Area, Circle, Free, Line, Point, Rect};
    match tab {
        Tab::Takeoff => vec![
            pointer_group(),
            group(
                "Ukur",
                Icon::Ruler,
                vec![
                    item(Icon::Linear, "Garis", Action::Linear),
                    item(Icon::Area, "Luas", Action::Area),
                    item(Icon::Count, "Hitung", Action::Count),
                ],
                vec![
                    item(Icon::Segment, "Ruas", Action::Segment),
                    item(Icon::Circle, "Lingkaran", Action::Circle),
                    item(Icon::Arc, "Busur", Action::Arc),
                    item(Icon::Deduct, "Deduct", Action::Deduct),
                    item(Icon::Area, "Segitiga", Action::Triangle),
                    item(Icon::Grid, "Ruangan", Action::Room),
                ],
            ),
            group(
                "Dimensi",
                Icon::Dimension,
                vec![item(Icon::Dimension, "Dimensi", Action::Dimension)],
                vec![
                    item(Icon::Radius, "Jari-jari", Action::Radius),
                    item(Icon::Diameter, "Diameter", Action::Diameter),
                    item(Icon::Angle, "Sudut", Action::Angle),
                ],
            ),
            group(
                "Item",
                Icon::Library,
                vec![item(Icon::Library, "Pustaka", Action::Library)],
                vec![
                    item(Icon::Assembly, "Komponen", Action::Components),
                    item(Icon::Duplicate, "Salin ke halaman", Action::CopyPages),
                    item(Icon::CopyTable, "Legenda", Action::TakeoffLegend),
                    item(Icon::CopyTable, "Daftar ukuran", Action::CopyTable),
                    item(Icon::CutFill, "Galian", Action::Earthwork),
                    item(Icon::Slope, "Kemiringan", Action::Slope),
                ],
            ),
        ],
        Tab::Progress => vec![
            pointer_group(),
            group(
                "Tandai",
                Icon::Count,
                vec![
                    item(Icon::Count, "Titik", Action::Mark(Point)),
                    item(Icon::Line, "Garis", Action::Mark(Line)),
                    item(Icon::Area, "Area", Action::Mark(Area)),
                ],
                vec![
                    item(Icon::Arc, "Lengkung", Action::Mark(Arc)),
                    item(Icon::Pen, "Bebas", Action::Mark(Free)),
                    item(Icon::Rectangle, "Persegi", Action::Mark(Rect)),
                    item(Icon::Circle, "Lingkaran", Action::Mark(Circle)),
                    item(Icon::Crosshair, "Area otomatis", Action::RoomMark),
                ],
            ),
            group(
                "Tanggal",
                Icon::CalendarEdit,
                vec![item(Icon::Highlight, "Kuas", Action::ActiveStage)],
                vec![
                    item(Icon::Gear, "Atur lembar", Action::SheetSetup),
                    other(Icon::CalendarFilter, "Sampai tanggal", Act::Until),
                    item(Icon::SplitTag, "Pecah dua sisi", Action::SplitSides),
                ],
            ),
            group(
                "Elemen",
                Icon::Select,
                vec![
                    item(Icon::Select, "Pilih semua", Action::SelectMarks),
                    item(Icon::StageTable, "Tabel tahap", Action::ProgressTable),
                ],
                vec![
                    item(
                        Icon::CalendarFilter,
                        "Belum bertanggal",
                        Action::SelectPending,
                    ),
                    item(Icon::Count, "Dari titik Hitung", Action::FromCount),
                    item(Icon::Gear, "Ukuran penanda", Action::MarkSize),
                ],
            ),
            group(
                "Tampilan",
                Icon::Eye,
                vec![other(Icon::Eye, "Legenda dan warna", Act::Display)],
                Vec::new(),
            ),
            group(
                "Hasil",
                Icon::Excel,
                vec![
                    item(Icon::Excel, "Rekap Excel", Action::ExcelProgress),
                    item(Icon::PdfMarkup, "Ekspor PDF", Action::ExportPdf),
                ],
                Vec::new(),
            ),
        ],
        Tab::Home => std::iter::once(pointer_group())
            .chain(from_dock(Mode::Engineering, "Siapkan"))
            .chain(view_tab(Mode::Engineering))
            .collect(),
        Tab::Test => vec![
            group(
                "Pilih",
                Icon::Select,
                vec![
                    item(Icon::Select, "Pilih", Action::MapSelect),
                    item(Icon::Hand, "Geser", Action::Hand),
                ],
                Vec::new(),
            ),
            group(
                "Tandai",
                Icon::Count,
                vec![
                    item(Icon::Count, "Titik uji", Action::MapPoint),
                    item(Icon::Line, "Jalur", Action::MapLine),
                    item(Icon::Area, "Area", Action::MapArea),
                ],
                Vec::new(),
            ),
            group(
                "Atur",
                Icon::Gear,
                vec![item(Icon::Gear, "Parameter", Action::MapParams)],
                Vec::new(),
            ),
        ],
        // desain "Otomatis": Cari simbol besar; sisanya kecil, dua kolom
        Tab::Auto => vec![
            pointer_group(),
            group(
                "Simbol dan tag",
                Icon::Pattern,
                vec![item(Icon::Search, "Cari simbol", Action::FindSymbol)],
                vec![
                    item(Icon::Grid, "Deteksi grid", Action::Grid),
                    item(Icon::Tag, "Baca tag", Action::Tags),
                    item(Icon::SplitTag, "Pisah per tag", Action::SplitByTag),
                    item(Icon::Pattern, "Pola tag", Action::TagPattern),
                    item(Icon::TagDistance, "Jarak tag", Action::TagDistance),
                ],
            ),
            group(
                "Pindaian",
                Icon::Deskew,
                vec![item(Icon::Deskew, "Luruskan", Action::Deskew)],
                vec![
                    item(Icon::Perspective, "Koreksi perspektif", Action::Rectify),
                    item(Icon::Vectorize, "Vektorkan", Action::Vectorize),
                    item(Icon::RasterLayer, "Lapisan vektor", Action::RasterLayer),
                    item(Icon::Ocr, "OCR halaman", Action::Ocr),
                ],
            ),
        ],
        // desain "Markup": Pilih | Gambar | Atur
        Tab::Markup => vec![
            pointer_group(),
            group(
                "Gambar",
                Icon::Pen,
                vec![
                    item(Icon::Pen, "Pena", Action::MarkPen),
                    item(Icon::Cloud, "Awan revisi", Action::MarkCloud),
                    item(Icon::Stamp, "Stempel", Action::MarkStamp),
                    item(Icon::Check, "Cap periksa", Action::MarkCheck),
                    item(Icon::Note, "Catatan", Action::MarkNote),
                    soon(Icon::Sign, "Tanda tangan"),
                ],
                Vec::new(),
            ),
            shape_group(),
            group(
                "Atur",
                Icon::Select,
                vec![item(Icon::Swatch, "Warna", Action::MarkColor)],
                vec![
                    item(Icon::EyeOff, "Sembunyikan", Action::MarkShown),
                    item(Icon::Comments, "Komentar", Action::Comments),
                ],
            ),
        ],
        // desain "Laporan": Pilih | Biaya | Ekspor takeoff | Berkas
        Tab::Report => vec![
            pointer_group(),
            group(
                "Biaya",
                Icon::Estimate,
                vec![item(Icon::Estimate, "Estimating", Action::Rab)],
                Vec::new(),
            ),
            group(
                "Ekspor takeoff",
                Icon::Excel,
                vec![
                    item(Icon::Excel, "Excel", Action::Export),
                    item(Icon::Report, "Laporan PDF", Action::ReportPdf),
                ],
                vec![
                    item(Icon::Csv, "CSV", Action::ExportCsv),
                    item(Icon::PdfMarkup, "PDF bermarkup", Action::MarkupPdf),
                    item(Icon::Note, "Jadi anotasi", Action::Annotations),
                ],
            ),
            group(
                "Berkas",
                Icon::Gear,
                vec![item(Icon::Gear, "Nama berkas", Action::Naming)],
                vec![item(Icon::CopyTable, "Salin tabel", Action::CopyTable)],
            ),
        ],
        Tab::Pages | Tab::Insert | Tab::Annotate | Tab::Document | Tab::Text => Vec::new(),
    }
}

/// Pisahkan tombol kecil jadi kolom berisi dua atau tiga; sisa satu tombol jadi tombol besar.
fn stacks(group: &Group) -> (&[Item], Option<&Item>) {
    match group.small.split_last() {
        Some((last, rest)) if rest.len() % group.rows == 0 => (rest, Some(last)),
        _ => (&group.small, None),
    }
}

fn shortcut(action: Action) -> &'static str {
    use MarkTool::{Arc, Area, Circle, Free, Line, Point, Rect};
    match action {
        Action::Select => "V",
        Action::Calibrate => "S",
        Action::Count | Action::Mark(Point) => "C",
        Action::Linear | Action::Mark(Line) => "L",
        Action::Area | Action::Mark(Area) => "A",
        Action::Segment => "G",
        Action::Circle | Action::Mark(Circle) => "O",
        Action::Arc | Action::Mark(Arc) => "B",
        Action::Dimension => "M",
        Action::Radius => "J",
        Action::Diameter => "I",
        Action::Angle => "N",
        Action::Deduct => "D",
        Action::Mark(Free) => "F",
        Action::Mark(Rect) => "R",
        _ => "",
    }
}

/// Pilihan yang diingat di komputer ini.
#[derive(Default, Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub collapsed: bool,
    /// Mode Baca diciutkan sebagai bawaan; ini dinyalakan bila pengguna membentangkannya.
    pub read_expanded: bool,
    pub quick_below: bool,
    /// Alat di akses cepat, sebagai "Tab/Label". Bawaan kosong.
    pub favorites: Vec<String>,
    /// Garis silang penuh saat mengukur.
    pub crosshair: bool,
    /// Kaca pembesar saat menaruh titik dimatikan.
    pub loupe_off: bool,
    /// Matikan spanduk "Skala halaman ini belum diatur" di mode Engineering.
    pub scale_hint_off: bool,
    pub imperial: bool,
    /// Kosong = 2.
    pub decimals: Option<u32>,
    /// -1 ke bawah, 0 ke terdekat, 1 ke atas.
    pub rounding: i8,
    /// Ukuran angka di gambar dalam persen; kosong = 100.
    pub label_size: Option<u32>,
    /// Ukuran tag progres dalam persen terhadap kertas; kosong = 100.
    pub tag_size: Option<u32>,
    /// Pilihan warna tunggal progres; kosong = merah muda.
    pub single_color: Option<usize>,
    /// Warna tunggal pilihan bebas (`#rrggbb`); mengalahkan `single_color`.
    pub single_hex: Option<String>,
    /// Pustaka item takeoff.
    pub library: Vec<serde_json::Value>,
    /// Pola nama berkas ekspor; kosong = bawaan.
    pub export_pattern: String,
    pub export_folder: Option<PathBuf>,
    /// 0 = ikuti Windows, 1 = terang, 2 = gelap.
    pub theme: u8,
    /// Mode saat PDF dibuka: 0 tetap, 1 Baca, 2 Edit, 3 Engineering.
    pub start_mode: u8,
    /// Berkas terakhir dibuka, terbaru di depan.
    pub recent: Vec<PathBuf>,
    /// (berkas, halaman, zoom) terakhir.
    pub positions: Vec<(PathBuf, usize, f64)>,
    /// Kosong = ikuti pengaturan animasi Windows.
    pub reduce_motion: Option<bool>,
    /// Pemeriksaan pembaruan saat dibuka dimatikan pemilik (bawaan: nyala).
    pub no_update_check: bool,
    /// Lebar dan tinggi jendela terakhir.
    pub window: Option<[f32; 2]>,
    /// Huruf alat Engineering yang diubah pemilik: kunci alat -> nama tombol.
    pub tool_keys: std::collections::BTreeMap<String, String>,
    /// Panel samping (thumbnail) dan panel kanan ditutup pengguna; bawaan terbuka.
    pub sidebar_closed: bool,
    pub panel_closed: bool,
    /// Lapisan vektor disembunyikan.
    pub vector_hidden: bool,
    /// Tab panel samping (0 Halaman, 1 Lembar, 2 Isi).
    pub sidebar_tab: u8,
}

fn settings_file() -> Option<PathBuf> {
    // Tes tidak boleh menyentuh pengaturan pengguna.
    let base = (!cfg!(test))
        .then(|| std::env::var_os("LOCALAPPDATA"))
        .flatten()?;
    Some(
        PathBuf::from(base)
            .join("PDFKill-Rust")
            .join("pengaturan.json"),
    )
}

/// Ukuran jendela saat dibuka; nilai tak wajar diabaikan.
pub fn saved_window() -> [f32; 2] {
    settings_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
        .and_then(|s| s.window)
        .filter(|[w, h]| (800.0..=10_000.0).contains(w) && (500.0..=10_000.0).contains(h))
        .unwrap_or([1440.0, 900.0])
}

impl Settings {
    pub fn label_percent(&self) -> u32 {
        match self.label_size {
            None | Some(0) => 0,
            Some(p) => p.clamp(50, 300),
        }
    }

    pub fn tag_percent(&self) -> u32 {
        self.tag_size.unwrap_or(100).clamp(10, 400)
    }

    pub fn number_format(&self) -> NumberFormat {
        takeoff_tools::number_format(self.imperial, self.decimals, self.rounding)
    }
}

#[derive(Default)]
pub struct Ribbon {
    /// Tab selain Takeoff dan Progres; dua itu mengikuti panel kanan.
    pub other: Option<Tab>,
    pub open: Option<usize>,
    pub pinned: bool,
    pub settings: Settings,
    /// Jendela sempit (< 1100): ribbon diciutkan sementara; tidak disimpan.
    pub narrow: bool,
    file: Option<PathBuf>,
}

impl Ribbon {
    pub fn load() -> Self {
        let file = settings_file();
        let settings: Settings = file
            .as_deref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        takeoff::set_number_format(settings.number_format());
        measure::set_label_percent(settings.label_percent());
        progress::set_single_color(settings.single_color.unwrap_or(1));
        if let Some(hex) = &settings.single_hex {
            progress::set_single_hex(hex);
        }
        report::set_name_pattern(&settings.export_pattern);
        Self {
            settings,
            file,
            ..Self::default()
        }
    }

    pub fn set_scale_hint(&mut self, on: bool) {
        self.settings.scale_hint_off = !on;
        self.save();
    }

    pub fn set_loupe(&mut self, on: bool) {
        self.settings.loupe_off = !on;
        self.save();
    }

    pub fn set_update_check(&mut self, on: bool) {
        self.settings.no_update_check = !on;
        self.save();
    }

    pub fn set_reduce_motion(&mut self, reduce: Option<bool>) {
        self.settings.reduce_motion = reduce;
        self.save();
    }

    /// Ubah huruf alat lewat `change` (kembalikan galat bila ditolak); disimpan bila berhasil.
    pub fn edit_tool_keys(
        &mut self,
        change: impl FnOnce(&mut Settings) -> Result<(), String>,
    ) -> Result<(), String> {
        change(&mut self.settings)?;
        self.save();
        Ok(())
    }

    pub fn reset_tool_keys(&mut self) {
        self.settings.tool_keys.clear();
        self.save();
    }

    pub fn set_window(&mut self, size: [f32; 2]) {
        if self.settings.window != Some(size) {
            self.settings.window = Some(size);
            self.save();
        }
    }

    pub fn set_preferences(&mut self, theme: u8, start_mode: u8) {
        self.settings.theme = theme;
        self.settings.start_mode = start_mode;
        self.save();
    }

    pub fn remember_recent(&mut self, path: PathBuf) {
        let same = path.clone();
        app_extra::remember(&mut self.settings.recent, path, |p| *p == same, 8);
        self.save();
    }

    pub fn remember_position(&mut self, path: PathBuf, page: usize, zoom: f64) {
        let same = path.clone();
        let positions = &mut self.settings.positions;
        app_extra::remember(positions, (path, page, zoom), |p| p.0 == same, 50);
        self.save();
    }

    pub fn set_export_pattern(&mut self, pattern: &str) {
        self.settings.export_pattern = pattern.to_owned();
        report::set_name_pattern(pattern);
        self.save();
    }

    pub fn set_export_folder(&mut self, folder: Option<PathBuf>) {
        self.settings.export_folder = folder;
        self.save();
    }

    pub fn set_label_percent(&mut self, percent: u32) {
        self.settings.label_size = Some(percent);
        measure::set_label_percent(self.settings.label_percent());
        self.save();
    }

    pub fn set_single_color(&mut self, index: usize) {
        self.settings.single_color = Some(index);
        self.settings.single_hex = None;
        progress::set_single_color(index);
        self.save();
    }

    pub fn set_single_hex(&mut self, hex: &str) {
        self.settings.single_hex = Some(hex.to_owned());
        progress::set_single_hex(hex);
        self.save();
    }

    pub fn edit_library(&mut self, change: impl FnOnce(&mut Vec<serde_json::Value>)) {
        change(&mut self.settings.library);
        self.save();
    }

    pub fn set_takeoff_view(&mut self, crosshair: bool, format: NumberFormat) {
        self.settings.crosshair = crosshair;
        self.settings.imperial = format.imperial;
        self.settings.decimals = Some(format.decimals);
        self.settings.rounding = format.rounding;
        takeoff::set_number_format(format);
        self.save();
    }

    /// Ingat keadaan panel samping untuk dokumen dan sesi berikutnya.
    pub fn remember_sidebar_tab(&mut self, tab: u8) {
        if self.settings.sidebar_tab != tab {
            self.settings.sidebar_tab = tab;
            self.save();
        }
    }

    /// Hanya dipanggil dari tombol pengguna, bukan saat jendela sempit menutup panel.
    pub fn set_panels(&mut self, left: bool, right: bool) {
        self.settings.sidebar_closed = !left;
        self.settings.panel_closed = !right;
        self.save();
    }

    pub fn set_tag_percent(&mut self, percent: u32) {
        self.settings.tag_size = Some(percent);
        self.save();
    }

    pub fn set_vector_hidden(&mut self, hidden: bool) {
        self.settings.vector_hidden = hidden;
        self.save();
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.settings) {
            // Pengaturan hilang bukan masalah besar; tidak perlu mengganggu pengguna.
            let _ = std::fs::write(file, text);
        }
    }

    pub fn collapsed(&self, mode: Mode) -> bool {
        if self.narrow {
            true
        } else if mode == Mode::Read {
            !self.settings.read_expanded
        } else {
            self.settings.collapsed
        }
    }

    pub fn toggle_collapsed(&mut self, mode: Mode) {
        // Membentangkan di jendela sempit: berlaku sampai lebar jendela berganti golongan.
        if self.narrow {
            self.narrow = false;
            self.settings.collapsed = false;
            self.settings.read_expanded = true;
            self.open = None;
            return;
        }
        if mode == Mode::Read {
            self.settings.read_expanded = !self.settings.read_expanded;
        } else {
            self.settings.collapsed = !self.settings.collapsed;
        }
        self.open = None;
        self.save();
    }

    fn toggle_favorite(&mut self, key: &str) {
        let list = &mut self.settings.favorites;
        match list.iter().position(|k| k == key) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(key.to_owned()),
        }
        self.save();
    }
}

fn tab_name(mode: Mode, tab: Tab) -> &'static str {
    tabs(mode).iter().find(|t| t.0 == tab).map_or("", |t| t.1)
}

/// Awalan kunci favorit; Engineering tanpa awalan.
fn prefix(mode: Mode) -> &'static str {
    match mode {
        Mode::Read => "Baca:",
        Mode::Edit => "Edit:",
        Mode::Engineering => "",
    }
}

fn favorite_key(mode: Mode, tab: Tab, item: &Item) -> String {
    format!("{}{}/{}", prefix(mode), tab_name(mode, tab), item.label)
}

/// Alat untuk sebuah kunci favorit; `None` bila milik mode lain atau tidak dikenal.
fn find_favorite(mode: Mode, key: &str) -> Option<Item> {
    let key = match prefix(mode) {
        "" => key,
        prefix => key.strip_prefix(prefix)?,
    };
    let (tab, label) = key.split_once('/')?;
    let tab = tabs(mode).iter().find(|t| t.1 == tab)?.0;
    groups_for(mode, tab)
        .iter()
        .flat_map(Group::items)
        .find(|i| i.label == label)
        .copied()
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), theme::body(size), Color32::BLACK)
        .size()
        .x
}

/// Latar tombol dan warna isinya.
fn surface(ui: &Ui, rect: Rect, response: &Response, active: bool, enabled: bool) -> Color32 {
    let t = palette(ui.ctx());
    if active {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_SM, color(t.accent_soft));
        return color(t.accent);
    }
    if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_SM, color(t.hover));
    }
    if enabled {
        color(t.text)
    } else {
        color(t.text_2).gamma_multiply(0.6)
    }
}

fn icon_at(ui: &Ui, icon: Icon, center: egui::Pos2, size: f32, tint: Color32) {
    icons::paint(
        ui,
        icon,
        Rect::from_center_size(center, Vec2::splat(size)),
        size,
        tint,
    );
}

fn sense(enabled: bool) -> Sense {
    if enabled {
        Sense::click()
    } else {
        Sense::hover()
    }
}

/// Tombol berikon kiri dan tulisan kanan.
fn row_button(
    ui: &mut Ui,
    rect: Rect,
    item: &Item,
    name: &str,
    active: bool,
    enabled: bool,
) -> Response {
    let id = ui
        .scope_id()
        .with((name, rect.min.x as i32, rect.min.y as i32));
    let response = ui.interact(rect, id, sense(enabled));
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name.to_owned()));
    let tint = surface(ui, rect, &response, active, enabled);
    icon_at(
        ui,
        item.icon,
        pos2(rect.min.x + 13.0, rect.center().y),
        16.0,
        tint,
    );
    ui.painter().text(
        pos2(rect.min.x + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        item.label,
        theme::body(11.5),
        tint,
    );
    response
}

fn big_button(ui: &mut Ui, rect: Rect, item: &Item, active: bool, enabled: bool) -> Response {
    let id = ui.scope_id().with(("besar", item.label));
    let response = ui.interact(rect, id, sense(enabled));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, item.label));
    let tint = surface(ui, rect, &response, active, enabled);
    icon_at(
        ui,
        item.icon,
        pos2(rect.center().x, rect.min.y + 18.0),
        24.0,
        tint,
    );
    let mut job = egui::text::LayoutJob::simple(
        item.label.to_owned(),
        theme::body(11.5),
        tint,
        rect.width() - 2.0,
    );
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(rect.center().x, rect.min.y + 35.0), galley, tint);
    response
}

/// Penjelasan satu kalimat untuk istilah teknis di ribbon.
fn term_hint(label: &str) -> Option<&'static str> {
    match label {
        "Deduct" => Some("Kurangi luas untuk lubang atau bagian kosong."),
        _ => None,
    }
}

impl Viewer {
    pub(crate) fn ribbon_shown(&self) -> bool {
        self.project.is_some() && !self.sizes.is_empty()
    }

    pub(crate) fn ribbon_tab(&self) -> Tab {
        self.ribbon.other.unwrap_or(match self.mode {
            Mode::Read => Tab::Home,
            Mode::Edit => Tab::Pages,
            Mode::Engineering => match self.tab {
                PanelTab::Takeoff => Tab::Takeoff,
                PanelTab::Test => Tab::Test,
                PanelTab::Progress => Tab::Progress,
            },
        })
    }

    pub(crate) fn ribbon_height(&self) -> f32 {
        let body = if self.ribbon.collapsed(self.mode) {
            COMPACT_HEIGHT
        } else {
            BODY_HEIGHT
        };
        let quick = if self.ribbon.settings.quick_below {
            QUICK_HEIGHT
        } else {
            0.0
        };
        TABS_HEIGHT + body + quick
    }

    fn select_ribbon_tab(&mut self, tab: Tab) {
        self.ribbon.open = None;
        match tab {
            Tab::Takeoff => self.show_tab(PanelTab::Takeoff),
            Tab::Progress => self.show_tab(PanelTab::Progress),
            Tab::Test => self.show_tab(PanelTab::Test),
            // Alat Objek langsung aktif: klik teks atau gambar untuk mengaturnya.
            Tab::Text if self.mode == Mode::Edit => {
                self.ribbon.other = Some(tab);
                if !self.text_tool_is(crate::text_edit_view::TextTool::Edit) {
                    self.set_text_tool(crate::text_edit_view::TextTool::Edit);
                }
            }
            _ => {}
        }
        self.ribbon.other =
            (!matches!(tab, Tab::Takeoff | Tab::Progress | Tab::Test)).then_some(tab);
    }

    fn item_active(&self, item: &Item) -> bool {
        match item.act {
            Act::Do(Action::ActiveStage) => self.marks.active.is_some(),
            Act::Do(action) => self.is_active(Some(action)),
            Act::Until => self.marks.until.is_some(),
            Act::Display | Act::Soon => false,
        }
    }

    /// Jalankan tombol; tombol berdaftar membuka daftarnya di dekat tombol.
    /// `true` bila sebuah perintah dijalankan.
    fn item_response(&mut self, response: &Response, item: &Item) -> bool {
        // Tooltip (500 ms): nama dan pintasan; tombol belum jadi punya keterangan sendiri.
        if !matches!(item.act, Act::Soon) {
            let key = match item.act {
                Act::Do(action) => shortcut(action),
                _ => "",
            };
            let mut tip = if key.is_empty() {
                item.label.to_owned()
            } else {
                format!("{} ({key})", item.label)
            };
            // Istilah teknis diberi satu kalimat penjelas (desain halaman 37, usulan 2).
            if let Some(hint) = term_hint(item.label) {
                tip = format!("{tip}\n{hint}");
            }
            response.clone().on_hover_text(tip);
        }
        match item.act {
            Act::Do(action) => {
                if response.clicked() {
                    self.run(&response.ctx, action);
                    return true;
                }
            }
            Act::Until => {
                egui::Popup::menu(response).show(|ui| self.until_menu(ui));
            }
            Act::Display => {
                egui::Popup::menu(response)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| self.view_menu(ui));
            }
            Act::Soon => {
                response
                    .clone()
                    .on_hover_text("Belum tersedia di versi Rust");
            }
        }
        false
    }

    /// Klik kanan: tambah atau buang dari akses cepat.
    fn favorite_menu(&mut self, response: &Response, tab: Tab, item: &Item) {
        if !matches!(item.act, Act::Do(_)) {
            return;
        }
        let key = favorite_key(self.mode, tab, item);
        let known = self.ribbon.settings.favorites.contains(&key);
        response.context_menu(|ui| {
            let text = if known {
                "Hapus dari akses cepat"
            } else {
                "Tambahkan ke akses cepat"
            };
            if ui.button(text).clicked() {
                self.ribbon.toggle_favorite(&key);
                ui.close();
            }
        });
    }

    pub(crate) fn ribbon_panel(&mut self, ui: &mut Ui) {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F1)) {
            self.ribbon.toggle_collapsed(self.mode);
        }
        let t = palette(ui.ctx());
        let area = ui.max_rect();
        self.ribbon_tabs(
            ui,
            Rect::from_min_size(area.min, vec2(area.width(), TABS_HEIGHT)),
        );
        let collapsed = self.ribbon.collapsed(self.mode);
        let height = if collapsed {
            COMPACT_HEIGHT
        } else {
            BODY_HEIGHT
        };
        let body = Rect::from_min_size(
            area.min + vec2(0.0, TABS_HEIGHT),
            vec2(area.width(), height),
        );
        if collapsed {
            self.compact_row(ui, body);
        } else {
            self.full_body(ui, body);
        }
        if self.ribbon.settings.quick_below {
            let row = Rect::from_min_size(
                pos2(area.left(), body.bottom()),
                vec2(area.width(), QUICK_HEIGHT),
            );
            ui.painter()
                .hline(row.x_range(), row.top(), Stroke::new(1.0, color(t.line)));
            ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(tokens::SPACE_3);
                    self.quick_access(ui, true);
                });
            });
        }
        ui.painter().hline(
            area.x_range(),
            area.bottom() - 0.5,
            Stroke::new(1.0, color(t.line)),
        );
    }

    fn ribbon_tabs(&mut self, ui: &mut Ui, area: Rect) {
        let t = palette(ui.ctx());
        let current = self.ribbon_tab();
        let list = tabs(self.mode);
        let mut x = area.center().x - TAB_WIDTH * list.len() as f32 / 2.0;
        let (mut chosen, mut toggle) = (None, false);
        for &(tab, name) in list {
            let width = TAB_WIDTH;
            let rect = Rect::from_min_size(pos2(x, area.top()), vec2(width, area.height()));
            let response = ui.interact(
                rect,
                ui.scope_id().with(("tab-ribbon", name)),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, tab == current, name)
            });
            let selected = tab == current;
            if response.hovered() && !selected {
                ui.painter()
                    .rect_filled(rect.shrink(3.0), tokens::RADIUS_SM, color(t.hover));
            }
            let font = if selected {
                theme::strong(12.5)
            } else {
                theme::body(12.5)
            };
            let tint = if selected {
                color(t.accent)
            } else {
                color(t.text)
            };
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, name, font, tint);
            if selected {
                let line = Rect::from_min_max(
                    pos2(rect.left() + 4.0, rect.bottom() - 3.0),
                    pos2(rect.right() - 4.0, rect.bottom()),
                );
                ui.painter().rect_filled(line, 1.0, color(t.accent));
            }
            // Klik ganda menciutkan, seperti Office.
            if response.double_clicked() {
                toggle = true;
            } else if response.clicked() {
                chosen = Some(tab);
            }
            x += width;
        }
        let side = Rect::from_center_size(
            pos2(area.right() - 24.0, area.center().y),
            Vec2::splat(24.0),
        );
        let hint = if self.ribbon.collapsed(self.mode) {
            "Bentangkan ribbon"
        } else {
            "Ciutkan ribbon"
        };
        let response = ui.interact(side, ui.scope_id().with("ciutkan"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
        let tint = surface(ui, side, &response, false, true);
        // Panah ke atas saat terbentang, ke bawah saat ringkas.
        let angle = if self.ribbon.collapsed(self.mode) {
            0.0
        } else {
            std::f32::consts::PI
        };
        icons::paint_rotated(ui, Icon::Chevron, side, 14.0, tint, angle);
        toggle |= response
            .on_hover_text(format!("{hint} (Ctrl+F1)"))
            .clicked();
        if let Some(tab) = chosen {
            self.select_ribbon_tab(tab);
        }
        if toggle {
            self.ribbon.toggle_collapsed(self.mode);
        }
    }

    fn full_body(&mut self, ui: &mut Ui, area: Rect) {
        let t = palette(ui.ctx());
        let tab = self.ribbon_tab();
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area));
        // Jendela sempit: ribbon digulir mendatar; bilah tipisnya tetap tampak sebagai tanda.
        let mut bar = egui::style::ScrollStyle::solid();
        bar.bar_width = 4.0;
        bar.bar_inner_margin = 0.0;
        bar.bar_outer_margin = 1.0;
        inner.spacing_mut().scroll = bar;
        egui::ScrollArea::horizontal()
            .id_salt("ribbon-penuh")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(&mut inner, |ui| {
                let mut origin = ui.cursor().min;
                let list = groups_for(self.mode, tab);
                let columns = |ui: &Ui, group: &Group| -> Vec<f32> {
                    stacks(group)
                        .0
                        .chunks(group.rows)
                        .map(|c| {
                            c.iter()
                                .map(|i| text_width(ui, i.label, 11.5))
                                .fold(40.0, f32::max)
                                + 36.0
                        })
                        .collect()
                };
                // Isi dipusatkan; bila lebih lebar dari jendela, mulai dari kiri dan bisa digulir.
                let total: f32 = list
                    .iter()
                    .map(|g| {
                        let lone = usize::from(stacks(g).1.is_some());
                        14.0 + 64.0 * (g.big.len() + lone) as f32
                            + columns(ui, g).iter().map(|w| w + 4.0).sum::<f32>()
                    })
                    .sum();
                let spare = (area.width() - total) / 2.0;
                let mut x = origin.x + spare.max(4.0);
                origin.x = x - 4.0;
                for group in list {
                    let start = x;
                    x += 6.0;
                    let (small, lone) = stacks(&group);
                    let big = |ui: &mut Ui, this: &mut Self, x: &mut f32, item: &Item| {
                        let rect = Rect::from_min_size(pos2(*x, origin.y + 6.0), vec2(62.0, 84.0));
                        let enabled = item.act != Act::Soon;
                        let active = this.item_active(item);
                        let response = big_button(ui, rect, item, active, enabled);
                        this.favorite_menu(&response, tab, item);
                        this.item_response(&response, item);
                        *x += 64.0;
                    };
                    for item in &group.big {
                        big(ui, self, &mut x, item);
                    }
                    let widths = columns(ui, &group);
                    for (column, &width) in small.chunks(group.rows).zip(&widths) {
                        for (row, item) in column.iter().enumerate() {
                            let rect = Rect::from_min_size(
                                pos2(x, origin.y + 6.0 + row as f32 * 28.0),
                                vec2(width, 27.0),
                            );
                            let enabled = item.act != Act::Soon;
                            let active = self.item_active(item);
                            let response = row_button(ui, rect, item, item.label, active, enabled);
                            self.favorite_menu(&response, tab, item);
                            self.item_response(&response, item);
                        }
                        x += width + 4.0;
                    }
                    if let Some(item) = lone {
                        big(ui, self, &mut x, item);
                    }
                    x += 4.0;
                    ui.painter().text(
                        pos2((start + x) / 2.0, origin.y + 101.0),
                        Align2::CENTER_CENTER,
                        group.title,
                        theme::body(10.5),
                        color(t.text_2),
                    );
                    ui.painter().vline(
                        x,
                        origin.y + 8.0..=origin.y + 104.0,
                        Stroke::new(1.0, color(t.line)),
                    );
                    x += 2.0;
                }
                ui.allocate_space(vec2(x - origin.x, BODY_HEIGHT - 2.0));
            });
    }

    fn compact_row(&mut self, ui: &mut Ui, area: Rect) {
        let t = palette(ui.ctx());
        let tab = self.ribbon_tab();
        ui.painter()
            .hline(area.x_range(), area.top(), Stroke::new(1.0, color(t.line)));
        let list = groups_for(self.mode, tab);
        let mut x = area.left() + tokens::SPACE_3;
        let mut anchors = Vec::new();
        for (index, group) in list.iter().enumerate() {
            let width = text_width(ui, group.title, 12.5) + 56.0;
            let rect = Rect::from_min_size(pos2(x, area.top() + 4.0), vec2(width, 28.0));
            let name = format!("Kelompok {}", group.title);
            let response = ui.interact(
                rect,
                ui.scope_id().with(("kelompok", index)),
                Sense::click(),
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
            let opened = self.ribbon.open == Some(index);
            let tint = surface(ui, rect, &response, opened, true);
            icon_at(
                ui,
                group.icon,
                pos2(rect.left() + 15.0, rect.center().y),
                16.0,
                tint,
            );
            ui.painter().text(
                pos2(rect.left() + 28.0, rect.center().y),
                Align2::LEFT_CENTER,
                group.title,
                theme::body(12.5),
                tint,
            );
            icon_at(
                ui,
                Icon::Chevron,
                pos2(rect.right() - 13.0, rect.center().y),
                12.0,
                tint,
            );
            if response.clicked() {
                self.ribbon.open = (!opened).then_some(index);
            }
            anchors.push(rect);
            x += width + 6.0;
        }
        // Alat aktif ditulis agar tidak terlupa.
        let tool = self.drawing.tool;
        let key = list
            .iter()
            .flat_map(Group::items)
            .find(|i| self.item_active(i) && matches!(i.act, Act::Do(a) if a != Action::Deduct))
            .map_or("", |i| match i.act {
                Act::Do(action) => shortcut(action),
                _ => "",
            });
        let active = if key.is_empty() {
            format!("Aktif: {}", tool.label())
        } else {
            format!("Aktif: {} ({key})", tool.label())
        };
        ui.painter().text(
            pos2(area.right() - tokens::SPACE_4, area.center().y),
            Align2::RIGHT_CENTER,
            active,
            theme::body(12.0),
            color(t.text_2),
        );
        if let Some(index) = self.ribbon.open
            && let Some(group) = list.get(index)
            && let Some(anchor) = anchors.get(index)
        {
            self.flyout_list(ui.ctx(), tab, group, *anchor);
        }
    }

    fn flyout_list(&mut self, ctx: &egui::Context, tab: Tab, group: &Group, anchor: Rect) {
        let t = palette(ctx);
        let menu = egui::Area::new(egui::Id::unique("flyout-ribbon"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor.left_bottom() + vec2(0.0, 6.0))
            .constrain(true)
            .show(ctx, |ui| {
                crate::shell::floating(ui).show(ui, |ui| {
                    ui.set_width(230.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(group.title).font(theme::strong(tokens::FONT_BODY)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let hint = if self.ribbon.pinned {
                                "Lepas sematan"
                            } else {
                                "Sematkan"
                            };
                            let pinned = self.ribbon.pinned;
                            if icons::sized_button(ui, 24.0, Icon::Pin, hint, pinned, true)
                                .clicked()
                            {
                                self.ribbon.pinned = !pinned;
                            }
                        });
                    });
                    let mut ran = false;
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for item in group.items() {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(230.0, 30.0), Sense::hover());
                                let enabled = item.act != Act::Soon;
                                let active = self.item_active(item);
                                let response =
                                    row_button(ui, rect, item, item.label, active, enabled);
                                if let Act::Do(action) = item.act {
                                    ui.painter().text(
                                        pos2(rect.right() - 8.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        shortcut(action),
                                        theme::body(11.0),
                                        color(t.text_2),
                                    );
                                }
                                self.favorite_menu(&response, tab, item);
                                ran |= self.item_response(&response, item);
                            }
                        });
                    if ran && !self.ribbon.pinned {
                        self.ribbon.open = None;
                    }
                });
            })
            .response
            .rect;
        // Klik di luar menutup, kecuali disematkan atau sedang membuka daftar lanjutan.
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !menu.contains(p) && !anchor.contains(p))
        });
        if outside && !self.ribbon.pinned && !egui::Popup::is_any_open(ctx) {
            self.ribbon.open = None;
        }
    }

    /// Simpan, Urungkan, Ulangi, alat pilihan pengguna, dan panah pengaturnya.
    /// `labelled` untuk baris di bawah ribbon.
    pub(crate) fn quick_access(&mut self, ui: &mut Ui, labelled: bool) {
        let project = self.project.as_ref();
        let undo = project.is_some_and(|p| p.can_undo())
            || !self.drawing.points.is_empty()
            || !self.page_history.is_empty();
        let redo = project.is_some_and(|p| p.can_redo());
        let can = project.is_some();
        let mut entries = vec![
            (Icon::Save, "Simpan".to_owned(), None, can),
            (Icon::Undo, "Urungkan".to_owned(), None, undo),
            (Icon::Redo, "Ulangi".to_owned(), None, redo),
        ];
        for key in &self.ribbon.settings.favorites {
            if let Some(item) = find_favorite(self.mode, key) {
                let enabled = item.act != Act::Soon;
                entries.push((item.icon, item.label.to_owned(), Some(item), enabled));
            }
        }
        // Di bar judul susunannya dari kanan ke kiri.
        let order: Vec<usize> = if labelled {
            (0..entries.len()).collect()
        } else {
            self.quick_menu(ui);
            (0..entries.len()).rev().collect()
        };
        for i in order {
            let (icon, label, favorite, enabled) = &entries[i];
            let name = if favorite.is_some() {
                format!("Cepat: {label}")
            } else {
                label.clone()
            };
            let active = favorite.is_some_and(|f| self.item_active(&f));
            let width = if labelled {
                text_width(ui, label, 12.0) + 36.0
            } else {
                28.0
            };
            let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
            let response = ui.interact(rect, ui.scope_id().with(("cepat", i)), sense(*enabled));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, *enabled, name.clone())
            });
            let tint = surface(ui, rect, &response, active, *enabled);
            if labelled {
                icon_at(
                    ui,
                    *icon,
                    pos2(rect.left() + 14.0, rect.center().y),
                    16.0,
                    tint,
                );
                ui.painter().text(
                    pos2(rect.left() + 28.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    theme::body(12.0),
                    tint,
                );
            } else {
                icon_at(ui, *icon, rect.center(), 17.0, tint);
            }
            match favorite {
                Some(item) => {
                    let item = *item;
                    self.item_response(&response, &item);
                }
                None if response.clicked() => match i {
                    0 => {
                        self.save(false);
                    }
                    1 => self.undo(),
                    _ => self.redo(),
                },
                None => {}
            }
            if !labelled {
                response.on_hover_text(label);
            }
        }
        if labelled {
            self.quick_menu(ui);
        }
    }

    fn quick_menu(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Sesuaikan akses cepat")
        });
        let tint = surface(ui, rect, &response, false, true);
        icon_at(ui, Icon::Chevron, rect.center(), 13.0, tint);
        egui::Popup::menu(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(240.0);
                ui.label(
                    egui::RichText::new("Sesuaikan akses cepat")
                        .font(theme::strong(tokens::FONT_BODY)),
                );
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        // Alat tab yang sedang dibuka lebih dulu.
                        let mode = self.mode;
                        let current = self.ribbon_tab();
                        let mut order: Vec<Tab> = match mode {
                            Mode::Engineering => vec![Tab::Takeoff, Tab::Progress],
                            _ => tabs(mode).iter().map(|t| t.0).collect(),
                        };
                        order.sort_by_key(|&t| t != current);
                        let mut listed = std::collections::BTreeSet::new();
                        for tab in order {
                            ui.label(
                                egui::RichText::new(tab_name(mode, tab))
                                    .color(color(palette(ui.ctx()).text_2)),
                            );
                            for group in groups_for(mode, tab) {
                                // Pilih dan Geser tidak perlu dijadikan favorit.
                                if group.title == "Pilih" {
                                    continue;
                                }
                                for item in group.items() {
                                    if !matches!(item.act, Act::Do(_)) || !listed.insert(item.label)
                                    {
                                        continue;
                                    }
                                    let key = favorite_key(mode, tab, item);
                                    let mut on = self.ribbon.settings.favorites.contains(&key);
                                    if ui.checkbox(&mut on, item.label).changed() {
                                        self.ribbon.toggle_favorite(&key);
                                    }
                                }
                            }
                        }
                    });
                ui.separator();
                let mut below = self.ribbon.settings.quick_below;
                if ui
                    .checkbox(&mut below, "Tampilkan di bawah ribbon")
                    .changed()
                {
                    self.ribbon.settings.quick_below = below;
                    self.ribbon.save();
                }
                ui.label(
                    egui::RichText::new("Atau klik kanan alat di ribbon.")
                        .color(color(palette(ui.ctx()).text_2))
                        .size(tokens::FONT_CAPTION),
                );
            });
    }

    pub(crate) fn copy_takeoff_table(&mut self, ctx: &egui::Context) {
        let has_items = self
            .project
            .as_ref()
            .is_some_and(|p| !p.takeoff.data.items.is_empty());
        if has_items {
            ctx.copy_text(self.table());
            self.toast("Tabel disalin".into(), false);
        } else {
            self.toast("Belum ada item takeoff".into(), false);
        }
    }

    pub(crate) fn mark_tool_selected(&self) -> bool {
        matches!(self.drawing.tool, Tool::Mark(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [Mode; 3] = [Mode::Read, Mode::Edit, Mode::Engineering];

    #[test]
    fn favorites_start_empty_and_keys_resolve() {
        assert!(Settings::default().favorites.is_empty());
        for mode in MODES {
            for &(tab, _) in tabs(mode) {
                for group in groups_for(mode, tab) {
                    for item in group.items() {
                        let key = favorite_key(mode, tab, item);
                        let found = find_favorite(mode, &key).expect(item.label);
                        assert_eq!(found.label, item.label);
                    }
                }
            }
        }
        assert!(find_favorite(Mode::Engineering, "Takeoff/Tidak ada").is_none());
        assert!(find_favorite(Mode::Read, "Takeoff/Garis").is_none());
        assert!(find_favorite(Mode::Engineering, "Edit:Beranda/Gabung").is_none());
    }

    #[test]
    fn labels_are_unique_inside_a_tab() {
        for mode in MODES {
            for &(tab, name) in tabs(mode) {
                let groups = groups_for(mode, tab);
                assert!(!groups.is_empty(), "{name} kosong");
                let mut seen = std::collections::BTreeSet::new();
                for group in &groups {
                    for item in group.items() {
                        assert!(seen.insert(item.label), "{name}: {}", item.label);
                    }
                }
            }
        }
    }

    #[test]
    fn read_mode_starts_collapsed() {
        let mut ribbon = Ribbon::default();
        assert!(ribbon.collapsed(Mode::Read) && !ribbon.collapsed(Mode::Engineering));
        ribbon.toggle_collapsed(Mode::Read);
        assert!(!ribbon.collapsed(Mode::Read) && !ribbon.collapsed(Mode::Edit));
        ribbon.toggle_collapsed(Mode::Edit);
        assert!(ribbon.collapsed(Mode::Edit) && ribbon.collapsed(Mode::Engineering));
        assert!(!ribbon.collapsed(Mode::Read), "pilihan mode Baca terpisah");
    }
}

#[cfg(test)]
mod stack_tests {
    use super::*;

    #[test]
    fn no_small_button_stands_alone() {
        for tab in [
            Tab::Home,
            Tab::Takeoff,
            Tab::Progress,
            Tab::Markup,
            Tab::Report,
        ] {
            for group in groups(tab) {
                let (small, lone) = stacks(&group);
                assert!(
                    small.chunks(group.rows).all(|c| c.len() > 1),
                    "{}",
                    group.title
                );
                assert_eq!(small.len() + usize::from(lone.is_some()), group.small.len());
            }
        }
    }
}
