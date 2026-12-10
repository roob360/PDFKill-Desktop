//! Kanvas: gulir menerus, geser, zoom; hanya bagian terlihat yang dirender.
//! Ctrl+F cari teks (Enter = berikutnya, Esc = tutup). F9 snap, tahan Alt untuk mematikan sesaat.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::SystemTime;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use hayro::kurbo;

use crate::app_extra::{AppForm, DragTool};
use crate::background::Task;
use crate::control;
use crate::doc_tools::DocForm;
use crate::mapping_view::MappingState;
use crate::markup_view::MarkupState;
use crate::measure::{Drawing, Projection, Tool};
use crate::motion;
use crate::panel::{Dialogs, Toast};
use crate::progress_tools::ProgressForm;
use crate::progress_view::ProgressView;
use crate::project::{self, Opened};
use crate::recovery;
use crate::render::Region;
use crate::report_tools::ReportForm;
use crate::revision;
use crate::ribbon::Ribbon;
use crate::sidebar::Sidebar;
use crate::snap::{Kind, SnapIndex};
use crate::takeoff_tools::TakeoffState;
use crate::theme::{self, color, palette};
use crate::timing;
use crate::worker::{self, Job, Reply, Request};

const GAP: f64 = 12.0;
/// Jeda setelah zoom berubah sebelum render ulang tajam.
const SETTLE: Duration = Duration::from_millis(150);
/// Lebihan render di tiap sisi (piksel) agar geser kecil tidak kosong.
const MARGIN: f64 = 256.0;
const MAX_SIDE: f64 = 8192.0;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Read,
    Edit,
    Engineering,
}

/// Tindakan yang menunggu jawaban "simpan perubahan?".
pub(crate) enum Pending {
    Close,
    Open(PathBuf),
    Quit,
}

/// Isi panel kanan di mode Engineering.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum PanelTab {
    #[default]
    Takeoff,
    Progress,
    /// Mapping uji.
    Test,
}

#[derive(Default)]
pub(crate) struct Find {
    pub(crate) open: bool,
    pub(crate) focus: bool,
    pub(crate) query: String,
    /// Kata dari permintaan yang sedang berlaku.
    searched: String,
    id: u64,
    page: usize,
    rects: Vec<kurbo::Rect>,
    current: usize,
    pub(crate) message: String,
}

/// Bentuk dan warna penanda sesuai `desain/README.md`.
pub(crate) fn marker(painter: &egui::Painter, at: Pos2, kind: Kind) {
    let r = 6.0;
    let p = |x: f32, y: f32| at + vec2(x, y);
    let (color, lines) = match kind {
        Kind::Vertex => (
            Color32::from_rgb(0x30, 0xD1, 0x58),
            vec![vec![p(-r, -r), p(r, -r), p(r, r), p(-r, r), p(-r, -r)]],
        ),
        Kind::Cross => (
            Color32::from_rgb(0xFF, 0x45, 0x3A),
            vec![vec![p(-r, -r), p(r, r)], vec![p(-r, r), p(r, -r)]],
        ),
        Kind::Mid => (
            Color32::from_rgb(0x0A, 0x84, 0xFF),
            vec![vec![p(0.0, -r), p(r, r), p(-r, r), p(0.0, -r)]],
        ),
        Kind::Edge => (
            Color32::from_rgb(0xFF, 0x9F, 0x0A),
            vec![vec![
                p(0.0, -r),
                p(r, 0.0),
                p(0.0, r),
                p(-r, 0.0),
                p(0.0, -r),
            ]],
        ),
    };
    for line in lines {
        painter.add(egui::Shape::line(line, Stroke::new(2.0, color)));
    }
}

struct Tile {
    job: Job,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
}

/// Halaman, dua sudut kotak contoh, area pindai.
pub(crate) type FindRequest = (usize, [f64; 2], [f64; 2], Option<Vec<[f64; 2]>>);

