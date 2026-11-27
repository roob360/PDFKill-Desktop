//! Dock alat di kiri dan flyout per kelompok. Susunan sesuai `desain/README.md`.
//! Alat tanpa `Action` belum diporting dan tampil redup.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::measure::Tool as Active;
use crate::progress::MarkTool;
use crate::report::Report;
use crate::sidebar;
use crate::takeoff::DimKind;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::{Mode, PanelTab, Viewer};

pub const DOCK_WIDTH: f32 = 68.0;
const PINNED_WIDTH: f32 = 242.0;
const GAP: f32 = 12.0;
const ROW: f32 = 32.0;
const COLUMN: f32 = 226.0;
/// Jumlah baris per kolom pada flyout yang tidak disematkan.
const ROWS_PER_COLUMN: usize = 10;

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
    GiveDate,
    ActiveStage,
    Radius,
    Ratio,
    Project,
    Fullscreen,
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

/// Empat alat favorit bawaan tiap mode.
fn favourites(mode: Mode) -> &'static [Tool] {
    match mode {
        Mode::Read => tools![
            Text "Teks",
            Speaker "Suara",
            RotateRight "Putar",
            ZoomArea "Zoom",
        ],
        Mode::Edit => tools![
            Text "Teks",
            Highlight "Sorot",
            Sign "TTD",
            Crop "Pangkas",
        ],
        Mode::Engineering => tools![
            Linear "Garis" => Linear,
            Area "Luas" => Area,
            Count "Hitung" => Count,
            Deduct "Deduct" => Deduct,
        ],
    }
}

fn panel(ui: &Ui, margin: i8) -> Frame {
    let t = palette(ui.ctx());
    Frame::new()
        .fill(color(t.surface))
        .stroke(Stroke::new(1.0, color(t.line)))
        .corner_radius(CornerRadius::same(tokens::RADIUS_LG as u8))
        .shadow(theme::shadow())
        .inner_margin(Margin::same(margin))
}

/// Tombol dock: ikon di atas, label di bawah.
fn dock_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let t = palette(ui.ctx());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(56.0, 42.0), sense);
    let (fill, tint) = if active {
        (color(t.accent), color(t.on_accent))
    } else if enabled && response.hovered() {
        (color(t.hover), color(t.text))
    } else if enabled {
        (Color32::TRANSPARENT, color(t.text))
    } else {
        (Color32::TRANSPARENT, color(t.text_2).gamma_multiply(0.55))
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    ui.painter().rect_filled(rect, tokens::RADIUS_CONTROL, fill);
    let at = Rect::from_center_size(pos2(rect.center().x, rect.top() + 15.0), Vec2::splat(20.0));
    icons::paint(ui, icon, at, 19.0, tint);
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 9.0),
        Align2::CENTER_CENTER,
        label,
        theme::body(tokens::FONT_CAPTION),
        tint,
    );
    if enabled {
        response
    } else {
        response.on_hover_text(format!("{label}: belum tersedia di versi Rust"))
    }
}

/// Baris alat di flyout. `true` bila diklik.
fn tool_row(ui: &mut Ui, tool: &Tool, active: bool) -> bool {
    let t = palette(ui.ctx());
    let enabled = tool.action.is_some();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(COLUMN, ROW), sense);
    let fill = if active {
        color(t.accent_soft)
    } else if enabled && response.hovered() {
        color(t.hover)
    } else {
        Color32::TRANSPARENT
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tool.label));
    ui.painter().rect_filled(rect, tokens::RADIUS_CONTROL, fill);
    let tint = if enabled {
        color(t.text)
    } else {
        color(t.text_2).gamma_multiply(0.6)
    };
    let at = Rect::from_min_size(rect.min + vec2(10.0, 6.0), Vec2::splat(20.0));
    icons::paint(ui, tool.icon, at, 18.0, tint);
    ui.painter().text(
        pos2(rect.min.x + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        tool.label,
        theme::body(tokens::FONT_BODY),
        tint,
    );
    if !enabled {
        response.on_hover_text("Belum tersedia di versi Rust");
        return false;
    }
    response.clicked()
}

/// Area gulir hanya bila isi tidak muat. Di dalam `Area`, area gulir memakai ukuran
/// bingkai sebelumnya, sehingga dock yang bertambah tinggi akan terpotong.
fn fit_or_scroll(ui: &mut Ui, needed: f32, available: f32, content: impl FnOnce(&mut Ui)) {
    if needed <= available {
        content(ui);
    } else {
        egui::ScrollArea::vertical()
            .max_height(available)
            .min_scrolled_height(available)
            .show(ui, content);
    }
}

fn separator(ui: &mut Ui) {
    let t = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(56.0, 5.0), Sense::hover());
    ui.painter().hline(
        rect.center().x - 20.0..=rect.center().x + 20.0,
        rect.center().y,
        Stroke::new(1.0, color(t.line)),
    );
}

impl Viewer {
    /// Lebar kiri kanvas yang tertutup dock (dan flyout yang disematkan);
    /// halaman dipusatkan di sisa ruangnya.
    pub(crate) fn left_inset(&self) -> f32 {
        // Engineering memakai ribbon: yang menutupi kiri hanya panel lembar.
        if self.mode == Mode::Engineering {
            return if self.sidebar.shown {
                self.dock_left()
            } else {
                tokens::SPACE_4
            };
        }
        let dock = self.dock_left() + DOCK_WIDTH + GAP;
        if self.pinned && self.flyout.is_some() {
            dock + PINNED_WIDTH + GAP
        } else {
            dock
        }
    }

    /// Jarak dock dari tepi kiri kanvas; di sebelah panel lembar bila tampil.
    fn dock_left(&self) -> f32 {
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
            Action::GiveDate => self.ask_date(),
            Action::ActiveStage => {
                self.show_tab(PanelTab::Progress);
                self.toggle_active();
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

    pub(crate) fn dock(&mut self, ui: &mut Ui, canvas: Rect) {
        let ctx = ui.ctx().clone();
        let origin = canvas.min + vec2(self.dock_left(), tokens::SPACE_4);
        let height = (canvas.height() - 2.0 * tokens::SPACE_4 - 12.0).max(100.0);
        let dock = egui::Area::new(egui::Id::unique("dock"))
            .order(egui::Order::Middle)
            .fixed_pos(origin)
            .show(&ctx, |ui| {
                panel(ui, 6).show(ui, |ui| {
                    ui.set_width(56.0);
                    fit_or_scroll(ui, self.dock_height(), height, |ui| self.dock_items(ui));
                });
            })
            .response
            .rect;

        let Some(group) = self.flyout.and_then(|i| groups(self.mode).get(i)) else {
            return;
        };
        let flyout = egui::Area::new(egui::Id::unique("flyout"))
            .order(egui::Order::Middle)
            .fixed_pos(pos2(dock.right() + GAP, origin.y))
            .show(&ctx, |ui| {
                panel(ui, 8).show(ui, |ui| self.flyout_content(ui, group, height));
            })
            .response
            .rect;

        // Flyout biasa tertutup bila klik di luar dock dan flyout.
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !dock.contains(p) && !flyout.contains(p))
        });
        if outside && !self.pinned {
            self.flyout = None;
        }
    }

    /// Tinggi isi dock: tombol, tiga pemisah, dan baris urungkan.
    fn dock_height(&self) -> f32 {
        let buttons = 2 + favourites(self.mode).len() + groups(self.mode).len();
        buttons as f32 * 44.0 + 4.0 * 7.0 + 28.0
    }

    fn dock_items(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.y = 2.0;
        for (icon, label, action) in [
            (Icon::Select, "Pilih", Action::Select),
            (Icon::Hand, "Geser", Action::Hand),
        ] {
            if dock_button(ui, icon, label, self.is_active(Some(action)), true).clicked() {
                self.run(&ctx, action);
            }
        }
        separator(ui);
        for tool in favourites(self.mode) {
            let active = self.is_active(tool.action);
            if dock_button(ui, tool.icon, tool.label, active, tool.action.is_some()).clicked()
                && let Some(action) = tool.action
            {
                self.run(&ctx, action);
            }
        }
        separator(ui);
        for (index, group) in groups(self.mode).iter().enumerate() {
            let open = self.flyout == Some(index);
            if dock_button(ui, group.icon, group.label, open, true).clicked() {
                self.flyout = (!open).then_some(index);
                if !open && group.label == "Progres" {
                    self.show_tab(PanelTab::Progress);
                }
            }
        }
        separator(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let project = self.project.as_ref();
            let undo = project.is_some_and(|p| p.can_undo()) || !self.drawing.points.is_empty();
            let redo = project.is_some_and(|p| p.can_redo());
            let side = 28.0;
            if icons::sized_button(ui, side, Icon::Undo, "Urungkan (Ctrl+Z)", false, undo).clicked()
            {
                self.undo();
            }
            if icons::sized_button(ui, side, Icon::Redo, "Ulangi (Ctrl+Y)", false, redo).clicked() {
                self.redo();
            }
        });
    }

    fn flyout_content(&mut self, ui: &mut Ui, group: &'static Group, height: f32) {
        let ctx = ui.ctx().clone();
        let columns: Vec<&[Tool]> = if self.pinned {
            vec![group.tools]
        } else {
            group.tools.chunks(ROWS_PER_COLUMN).collect()
        };
        let width = columns.len() as f32 * COLUMN + (columns.len() - 1) as f32 * 4.0;
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.add_space(tokens::SPACE_2);
            ui.label(egui::RichText::new(group.label).font(theme::strong(tokens::FONT_HEADING)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let hint = if self.pinned {
                    "Lepas sematan"
                } else {
                    "Sematkan"
                };
                if icons::button(ui, Icon::Pin, hint, self.pinned, true).clicked() {
                    self.pinned = !self.pinned;
                }
            });
        });
        let rows = columns.iter().map(|c| c.len()).max().unwrap_or(0);
        fit_or_scroll(ui, rows as f32 * (ROW + 2.0), height - 48.0, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for column in columns {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for tool in column {
                            if tool_row(ui, tool, self.is_active(tool.action))
                                && let Some(action) = tool.action
                            {
                                self.run(&ctx, action);
                                if !self.pinned {
                                    self.flyout = None;
                                }
                            }
                        }
                    });
                }
            });
        });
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
        for mode in [Mode::Read, Mode::Edit, Mode::Engineering] {
            assert_eq!(favourites(mode).len(), 4);
        }
    }
}