pub struct Viewer {
    requests: Sender<Request>,
    replies: Receiver<Reply>,
    pub(crate) name: String,
    pub(crate) project: Option<Opened>,
    pub(crate) tab: PanelTab,
    pub(crate) marks: ProgressView,
    pub(crate) ribbon: Ribbon,
    pub(crate) drawing: Drawing,
    pub(crate) loupe: crate::measure::Loupe,
    pub(crate) dialogs: Dialogs,
    pub(crate) takeoff_state: TakeoffState,
    pub(crate) progress_form: Option<ProgressForm>,
    pub(crate) report_form: Option<ReportForm>,
    pub(crate) app_form: Option<AppForm>,
    pub(crate) doc_form: Option<DocForm>,
    pub(crate) markup_state: MarkupState,
    /// Tekstur gambar tanda tangan per id markup.
    pub(crate) sign_textures:
        std::cell::RefCell<std::collections::HashMap<u64, eframe::egui::TextureHandle>>,
    pub(crate) task: Option<Task>,
    pub(crate) ocr_slot: crate::ocr_view::Slot,
    pub(crate) ocr_review: Option<crate::ocr_view::Review>,
    pub(crate) grid_review: Option<crate::grid_view::GridReview>,
    pub(crate) grid_slot: crate::grid_view::Slot,
    pub(crate) layers: Option<crate::layers::Layers>,
    pub(crate) comments: Option<crate::comments::Comments>,
    pub(crate) text_edit: Option<crate::text_edit_view::TextEditState>,
    pub(crate) find_replace: Option<crate::text_edit_view::FindReplace>,
    /// Layer yang disembunyikan di tampilan (None = bawaan dokumen).
    pub(crate) layer_hidden: Option<Vec<lopdf::ObjectId>>,
    /// Putaran tampilan searah jarum jam, kelipatan 90 derajat (0 sampai 3).
    pub(crate) view_turn: u8,
    /// Bukaan ulang untuk ganti layer: jangan pas-kan ulang tampilan.
    pub(crate) keep_view: bool,
    pub(crate) sheet_slot: crate::sheets_view::Slot,
    pub(crate) sheet_form: Option<crate::sheets_view::SheetForm>,
    pub(crate) xref_on: bool,
    pub(crate) xref: HashMap<usize, Vec<crate::xref_view::Ref>>,
    pub(crate) zone_slot: crate::zones::Slot,
    pub(crate) zone_form: Option<crate::zones::ZoneForm>,
    #[cfg(windows)]
    pub(crate) vector_slot: crate::vector_view::Slot,
    pub(crate) tag_slot: crate::tag_view::Slot,
    pub(crate) find_slot: crate::detect_log::Slot,
    pub(crate) learn_slot: crate::detect_log::LearnSlot,
    /// Alat yang huruf pintasannya sedang diubah di dialog Pintasan.
    pub(crate) key_capture: Option<usize>,
    /// Ukuran revisi yang terbawa ke area berubah: (halaman, titik pertama). Hanya sesi ini.
    pub(crate) revision_flags: Vec<(usize, [f64; 2])>,
    pub(crate) find_request: Option<FindRequest>,
    pub(crate) find_flow: Option<crate::find_flow::FindFlow>,
    /// Area pindai per halaman untuk alat Otomatis (sesi ini).
    pub(crate) find_areas: std::collections::HashMap<usize, Vec<[f64; 2]>>,
    pub(crate) tag_review: Option<crate::tag_view::TagReview>,
    pub(crate) tag_settings: crate::tag_view::TagSettings,
    pub(crate) tag_form: Option<crate::tag_view::TagForm>,
    pub(crate) text_marks: Vec<crate::text_marks::TextMark>,
    /// Pilihan teks mengikuti aliran (halaman, kotak baris); hilang saat klik berikutnya.
    /// Gambar di titik klik kanan terakhir (halaman, kotak).
    pub(crate) image_hit: Option<(usize, [f64; 4])>,
    /// Kotak teks, gambar, atau tautan yang sedang ditempatkan di halaman.
    pub(crate) placement: Option<crate::placement::Placement>,
    pub(crate) text_pick: Option<(usize, Vec<[f64; 4]>)>,
    /// Berkas lain yang ditumpuk di atas halaman.
    pub(crate) overlay: Option<Box<revision::Stack>>,
    pub(crate) mapping_state: MappingState,
    pub(crate) drag_tool: Option<DragTool>,
    pub(crate) drag_from: Option<Pos2>,
    /// Titik terakhir yang sorotan pilih teksnya diminta, agar tidak membanjiri pekerja.
    pub(crate) flow_asked: Option<Pos2>,
    /// Ribbon dan panel disembunyikan.
    pub(crate) focus_mode: bool,
    /// Golongan lebar jendela: 2 = >= 1366, 1 = >= 1100, 0 = lebih sempit; 255 = belum diukur.
    pub(crate) band: u8,
    /// Baca dan Edit: tampil per halaman, bukan gulir terus (tidak diingat).
    pub(crate) paged: bool,
    /// Posisi (halaman, zoom) yang dipulihkan sesudah halaman dipaskan.
    pub(crate) resume: Option<(usize, f64)>,
    /// Dokumen sebelum tiap operasi halaman di panel; Ctrl+Z mengembalikannya sesudah
    /// langkah takeoff, progres, dan markup habis.
    pub(crate) page_history: Vec<crate::project::Opened>,
    pub(crate) page_grid: Option<crate::page_grid::PageGrid>,
    /// Server kendali luar; `None` bila tidak diminta.
    pub(crate) control: Option<control::Server>,
    pub(crate) toast: Option<Toast>,
    /// Berkas yang diminta dibuka di tab baru; diambil oleh `Workspace`.
    pub(crate) new_tab_request: Option<PathBuf>,
    pub(crate) right_panel: bool,
    pub(crate) pending: Option<Pending>,
    /// Jendela boleh ditutup tanpa bertanya lagi.
    quitting: bool,
    /// Daftar tab dan tab aktif; diisi `Workspace` tiap bingkai.
    pub(crate) tab_strip: Vec<crate::workspace::TabInfo>,
    pub(crate) tab_active: usize,
    /// Permintaan tab dari bilah judul, diambil `Workspace` sesudah bingkai.
    pub(crate) tab_action: Option<crate::workspace::TabAction>,
    /// Dokumen baru saja ditutup (tab ikut ditutup bila ada tab lain).
    pub(crate) just_closed: bool,
    /// Folder salinan pemulihan; `None` mematikannya.
    pub(crate) recovery_folder: Option<PathBuf>,
    /// Salinan yang ditemukan saat berkas dibuka, menunggu jawaban.
    pub(crate) recoverable: Option<recovery::Entry>,
    /// Revisi yang sudah punya salinan pemulihan.
    recorded: Option<u64>,
    /// Alamat byte PDF yang salinannya sudah ditulis.
    recorded_pdf: Option<usize>,
    pub(crate) sidebar: Sidebar,
    /// Ukuran kanvas bingkai terakhir.
    view: Vec2,
    /// Letak kanvas bingkai terakhir.
    pub(crate) canvas_rect: Rect,
    /// Khusus pengukuran (`PDFKILL_LEBAR`): halaman pertama dibuka selebar ini dalam titik layar,
    /// agar sebanding dengan aplikasi lama.
    open_width: Option<f32>,
    /// Tahap pencatatan waktu mulai.
    startup: u8,
    /// Halaman masih pas jendela; ikut disesuaikan bila ruang berubah.
    fitted: bool,
    /// Lebar dan tinggi ruang halaman bingkai terakhir.
    room: (f32, f32),
    pub(crate) sizes: Vec<(f32, f32)>,
    pub(crate) tops: Vec<f64>,
    tiles: HashMap<usize, Tile>,
    /// Titik dokumen yang ada di tengah kanvas.
    pub(crate) center: (f64, f64),
    /// Titik layar per satuan PDF.
    pub(crate) zoom: f64,
    pub(crate) fit_pending: bool,
    zoomed_at: Instant,
    sent: Vec<Job>,
    pub(crate) error: Option<String>,
    opened_at: Option<Instant>,
    pub(crate) read_ms: Option<Duration>,
    pub(crate) first_page: Option<Duration>,
    pub(crate) last_render: Option<Duration>,
    pub(crate) mode: Mode,
    pub(crate) about: bool,
    pub(crate) diagnostics: bool,
    document: u64,
    pub(crate) snap_on: bool,
    pub(crate) ortho_on: bool,
    pub(crate) polar_on: bool,
    pub(crate) snaps: HashMap<usize, Arc<SnapIndex>>,
    pub(crate) analyzing: Option<usize>,
    pub(crate) find: Find,
}

/// Pesan buka berkas yang bisa dimengerti; galat teknis pustaka PDF ("Invalid") bukan untuk pengguna.
fn open_error(error: &str) -> String {
    match error.trim() {
        "Invalid" | "" => "Gagal membuka: berkas ini bukan PDF yang sah atau rusak.".into(),
        other => format!("Gagal membuka: {other}"),
    }
}

impl Viewer {
    pub fn new(ctx: egui::Context, file: Option<PathBuf>) -> Self {
        let mut ribbon = Ribbon::load();
        ribbon.other = Some(crate::ribbon::Tab::Home);
        let mut sidebar = Sidebar::new(
            std::env::var_os("PDFKILL_PANEL").is_some() || !ribbon.settings.sidebar_closed,
        );
        sidebar.tab = crate::sidebar::Tab::from_index(ribbon.settings.sidebar_tab);
        theme::set_preference(&ctx, ribbon.settings.theme);
        motion::apply(&ctx, ribbon.settings.reduce_motion);
        let (requests, replies) = worker::spawn(ctx);
        let right_panel = !ribbon.settings.panel_closed;
        let mut viewer = Self {
            requests,
            replies,
            name: String::new(),
            project: None,
            tab: PanelTab::default(),
            marks: ProgressView::default(),
            ribbon,
            drawing: Drawing::default(),
            loupe: Default::default(),
            dialogs: Dialogs::default(),
            takeoff_state: TakeoffState::default(),
            progress_form: None,
            report_form: None,
            app_form: None,
            doc_form: None,
            markup_state: MarkupState::default(),
            sign_textures: Default::default(),
            task: None,
            ocr_slot: Default::default(),
            ocr_review: None,
            grid_review: None,
            grid_slot: Default::default(),
            layers: None,
            comments: None,
            text_edit: None,
            find_replace: None,
            layer_hidden: None,
            view_turn: 0,
            keep_view: false,
            sheet_slot: Default::default(),
            sheet_form: None,
            xref_on: false,
            xref: HashMap::new(),
            zone_slot: Default::default(),
            zone_form: None,
            #[cfg(windows)]
            vector_slot: Default::default(),
            tag_slot: Default::default(),
            find_slot: Default::default(),
            learn_slot: Default::default(),
            key_capture: None,
            revision_flags: Vec::new(),
            find_request: None,
            find_flow: None,
            find_areas: Default::default(),
            tag_review: None,
            tag_settings: Default::default(),
            tag_form: None,
            text_marks: Vec::new(),
            text_pick: None,
            placement: None,
            image_hit: None,
            overlay: None,
            mapping_state: MappingState::default(),
            drag_tool: None,
            drag_from: None,
            flow_asked: None,
            focus_mode: false,
            band: 255,
            paged: false,
            resume: None,
            page_history: Vec::new(),
            page_grid: None,
            control: None,
            toast: None,
            new_tab_request: None,
            right_panel,
            pending: None,
            quitting: false,
            tab_strip: Vec::new(),
            tab_active: 0,
            tab_action: None,
            just_closed: false,
            recovery_folder: recovery::default_folder(),
            recoverable: None,
            recorded: None,
            recorded_pdf: None,
            sidebar,
            view: Vec2::ZERO,
            canvas_rect: Rect::NOTHING,
            fitted: false,
            startup: 0,
            open_width: std::env::var("PDFKILL_LEBAR")
                .ok()
                .and_then(|w| w.parse().ok()),
            room: (0.0, 0.0),
            sizes: Vec::new(),
            tops: Vec::new(),
            tiles: HashMap::new(),
            center: (0.0, 0.0),
            zoom: 1.0,
            fit_pending: false,
            zoomed_at: Instant::now(),
            sent: Vec::new(),
            error: None,
            opened_at: None,
            read_ms: None,
            mode: Mode::Read,
            about: false,
            diagnostics: false,
            first_page: None,
            last_render: None,
            document: 0,
            snap_on: true,
            ortho_on: false,
            polar_on: false,
            snaps: HashMap::new(),
            analyzing: None,
            find: Find::default(),
        };
        if let Some(file) = file {
            viewer.open(file);
        }
        viewer
    }

    pub(crate) fn choose_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF atau proyek PDFKill", &["pdf", "pkp"])
            .pick_file()
        {
            self.request_open(path);
        }
    }

    /// Tampilkan byte lain (mis. layer disembunyikan) tanpa mengubah dokumen di proyek.
    pub(crate) fn redisplay(&mut self, bytes: Vec<u8>) {
        self.keep_view = true;
        self.tiles.clear();
        let _ = self
            .requests
            .send(Request::Open(std::sync::Arc::new(bytes), self.document));
    }

    /// Kosongkan semua yang menyangkut dokumen sekarang.
    fn reset(&mut self) {
        self.remember_position();
        // Dokumen baru selalu dimulai dari Beranda, bukan tab ribbon terakhir.
        self.ribbon.other = Some(crate::ribbon::Tab::Home);
        self.name.clear();
        self.project = None;
        self.tab = PanelTab::default();
        self.marks = ProgressView::default();
        self.drawing = Drawing::default();
        self.dialogs = Dialogs::default();
        self.takeoff_state = TakeoffState::default();
        self.progress_form = None;
        self.report_form = None;
        self.app_form = None;
        self.doc_form = None;
        self.markup_state = MarkupState::default();
        self.overlay = None;
        self.mapping_state = MappingState::default();
        self.drag_tool = None;
        self.drag_from = None;
        self.resume = None;
        self.page_history.clear();
        self.page_grid = None;
        self.toast = None;
        self.layers = None;
        self.comments = None;
        self.text_edit = None;
        self.find_replace = None;
        self.layer_hidden = None;
        self.view_turn = 0;
        self.recoverable = None;
        self.recorded = None;
        self.recorded_pdf = None;
        self.sidebar.reset();
        self.sizes.clear();
        self.tops.clear();
        self.tiles.clear();
        self.sent.clear();
        self.read_ms = None;
        self.first_page = None;
        self.last_render = None;
        self.error = None;
        self.opened_at = None;
        self.document += 1;
        self.snaps.clear();
        self.xref.clear();
        self.analyzing = None;
        self.find = Find {
            id: self.find.id + 1,
            ..Find::default()
        };
        // Area dan alur Cari simbol terikat nomor halaman dokumen lama.
        self.find_areas.clear();
        self.find_flow = None;
    }

    pub(crate) fn open(&mut self, path: PathBuf) {
        self.reset();
        let opened = match Opened::load(&path) {
            Ok(opened) => opened,
            Err(error) => {
                self.error = Some(open_error(&error.to_string()));
                return;
            }
        };
        self.name = file_name(&path);
        // 0 = tetap di mode sekarang.
        self.mode = match self.ribbon.settings.start_mode {
            1 => Mode::Read,
            2 => Mode::Edit,
            3 => Mode::Engineering,
            _ => self.mode,
        };
        if project::is_project(&path) {
            self.mode = Mode::Engineering;
            // Proyek yang isinya progres saja langsung dibuka di tab Progres.
            if opened.takeoff.data.measures.is_empty() && !opened.progress.data.items.is_empty() {
                self.tab = PanelTab::Progress;
            }
        }
        self.opened_at = Some(Instant::now());
        self.center = (0.0, 0.0);
        let _ = self
            .requests
            .send(Request::Open(opened.pdf.clone(), self.document));
        self.recoverable = self
            .recovery_folder
            .as_deref()
            .and_then(|folder| recovery::read(folder, &path));
        self.project = Some(opened);
    }

    /// Buka dokumen yang byte-nya sudah ada di memori.
    pub(crate) fn open_bytes(&mut self, opened: Opened, path: &Path) {
        self.reset();
        self.name = file_name(path);
        self.opened_at = Some(Instant::now());
        self.center = (0.0, 0.0);
        let _ = self
            .requests
            .send(Request::Open(opened.pdf.clone(), self.document));
        self.project = Some(opened);
    }

    pub(crate) fn close(&mut self) {
        self.reset();
        self.just_closed = true;
        let _ = self.requests.send(Request::Close);
    }

    pub(crate) fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Tanya simpan sebelum aplikasi ditutup.
    pub(crate) fn ask_quit(&mut self) {
        self.pending = Some(Pending::Quit);
        self.dialogs.unsaved = true;
    }

    pub(crate) fn dirty(&self) -> bool {
        self.project.as_ref().is_some_and(Opened::dirty)
    }

    /// Buka berkas lain; bertanya dulu bila ada perubahan yang belum disimpan.
    pub(crate) fn request_open(&mut self, path: PathBuf) {
        if self.dirty() {
            self.pending = Some(Pending::Open(path));
            self.dialogs.unsaved = true;
        } else {
            self.open(path);
        }
    }

    pub(crate) fn request_close(&mut self) {
        if self.dirty() {
            self.pending = Some(Pending::Close);
            self.dialogs.unsaved = true;
        } else {
            self.close();
        }
    }

    /// Tulis salinan pemulihan setiap kali takeoff berubah. Berkasnya kecil (tanpa PDF).
    fn record_recovery(&mut self) {
        // Jangan menimpa salinan lama sebelum pengguna menjawab.
        if self.recoverable.is_some() {
            return;
        }
        let (Some(folder), Some(project)) = (&self.recovery_folder, &self.project) else {
            return;
        };
        let revision = project.revision();
        if !project.dirty() || self.recorded == Some(revision) {
            return;
        }
        // PDF bersandi yang sudah diedit tidak disalin terbuka ke disk; datanya pun tidak,
        // karena nomor halamannya sudah mengikuti PDF hasil Edit.
        if project.pdf_changed && project.decrypted {
            return;
        }
        // PDF bisa besar: tulis hanya saat byte-nya berganti, bukan tiap titik baru.
        let bytes = std::sync::Arc::as_ptr(&project.pdf) as usize;
        let copied = if project.pdf_changed && self.recorded_pdf != Some(bytes) {
            recovery::write_pdf(folder, &project.source_path, &project.pdf)
        } else {
            Ok(())
        };
        let entry = recovery::Entry {
            source: project.source_path.clone(),
            written: project::iso_time(SystemTime::now()),
            takeoff: project.takeoff.data.clone(),
            progress: project.progress.data.clone(),
            markup: Some(project.markup.data.clone()),
            testing: Some(project.mapping.data.clone()),
            sheets: Some(project.sheets.clone()),
            pdf: project.pdf_changed,
        };
        let result = copied.and_then(|()| recovery::write(folder, &entry));
        if result.is_ok() && entry.pdf {
            self.recorded_pdf = Some(bytes);
        }
        self.recorded = Some(revision);
        if let Err(error) = result {
            self.toast(format!("Salinan pemulihan gagal: {error}"), false);
        }
    }

    /// Hapus salinan pemulihan dokumen sekarang (sudah disimpan atau sengaja dibuang).
    pub(crate) fn forget_recovery(&mut self) {
        if let (Some(folder), Some(project)) = (&self.recovery_folder, &self.project) {
            recovery::remove(folder, &project.source_path);
        }
        self.recorded = None;
        self.recorded_pdf = None;
    }

    /// Jawaban atas tawaran pemulihan.
    pub(crate) fn answer_recovery(&mut self, restore: bool) {
        let Some(entry) = self.recoverable.take() else {
            return;
        };
        if restore && entry.pdf {
            if let Err(error) = self.restore_edited(entry) {
                self.toast(format!("Pemulihan gagal: {error}"), false);
            }
        } else if restore {
            if let Some(project) = &mut self.project {
                project.restore(entry.takeoff, entry.progress, entry.markup, entry.testing);
                self.mode = Mode::Engineering;
                self.toast(
                    "Perubahan dipulihkan; simpan agar tidak hilang".into(),
                    false,
                );
            }
        } else {
            self.forget_recovery();
        }
    }

    /// Pasang PDF hasil Edit beserta datanya; bisa diurungkan ke berkas asli.
    fn restore_edited(&mut self, entry: recovery::Entry) -> Result<(), String> {
        let folder = self
            .recovery_folder
            .as_ref()
            .ok_or("Folder pemulihan tidak ada")?;
        let current = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let bytes = recovery::read_pdf(folder, &current.source_path).map_err(|e| e.to_string())?;
        let next = current.replaced(
            bytes,
            entry.takeoff,
            entry.progress,
            entry.markup.unwrap_or_else(|| current.markup.data.clone()),
            entry
                .testing
                .unwrap_or_else(|| current.mapping.data.clone()),
            entry.sheets.unwrap_or_else(|| current.sheets.clone()),
        );
        self.commit_document(next);
        self.toast(
            "Perubahan dipulihkan; simpan agar tidak hilang".into(),
            false,
        );
        Ok(())
    }

    /// Jalankan tindakan yang tadi ditunda.
    pub(crate) fn proceed(&mut self, ctx: &egui::Context) {
        match self.pending.take() {
            Some(Pending::Close) => self.close(),
            Some(Pending::Open(path)) => self.open(path),
            Some(Pending::Quit) => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }

    /// Tahan penutupan jendela selama ada perubahan.
    fn guard_quit(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.remember_position();
            let (size, large) = ctx.input(|i| {
                let v = i.viewport();
                let large = v.maximized == Some(true) || v.fullscreen == Some(true);
                (v.inner_rect.map(|r| [r.width(), r.height()]), large)
            });
            // Ukuran saat dimaksimalkan tidak diingat sebagai ukuran jendela biasa.
            if let Some(size) = size
                && !large
            {
                self.ribbon.set_window(size);
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty() && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
            self.dialogs.unsaved = true;
        }
    }

    /// Susunan halaman berubah pada PDF biasa yang belum punya proyek `.pkp`: pengguna
    /// memilih menimpa berkas asli atau menyimpan sebagai.
    pub(crate) fn needs_save_choice(&self) -> bool {
        self.project
            .as_ref()
            .is_some_and(|p| p.path.is_none() && p.pdf_changed)
    }

    /// Simpan ke `.pkp`. `ask` memaksa memilih berkas. `false` bila batal atau gagal
    /// (atau menunggu pilihan di dialog "Simpan perubahan").
    pub(crate) fn save(&mut self, ask: bool) -> bool {
        if self.needs_save_choice() {
            if ask {
                return self.save_as_picker();
            }
            self.dialogs.save_choice = true;
            return false;
        }
        let Some(project) = &self.project else {
            return false;
        };
        let current = project.path.clone().filter(|_| !ask);
        let name = &self.name;
        let Some(path) = current.or_else(|| {
            let stem = Path::new(name).file_stem().unwrap_or_default();
            rfd::FileDialog::new()
                .add_filter("Proyek PDFKill", &["pkp"])
                .set_file_name(format!("{}.pkp", stem.to_string_lossy()))
                .save_file()
        }) else {
            return false;
        };
        match self.write_project(&path) {
            Ok(()) => true,
            Err(error) => {
                self.toast(format!("Gagal menyimpan: {error}"), false);
                false
            }
        }
    }

    /// Pilih tempat simpan: `.pkp` (membawa takeoff, progres, markup) atau PDF biasa.
    /// Yang pertama ditawarkan mengikuti isi dokumen.
    pub(crate) fn save_as_picker(&mut self) -> bool {
        let has_data = self.has_page_data();
        let stem = Path::new(&self.name).file_stem().unwrap_or_default();
        let stem = stem.to_string_lossy().into_owned();
        let picker = if has_data {
            rfd::FileDialog::new()
                .add_filter("Proyek PDFKill", &["pkp"])
                .add_filter("PDF (tanpa takeoff)", &["pdf"])
                .set_file_name(format!("{stem}.pkp"))
        } else {
            rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .add_filter("Proyek PDFKill", &["pkp"])
                .set_file_name(format!("{stem}.pdf"))
        };
        let Some(path) = picker.save_file() else {
            return false;
        };
        let written = if crate::project::is_project(&path) {
            self.write_project(&path)
        } else if self.project.as_ref().is_some_and(|p| {
            path.exists() && path.canonicalize().ok() == p.source_path.canonicalize().ok()
        }) {
            Err("Pilih nama lain, atau pakai “Timpa berkas asli”".to_owned())
        } else {
            self.write_pdf(&path)
        };
        match written {
            Ok(()) => true,
            Err(error) => {
                self.toast(format!("Gagal menyimpan: {error}"), false);
                false
            }
        }
    }

    /// Tulis PDF dokumen ini (tanpa takeoff dan sebangsanya) ke `path`; berkas lama baru
    /// diganti setelah isi baru tertulis utuh.
    pub(crate) fn write_pdf(&mut self, path: &Path) -> Result<(), String> {
        let has_data = self.has_page_data();
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".sementara");
        let temporary = PathBuf::from(temporary);
        std::fs::write(&temporary, project.pdf.as_slice()).map_err(|e| e.to_string())?;
        std::fs::rename(&temporary, path).map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            format!("{e} (mungkin sedang terbuka di pembaca PDF)")
        })?;
        project.pdf_written(path, !has_data);
        if !has_data {
            self.forget_recovery();
        }
        self.name = file_name(path);
        self.toast(
            if has_data {
                "PDF disimpan; takeoff dan progres belum, simpan juga sebagai .pkp".into()
            } else {
                "PDF disimpan".into()
            },
            false,
        );
        Ok(())
    }

    /// Tulis proyek ke `path` yang sudah dipastikan.
    pub(crate) fn write_project(&mut self, path: &Path) -> Result<(), String> {
        let pages = self.sizes.len();
        let stem = Path::new(&self.name).file_stem().unwrap_or_default();
        let fallback = format!("{}.pdf", stem.to_string_lossy());
        let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
        let pdf_name = project.pdf_name().map_or(fallback, str::to_owned);
        project.save(path, &pdf_name, pages)?;
        self.forget_recovery();
        self.name = file_name(path);
        self.toast("Proyek disimpan".into(), false);
        Ok(())
    }

    pub(crate) fn send(&self, request: Request) {
        let _ = self.requests.send(request);
    }

    /// Tampilkan halaman dari atasnya; halaman yang muat diletakkan di tengah.
    pub(crate) fn go_to(&mut self, page: usize) {
        let Some(&(_, h)) = self.sizes.get(page) else {
            return;
        };
        let half = self.view.y as f64 / 2.0 / self.zoom;
        let offset = if h as f64 / 2.0 <= half {
            h as f64 / 2.0
        } else {
            half - GAP
        };
        self.center = (0.0, self.tops[page] + offset);
    }

    pub(crate) fn open_find(&mut self) {
        self.find.open = true;
        self.find.focus = true;
    }

    /// `true` bila pekerja sudah membalas pembukaan dokumen (walau tanpa halaman).
    pub(crate) fn open_replied(&self) -> bool {
        self.read_ms.is_some()
    }

    /// Satu putaran tanpa jendela: terima balasan pekerja dan selesaikan proses latar.
    pub(crate) fn pump(&mut self, ctx: &egui::Context) {
        self.receive(ctx);
        self.take_ocr_result();
        self.finish_task();
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                Reply::Opened { sizes, elapsed } => {
                    let mut top = 0.0;
                    self.tops = sizes
                        .iter()
                        .map(|&(_, h)| {
                            let this = top;
                            top += h as f64 + GAP;
                            this
                        })
                        .collect();
                    // Balasan dari berkas yang sudah ditutup diabaikan.
                    if self.name.is_empty() {
                        continue;
                    }
                    self.read_ms = Some(elapsed);
                    self.sizes = sizes;
                    self.fit_pending = !std::mem::take(&mut self.keep_view);
                    self.document_ready();
                }
                Reply::Failed(error) => {
                    let path = self.project.as_ref().map(|p| p.source_path.clone());
                    self.reset();
                    if let Some(path) = path
                        && !project::is_project(&path)
                        && self.offer_unlock(path)
                    {
                        continue;
                    }
                    self.error = Some(open_error(&error.to_string()));
                }
                Reply::GrabbedLines(page, boxes) => self.add_text_mark(page, boxes),
                Reply::FlowLive(page, boxes) => {
                    if self.drag_from.is_some() {
                        self.text_pick = Some((page, boxes));
                    }
                }
                Reply::ImageHit(page, rect) => {
                    self.image_hit = rect.map(|r| (page, r));
                    if rect.is_none() && self.picking_image() {
                        self.toast("Tidak ada gambar di titik itu".into(), false);
                    }
                }
                Reply::Lifted(image) => {
                    if let Some(placement) = &mut self.placement {
                        placement.preview(ctx, image);
                    }
                }
                Reply::GrabbedFlow(page, text, boxes) => {
                    let text = text.trim().to_owned();
                    if text.is_empty() {
                        self.toast("Tidak ada teks di sana".into(), false);
                    } else {
                        let count = text.chars().count();
                        ctx.copy_text(text);
                        self.text_pick = Some((page, boxes));
                        self.toast(format!("{count} huruf disalin"), false);
                    }
                }
                Reply::GrabbedLoupe(image) => {
                    self.loupe.busy = false;
                    self.loupe.texture =
                        Some(ctx.load_texture("kaca", image, egui::TextureOptions::LINEAR));
                }
                Reply::GrabbedPng(png) => {
                    let target = rfd::FileDialog::new()
                        .add_filter("PNG", &["png"])
                        .add_filter("JPG", &["jpg", "jpeg"])
                        .set_file_name("area.png")
                        .save_file();
                    if let Some(path) = target {
                        let jpg = path.extension().is_some_and(|e| {
                            e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")
                        });
                        // JPG tanpa alfa: PNG area didekode lalu disandikan ulang.
                        let data = if jpg {
                            crate::doc_ops::png_to_jpg(&png)
                        } else {
                            Ok(png)
                        };
                        match data.and_then(|d| std::fs::write(&path, d).map_err(|e| e.to_string()))
                        {
                            Ok(()) => self.toast_file("Gambar disimpan".into(), &path),
                            Err(e) => self.toast(format!("Gagal menyimpan: {e}"), false),
                        }
                    }
                }
                Reply::GrabbedImage(image) => {
                    ctx.copy_image(image);
                    self.toast("Gambar disalin".into(), false);
                }
                Reply::Analyzed {
                    document,
                    page,
                    snap,
                } => {
                    if document == self.document {
                        let snap = match self.project.as_ref().map(|p| p.takeoff.raster(page)) {
                            Some(extra) if !extra.is_empty() => Arc::new(snap.extended(extra)),
                            _ => snap,
                        };
                        self.snaps.insert(page, snap);
                        self.analyzing = None;
                    }
                }
                Reply::Thumb {
                    document,
                    page,
                    image,
                } => {
                    if document == self.document {
                        let name = format!("mini-{page}");
                        let texture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
                        self.sidebar.thumbs.insert(page, texture);
                    }
                }
                Reply::Searching { id, page } => {
                    if id == self.find.id {
                        self.find.message = format!("mencari... hal {}", page + 1);
                    }
                }
                Reply::Found { id, page, rects } => {
                    if id != self.find.id {
                        continue;
                    }
                    self.find.page = page;
                    self.find.current = 0;
                    self.find.rects = rects;
                    self.show_hit();
                }
                Reply::Rendered {
                    job,
                    image,
                    elapsed,
                } => {
                    // Hasil dari dokumen sebelumnya tidak ada di daftar yang diminta.
                    if !self.sent.contains(&job) {
                        continue;
                    }
                    self.last_render = Some(elapsed);
                    if self.first_page.is_none() {
                        self.first_page = self.opened_at.map(|t| t.elapsed());
                    }
                    let (texture, error) = match image {
                        Ok(image) => (
                            Some(ctx.load_texture(
                                format!("hal-{}", job.page),
                                image,
                                egui::TextureOptions::LINEAR,
                            )),
                            None,
                        ),
                        Err(error) => (None, Some(error)),
                    };
                    self.tiles.insert(
                        job.page,
                        Tile {
                            job,
                            texture,
                            error,
                        },
                    );
                }
            }
        }
    }

    pub(crate) fn zoom_around(&mut self, anchor: Vec2, factor: f64) {
        let new = (self.zoom * factor).clamp(0.02, 40.0);
        let shift = 1.0 / self.zoom - 1.0 / new;
        self.center.0 += anchor.x as f64 * shift;
        self.center.1 += anchor.y as f64 * shift;
        self.zoom = new;
        self.zoomed_at = Instant::now();
        self.fitted = false;
    }

    /// Halaman yang menempati ketinggian `y` dokumen.
    pub(crate) fn page_at(&self, y: f64) -> usize {
        self.tops.partition_point(|&top| top <= y).saturating_sub(1)
    }

    fn fit(&mut self, page: usize, view: Vec2) {
        let (w, h) = self.sizes[page];
        let width = (view.x - self.left_inset() - self.right_inset()).max(100.0);
        self.zoom = ((width as f64 / w as f64).min(view.y as f64 / h as f64) * 0.96).max(0.02);
        self.center = (0.0, self.tops[page] + h as f64 / 2.0);
        self.zoomed_at = Instant::now() - SETTLE;
        self.fitted = true;
    }

    /// Bawa temuan sekarang ke tengah kanvas.
    fn show_hit(&mut self) {
        let Some(hit) = self.find.rects.get(self.find.current) else {
            self.find.message = "tidak ditemukan".into();
            return;
        };
        let page = self.find.page;
        let Some(&(w, _)) = self.sizes.get(page) else {
            return;
        };
        let middle = hit.center();
        self.center = (middle.x - w as f64 / 2.0, self.tops[page] + middle.y);
        self.find.message = format!(
            "hal {} | {}/{}",
            page + 1,
            self.find.current + 1,
            self.find.rects.len()
        );
    }

    /// Enter: temuan berikutnya di halaman ini, kalau habis cari di halaman sesudahnya.
    pub(crate) fn search_next(&mut self) {
        if self.find.query.is_empty() || self.sizes.is_empty() {
            return;
        }
        let same = self.find.query == self.find.searched;
        if same && self.find.current + 1 < self.find.rects.len() {
            self.find.current += 1;
            self.show_hit();
            return;
        }
        let from = if same && !self.find.rects.is_empty() {
            (self.find.page + 1) % self.sizes.len()
        } else {
            self.page_at(self.center.1)
        };
        self.find.searched = self.find.query.clone();
        self.find.id += 1;
        self.find.rects.clear();
        self.find.message = "mencari...".into();
        let _ = self.requests.send(Request::Find {
            id: self.find.id,
            query: self.find.query.clone(),
            from,
        });
    }

    pub(crate) fn close_find(&mut self) {
        let _ = self.requests.send(Request::StopFind);
        self.find = Find {
            id: self.find.id + 1,
            query: std::mem::take(&mut self.find.query),
            ..Find::default()
        };
    }

    /// Titik layar yang menampilkan `center`: tengah ruang di antara dock dan panel kanan.
    pub(crate) fn focus_point(&self, view: Rect) -> Pos2 {
        // Mode fokus menyembunyikan semua panel: pil dan halaman di tengah penuh.
        if self.focus_mode {
            return view.center();
        }
        let shift = (self.left_inset() - self.right_inset()) / 2.0;
        view.center() + vec2(shift, 0.0)
    }

    fn input(&mut self, ui: &egui::Ui, response: &egui::Response, view: Rect) {
        let (zoom_delta, scroll, pointer) = ui.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta(),
                i.pointer.hover_pos(),
            )
        });
        let engineering = self.mode == Mode::Engineering;
        let fitted_key = egui::Id::NULL.with("paged-pas");
        let was_paged = ui.data(|d| d.get_temp::<bool>(fitted_key)).unwrap_or(false);
        if self.paged != was_paged {
            ui.data_mut(|d| d.insert_temp(fitted_key, self.paged));
            if self.paged && !engineering {
                let page = self.page_at(self.center.1);
                self.fit(page, view.size());
            }
        }
        // Lembar aktif sebelum bergeser; Engineering tidak boleh keluar darinya.
        let mut active = self.page_at(self.center.1);
        if response.hovered() {
            // Engineering: roda = zoom di kursor (Ctrl+roda tetap zoom di mode lain).
            // Touchpad (dua jari): menggeser; cubit tetap zoom lewat zoom_delta.
            // Gulir halus menyebar ke beberapa bingkai: ingat jenis perangkat terakhir.
            let kind = egui::Id::NULL.with("perangkat-roda");
            let seen = ui.input(|i| {
                i.events.iter().rev().find_map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => Some(
                        *unit == egui::MouseWheelUnit::Point
                            || delta.x != 0.0
                            || delta.y.fract() != 0.0,
                    ),
                    _ => None,
                })
            });
            if let Some(seen) = seen {
                ui.data_mut(|d| d.insert_temp(kind, seen));
            }
            let touchpad = ui.data(|d| d.get_temp::<bool>(kind)).unwrap_or(false);
            if engineering && touchpad && zoom_delta == 1.0 {
                self.center.0 -= scroll.x as f64 / self.zoom;
                self.center.1 -= scroll.y as f64 / self.zoom;
            }
            let wheel = if engineering && !touchpad && zoom_delta == 1.0 && scroll.y != 0.0 {
                (scroll.y / 400.0).exp()
            } else {
                zoom_delta
            };
            if wheel != 1.0 {
                let focus = self.focus_point(view);
                let anchor = pointer.unwrap_or(focus) - focus;
                self.zoom_around(anchor, wheel as f64);
            }
            if !engineering && self.paged {
                // Satu halaman pas layar: roda membalik halaman, tidak menggulir.
                let key = egui::Id::NULL.with("roda-halaman");
                let last_flip = egui::Id::NULL.with("roda-halaman-waktu");
                let now = ui.input(|i| i.time);
                // Jeda sesudah membalik: sisa momentum touchpad tidak membalik lagi.
                let cooling = ui
                    .data(|d| d.get_temp::<f64>(last_flip))
                    .is_some_and(|t| now - t < 0.4);
                let mut sum = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0) + scroll.y;
                if scroll.y == 0.0 || cooling {
                    sum = 0.0;
                }
                if sum.abs() >= 40.0 {
                    ui.data_mut(|d| d.insert_temp(last_flip, now));
                    if sum < 0.0 && active + 1 < self.sizes.len() {
                        active += 1;
                        self.fit(active, view.size());
                    } else if sum > 0.0 && active > 0 {
                        active -= 1;
                        self.fit(active, view.size());
                    }
                    sum = 0.0;
                }
                ui.data_mut(|d| d.insert_temp(key, sum));
            } else if !engineering {
                self.center.0 -= scroll.x as f64 / self.zoom;
                self.center.1 -= scroll.y as f64 / self.zoom;
            }
        }
        if engineering && response.double_clicked_by(egui::PointerButton::Middle) {
            self.fit(active, view.size());
        }
        if response.dragged_by(egui::PointerButton::Middle) {
            let drag = response.drag_delta();
            self.center.0 -= drag.x as f64 / self.zoom;
            self.center.1 -= drag.y as f64 / self.zoom;
        }
        // Klik kiri tidak menggeser: hanya alat Geser atau Spasi + seret (klik tengah di atas).
        let space =
            !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_down(egui::Key::Space));
        if response.dragged_by(egui::PointerButton::Primary)
            && (self.drawing.tool == Tool::Hand || space)
            && self.drag_tool.is_none()
            && !self.markup_state.holds_drag()
            && self.drawing.drag.is_none()
            && self.marks.drag.is_none()
            && self.marks.sweep.is_none()
        {
            let drag = response.drag_delta();
            self.center.0 -= drag.x as f64 / self.zoom;
            self.center.1 -= drag.y as f64 / self.zoom;
        }

        // Tombol pindah halaman tidak berlaku saat mengetik di kotak cari.
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        // Dokumen sedang dibuka ulang (sesudah operasi halaman): ukuran belum terbaca.
        if self.sizes.is_empty() {
            return;
        }
        let current = self.page_at(self.center.1);
        let last = self.sizes.len() - 1;
        let (previous, next, home, end, fit) = ui.input(|i| {
            use egui::Key;
            (
                i.key_pressed(Key::PageUp),
                i.key_pressed(Key::PageDown),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                i.modifiers.command && i.key_pressed(Key::Num0),
            )
        });
        let target = if previous {
            Some(current.saturating_sub(1))
        } else if next {
            Some((current + 1).min(last))
        } else if home {
            Some(0)
        } else if end {
            Some(last)
        } else if fit {
            Some(current)
        } else {
            None
        };
        if let Some(page) = target {
            self.fit(page, view.size());
        }

        let (top, bottom) = if (engineering || self.paged) && target.is_none() {
            (
                self.tops[active],
                self.tops[active] + self.sizes[active].1 as f64,
            )
        } else {
            (0.0, self.tops[last] + self.sizes[last].1 as f64)
        };
        self.center.1 = self.center.1.clamp(top, bottom);
    }

    /// Satu-satunya halaman yang digambar: Engineering dan "satu halaman sekali tampil".
    /// Tanpa ini zoom jauh memperlihatkan halaman tetangga.
    pub(crate) fn only_page(&self) -> Option<usize> {
        (self.paged || self.mode == Mode::Engineering).then(|| self.page_at(self.center.1))
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (view, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if self.fit_pending {
            self.fit_pending = false;
            let page = self.page_at(self.center.1);
            self.fit(page, view.size());
            if let Some(width) = self.open_width {
                self.zoom = width as f64 / self.sizes[page].0 as f64;
                self.center.1 = self.tops[page] + view.height() as f64 / 2.0 / self.zoom - GAP;
                self.fitted = false;
            }
            if let Some((page, zoom)) = self.resume.take()
                && page < self.sizes.len()
            {
                self.zoom = zoom;
                self.center = (
                    0.0,
                    self.tops[page] + view.height() as f64 / 2.0 / zoom - GAP,
                );
                self.zoomed_at = Instant::now() - SETTLE;
                self.fitted = false;
            }
        }
        self.view = view.size();
        self.canvas_rect = view;
        // Panel dibuka, flyout disematkan, atau jendela diubah ukurannya.
        let room = (
            view.width() - self.left_inset() - self.right_inset(),
            view.height(),
        );
        if self.fitted && room != self.room {
            let page = self.page_at(self.center.1);
            self.fit(page, view.size());
        }
        self.room = room;
        let before = Projection {
            focus: self.focus_point(view),
            center: self.center,
            zoom: self.zoom,
        };
        if !self.dialogs.any_open()
            && self.app_form.is_none()
            && !self.placement_input(ui, &response, &before)
            && !self.find_input(ui, &response, &before)
            && !self.drag_input(ui, &response, &before)
            && !self.text_edit_input(ui, &response, &before)
            && !self.markup_input(ui, &response, &before)
            && !self.mapping_input(ui, &response, &before)
        {
            self.measure_input(ui, &response, &before);
        }
        self.input(ui, &response, view);
        self.probe_image(ui.ctx(), &response, &before);
        self.canvas_menu(ui.ctx(), &response, &before);

        let painter = ui.painter_at(view);
        painter.rect_filled(view, 0.0, color(palette(ui.ctx()).canvas));
        let ppp = ui.ctx().pixels_per_point() as f64;
        let scale = (self.zoom * ppp) as f32;
        let focus = self.focus_point(view);
        if response.hovered() && self.drawing.tool == Tool::Hand {
            ui.ctx().set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        let to_screen = |x: f64, y: f64| -> Pos2 {
            focus
                + vec2(
                    ((x - self.center.0) * self.zoom) as f32,
                    ((y - self.center.1) * self.zoom) as f32,
                )
        };

        crate::measure::set_label_zoom(self.zoom as f32);
        let half = view.height() as f64 / 2.0 / self.zoom;
        let first = self.page_at(self.center.1 - half);
        let last = self.page_at(self.center.1 + half);
        let mut jobs = Vec::new();

        // Satu halaman sekali tampil: halaman lain tidak digambar sama sekali.
        let only = self.only_page();
        for page in first..=last {
            if only.is_some_and(|p| p != page) {
                continue;
            }
            let Some(&(w, h)) = self.sizes.get(page) else {
                continue;
            };
            let origin = (-(w as f64) / 2.0, self.tops[page]);
            let rect = Rect::from_min_max(
                to_screen(origin.0, origin.1),
                to_screen(origin.0 + w as f64, origin.1 + h as f64),
            );
            let visible = rect.intersect(view);
            if !visible.is_positive() {
                continue;
            }
            painter.add(theme::shadow().as_shape(rect, 0.0));
            painter.rect_filled(rect, 0.0, Color32::WHITE);
            if !self.tiles.contains_key(&page) {
                painter.text(
                    visible.center(),
                    egui::Align2::CENTER_CENTER,
                    "Memuat halaman…",
                    egui::FontId::proportional(13.0),
                    Color32::from_gray(150),
                );
            }

            // Bagian terlihat dalam piksel halaman pada skala sekarang.
            let page_w = (w as f64 * scale as f64).floor();
            let page_h = (h as f64 * scale as f64).floor();
            let x0 = ((visible.min.x - rect.min.x) as f64 * ppp).floor().max(0.0);
            let y0 = ((visible.min.y - rect.min.y) as f64 * ppp).floor().max(0.0);
            let x1 = ((visible.max.x - rect.min.x) as f64 * ppp)
                .ceil()
                .min(page_w);
            let y1 = ((visible.max.y - rect.min.y) as f64 * ppp)
                .ceil()
                .min(page_h);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }

            let tile = self.tiles.get(&page);
            let covered = tile.is_some_and(|t| {
                let r = t.job.region;
                t.job.scale == scale
                    && r.x as f64 <= x0
                    && r.y as f64 <= y0
                    && (r.x + r.w as u32) as f64 >= x1
                    && (r.y + r.h as u32) as f64 >= y1
            });
            if !covered {
                let x = (x0 - MARGIN).max(0.0);
                let y = (y0 - MARGIN).max(0.0);
                jobs.push(Job {
                    page,
                    scale,
                    region: Region {
                        x: x as u32,
                        y: y as u32,
                        w: ((x1 + MARGIN).min(page_w) - x).min(MAX_SIDE) as u16,
                        h: ((y1 + MARGIN).min(page_h) - y).min(MAX_SIDE) as u16,
                    },
                });
            }

            // Potongan lama tetap digambar (diregangkan) sampai yang tajam datang.
            if let Some(tile) = tile {
                let r = tile.job.region;
                let s = tile.job.scale as f64;
                if let Some(texture) = &tile.texture {
                    let dest = Rect::from_min_max(
                        to_screen(origin.0 + r.x as f64 / s, origin.1 + r.y as f64 / s),
                        to_screen(
                            origin.0 + (r.x + r.w as u32) as f64 / s,
                            origin.1 + (r.y + r.h as u32) as f64 / s,
                        ),
                    );
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    painter.image(texture.id(), dest, uv, Color32::WHITE);
                }
                if let Some(error) = &tile.error {
                    painter.text(
                        visible.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("Gagal render: {error}"),
                        egui::FontId::proportional(14.0),
                        Color32::RED,
                    );
                }
            }

            if self.find.page == page {
                for (i, hit) in self.find.rects.iter().enumerate() {
                    let area = Rect::from_min_max(
                        to_screen(origin.0 + hit.x0, origin.1 + hit.y0),
                        to_screen(origin.0 + hit.x1, origin.1 + hit.y1),
                    );
                    let alpha = if i == self.find.current { 130 } else { 60 };
                    painter.rect_filled(
                        area.expand(1.0),
                        1.0,
                        Color32::from_rgba_unmultiplied(255, 176, 0, alpha),
                    );
                }
            }
        }

        let projection = Projection {
            focus,
            center: self.center,
            zoom: self.zoom,
        };
        if self.overlay.is_some() {
            let page = self.page_at(self.center.1);
            let (w, h) = self.sizes[page];
            let left = -f64::from(w) / 2.0;
            let area = Rect::from_min_max(
                projection.screen(left, self.tops[page]),
                projection.screen(left + f64::from(w), self.tops[page] + f64::from(h)),
            );
            self.draw_overlay(ui.ctx(), &painter, page, area);
        }
        // Lapisan di atas halaman mengikuti halaman yang digambar; tanpa ini isi halaman
        // tetangga muncul di bawah halaman aktif tanpa kertasnya.
        let shown = only.map_or(first..=last, |p| p..=p);
        self.draw_measures(ui, &painter, &response, &projection, shown.clone());
        self.selection_bar(ui.ctx(), &projection, view);
        self.draw_find(&painter, ui.ctx(), &projection);
        self.draw_markup(&painter, &projection, &shown);
        self.draw_text_edit(&painter, &projection);
        self.draw_mapping(&painter, &projection, &shown);
        self.draw_ocr(&painter, &projection, &shown);
        self.draw_grid(&painter, &projection, &shown);
        self.draw_revision_flags(&painter, &projection, &shown);
        self.draw_tags(&painter, &projection, &shown);
        self.draw_xref(ui, &painter, &projection, &shown);
        self.draw_vector(&painter, &projection, &shown);
        self.draw_text_marks(&painter, &projection, &shown);
        self.draw_drag_box(ui, &painter);
        self.draw_text_pick(&painter, &projection, &shown);
        self.draw_placement(ui, &projection, &shown);

        self.snaps.retain(|&page, _| (first..=last).contains(&page));
        self.tiles.retain(|&page, _| (first..=last).contains(&page));

        let waiting = SETTLE.saturating_sub(self.zoomed_at.elapsed());
        if !jobs.is_empty() && !waiting.is_zero() {
            ui.ctx().request_repaint_after(waiting);
        } else if !jobs.is_empty() && jobs != self.sent {
            let _ = self.requests.send(Request::Want(jobs.clone()));
            self.sent = jobs;
        }
    }
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

impl Viewer {
    /// Khusus pengukuran: catat bingkai pertama dan halaman pertama, lalu tutup jendela.
    fn record_start(&mut self, ctx: &egui::Context) {
        // Gagal membuka: tutup, jangan menggambar ulang terus.
        if self.error.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        match self.startup {
            0 => {
                timing::mark("bingkai");
                self.startup = 1;
            }
            // Potongan sudah ada sejak bingkai sebelumnya, jadi sudah tergambar di layar.
            1 if !self.tiles.is_empty() => self.startup = 2,
            2 => {
                timing::mark("halaman");
                self.startup = 3;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => ctx.request_repaint(),
        }
    }

    pub(crate) fn start_control(&mut self, port: u16, ctx: &egui::Context) {
        let started = control::info_path().and_then(|info| control::serve(port, ctx.clone(), info));
        match started {
            Ok(server) => {
                self.toast(format!("Kendali luar aktif di port {}", server.port), false);
                self.control = Some(server);
            }
            Err(error) => self.toast(format!("Kendali luar gagal: {error}"), false),
        }
    }

    /// Kerjakan perintah yang datang dari CLI atau MCP.
    fn answer_control(&mut self, ctx: &egui::Context) {
        let Some(server) = &self.control else {
            return;
        };
        let calls: Vec<control::Call> = server.calls.try_iter().collect();
        for call in calls {
            if Instant::now() > call.deadline {
                continue;
            }
            let result = self.execute(&call.id, &call.params);
            let _ = call.reply.send(result);
            ctx.request_repaint();
        }
    }

    /// Satu bingkai antarmuka. Terpisah dari `eframe::App` agar bisa diuji tanpa jendela.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if timing::enabled() {
            self.record_start(&ctx);
        }
        self.receive(&ctx);
        self.take_ocr_result();
        self.take_tag_result();
        self.take_vector_result();
        self.take_grid_result();
        #[cfg(windows)]
        self.take_zone_result();
        self.zone_dialog(&ctx);
        self.take_sheet_scan();
        self.lembar_dialog(&ctx);
        self.ribbon.remember_sidebar_tab(self.sidebar.tab.index());
        self.run_find(&ctx);
        self.take_find_result();
        self.tick_find();
        self.find_pill(&ctx);
        self.take_learn_result();
        self.tag_dialog(&ctx);
        self.answer_control(&ctx);
        self.guard_quit(&ctx);
        self.shortcuts(&ctx);
        crate::shell::resize_edges(&ctx);
        self.fit_to_width(&ctx);
        let t = palette(&ctx);
        let bar = egui::Frame::new().fill(color(t.surface));
        egui::Panel::top("bar-judul")
            .exact_size(theme::tokens::TITLEBAR)
            .frame(bar)
            // garis bawaan jatuh di luar latar bar sehingga tampak hitam
            .show_separator_line(false)
            .show(ui, |ui| {
                let area = ui.max_rect();
                self.title_bar(ui);
                let line = egui::Stroke::new(1.0, color(t.line));
                ui.painter()
                    .hline(area.x_range(), area.bottom() - 0.5, line);
            });
        if self.ribbon_shown() && !self.focus_mode {
            egui::Panel::top("ribbon")
                .exact_size(self.ribbon_height())
                .frame(egui::Frame::new().fill(color(t.surface)))
                .show_separator_line(false)
                .show(ui, |ui| self.ribbon_panel(ui));
        }
        let canvas = egui::Frame::new().fill(color(t.canvas));
        egui::CentralPanel::default().frame(canvas).show(ui, |ui| {
            let area = ui.max_rect();
            if self.page_grid.is_some()
                && (self.mode != Mode::Edit || self.ribbon_tab() != crate::ribbon::Tab::Pages)
            {
                self.toggle_page_grid();
            }
            if !self.sizes.is_empty() && self.page_grid.is_some() {
                self.page_grid_view(ui, area);
                self.toast_pill(ui, area);
                self.task_pill(ui, area);
            } else if !self.sizes.is_empty() {
                self.canvas(ui);
                if !self.focus_mode {
                    self.sidebar_panel(ui, area);
                    self.takeoff_panel(ui, area);
                    self.ocr_panel(ui, area);
                    self.grid_panel(ui, area);
                    self.tag_panel(ui, area);
                    self.layers_panel(ui, area);
                    self.comments_panel(ui, area);
                    self.text_marks_pill(ui, area);
                    self.markup_bar(ui, area);
                    self.placement_pill(ui, area);
                    self.text_edit_overlays(ui.ctx(), self.canvas_rect);
                }
                self.tool_pill(ui, area);
                self.brush_bar(ui, area);
                self.toast_pill(ui, area);
                self.overlay_bar(ui, area);
                self.task_pill(ui, area);
                self.bottom_pills(ui, area);
                self.find_box(ui, area);
                self.scale_banner(ui, area);
            } else if self.name.is_empty() {
                self.start_screen(ui);
            } else {
                ui.centered_and_justified(|ui| ui.label("Membuka…"));
            }
        });
        self.about_dialog(&ctx);
        crate::pdfkill_updater::startup_check(&ctx, !self.ribbon.settings.no_update_check);
        self.updater_dialog(&ctx);
        self.takeoff_dialogs(&ctx);
        self.app_dialog(&ctx);
        self.markup_dialog(&ctx);
        self.markup_color_dialog(&ctx);
        self.mapping_dialog(&ctx);
        self.doc_dialog(&ctx);
        self.record_recovery();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
