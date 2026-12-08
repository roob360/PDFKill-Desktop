//! Hasil deteksi grid: panel kanan berisi as huruf dan as angka, as digambar di atas halaman.
//! Skala dan titik acuan hanya dipasang bila pemilik menekan tombolnya (usulan, bukan paksaan).

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Layout, Margin, Painter, Pos2, Rect, Sense, Shape,
    Stroke, Ui, pos2, vec2,
};

use crate::background::Task;
use crate::dialog;
use crate::grid::{Axis, Grid};
use crate::icons::{self, Icon};
use crate::measure::Projection;
use crate::panel::width;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

pub type Slot = std::sync::Arc<std::sync::Mutex<Option<(usize, Grid)>>>;

/// Deteksi grid halaman pindaian: label balon dan angka dimensi dibaca lewat OCR.
pub fn scan_grid(
    pdf: &std::sync::Arc<Vec<u8>>,
    page: usize,
    part: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
    mut go: impl FnMut() -> bool,
) -> Result<Grid, String> {
    let read = crate::ocr::read_pages_part(pdf, &[page], 4000, false, part, |_| go())?;
    let lines = read.into_iter().next().map(|(_, l)| l).unwrap_or_default();
    let doc = hayro::hayro_syntax::Pdf::new(pdf.clone()).map_err(|e| format!("{e:?}"))?;
    let (w, h) = doc
        .pages()
        .get(page)
        .ok_or("Halaman tidak ada")?
        .render_dimensions();
    let grid = crate::grid::detect_scan(&lines, (f64::from(w), f64::from(h)));
    if grid.axes.vertical.is_empty() && grid.axes.horizontal.is_empty() {
        return Err("Label balon as tidak terbaca pada pindaian ini".into());
    }
    Ok(grid)
}

pub struct GridReview {
    page: usize,
    grid: Grid,
    /// Sorot: as huruf (tegak) atau as angka (mendatar).
    selected: Option<Group>,
    hidden: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Letters,
    Numbers,
}

impl GridReview {
    pub fn new(page: usize, grid: Grid) -> Self {
        Self {
            page,
            grid,
            selected: None,
            hidden: false,
        }
    }

    /// Label huruf menandai as tegak (A, B, C), angka menandai as mendatar (1, 2, 3).
    /// Bila label belum terbaca, as tegak = huruf dan as mendatar = angka.
    fn axes(&self, group: Group) -> &[Axis] {
        match group {
            Group::Letters => &self.grid.axes.vertical,
            Group::Numbers => &self.grid.axes.horizontal,
        }
    }
}

fn span(axes: &[Axis]) -> String {
    let first = axes.first().and_then(|a| a.label.as_deref());
    let last = axes.last().and_then(|a| a.label.as_deref());
    match (first, last) {
        (Some(a), Some(b)) if axes.len() > 1 => format!("{a} sampai {b}"),
        (Some(a), _) => a.to_owned(),
        _ => format!("{} as", axes.len()),
    }
}

impl Viewer {
    /// Deteksi grid halaman yang sedang dilihat dan buka panel hasilnya.
    pub(crate) fn open_grid(&mut self, ctx: &egui::Context) {
        let page = self.page_at(self.center.1);
        match self.detect_grid(page) {
            Ok(Some(grid)) => self.grid_review = Some(GridReview::new(page, grid)),
            Ok(None) => self.read_scan_grid(ctx, page),
            Err(error) => self.toast(error, false),
        }
    }

    fn read_scan_grid(&mut self, ctx: &egui::Context, page: usize) {
        let Some(project) = &self.project else {
            return;
        };
        let (pdf, slot, ctx) = (project.pdf.clone(), self.grid_slot.clone(), ctx.clone());
        self.start_task(move || {
            Task::spawn("Membaca grid pindaian (OCR)", 1, ctx, move |progress| {
                let part = Some(progress.part.clone());
                let grid = scan_grid(&pdf, page, part, || !progress.cancelled())?;
                if progress.cancelled() {
                    return Err("Dibatalkan".into());
                }
                let message = format!(
                    "{} as tegak dan {} as mendatar dari label pindaian; periksa sebelum dipakai",
                    grid.axes.vertical.len(),
                    grid.axes.horizontal.len()
                );
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some((page, grid));
                }
                Ok(message)
            })
        });
    }

    pub(crate) fn take_grid_result(&mut self) {
        if let Some((page, grid)) = self.grid_slot.lock().ok().and_then(|mut s| s.take()) {
            self.grid_review = Some(GridReview::new(page, grid));
        }
    }

    /// As berupa garis putus-titik teal dengan lingkaran berlabel di ujungnya.
    pub(crate) fn draw_grid(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        let Some(review) = &self.grid_review else {
            return;
        };
        if review.hidden || !pages.contains(&review.page) {
            return;
        }
        let Some(&(w, _)) = self.sizes.get(review.page) else {
            return;
        };
        let t = palette(painter.ctx());
        let at = |x: f64, y: f64| view.screen(x - f64::from(w) / 2.0, y + self.tops[review.page]);
        for group in [Group::Letters, Group::Numbers] {
            let chosen = review.selected == Some(group);
            let tone = if chosen { t.accent } else { t.info };
            let stroke = Stroke::new(if chosen { 2.0 } else { 1.2 }, color(tone));
            for axis in review.axes(group) {
                let (a, b): (Pos2, Pos2) = match group {
                    Group::Letters => (at(axis.pos, axis.from), at(axis.pos, axis.to)),
                    Group::Numbers => (at(axis.from, axis.pos), at(axis.to, axis.pos)),
                };
                painter.extend(Shape::dashed_line(&[a, b], stroke, 10.0, 4.0));
                let Some(label) = &axis.label else { continue };
                let centre = a;
                painter.circle(
                    centre,
                    10.0,
                    color(t.surface),
                    Stroke::new(1.4, color(tone)),
                );
                painter.text(
                    centre,
                    Align2::CENTER_CENTER,
                    label,
                    theme::body(tokens::FONT_CAPTION),
                    color(tone),
                );
            }
        }
    }

    pub(crate) fn grid_panel(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.grid_review.is_none() {
            return;
        }
        let t = palette(ui.ctx());
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        let mut action = None;
        egui::Area::new(egui::Id::unique("panel-grid"))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(color(t.surface))
                    .stroke(Stroke::new(1.0, color(t.line)))
                    .corner_radius(CornerRadius::same(tokens::RADIUS_LG as u8))
                    .shadow(theme::shadow())
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(width() - 38.0);
                        ui.set_height(height - 38.0);
                        action = self.grid_content(ui);
                    });
            });
        match action {
            Some(Done::Close) => self.grid_review = None,
            Some(Done::Apply(refs)) => self.apply_grid(refs),
            None => {}
        }
    }

    fn grid_content(&mut self, ui: &mut Ui) -> Option<Done> {
        let t = palette(ui.ctx());
        let review = self.grid_review.as_mut()?;
        ui.label(
            egui::RichText::new("Hasil deteksi grid").font(theme::strong(tokens::FONT_HEADING)),
        );
        let letters = review.axes(Group::Letters).len();
        let numbers = review.axes(Group::Numbers).len();
        ui.label(
            egui::RichText::new(format!("{letters} as tegak · {numbers} as mendatar"))
                .color(color(t.text_2))
                .size(tokens::FONT_CAPTION),
        );
        match &review.grid.scale {
            Some(s) => {
                let ratio = s.mm_per_pt / 1000.0 / crate::takeoff::M_PER_PAPER_PT;
                ui.label(
                    egui::RichText::new(format!(
                        "Skala 1:{ratio:.0} ({} dari {} angka sepakat)",
                        s.votes, s.total
                    ))
                    .color(color(t.text_2))
                    .size(tokens::FONT_CAPTION),
                );
            }
            None => {
                ui.label(
                    egui::RichText::new("Skala tidak terbaca dari angka dimensi")
                        .color(color(t.warning))
                        .size(tokens::FONT_CAPTION),
                );
            }
        }
        ui.add_space(tokens::SPACE_2);
        let rows = [
            (
                Some(Group::Letters),
                "As tegak",
                span(review.axes(Group::Letters)),
                letters,
            ),
            (
                Some(Group::Numbers),
                "As mendatar",
                span(review.axes(Group::Numbers)),
                numbers,
            ),
        ];
        for (group, name, range, count) in rows {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            let chosen = review.selected == group;
            if chosen {
                ui.painter()
                    .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.accent_soft));
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
            }
            let c = pos2(rect.left() + 18.0, rect.center().y);
            let tone = color(if chosen { t.accent } else { t.text });
            icons::paint(
                ui,
                Icon::Grid,
                Rect::from_center_size(c, vec2(tokens::ICON, tokens::ICON)),
                16.0,
                tone,
            );
            ui.painter().text(
                pos2(rect.left() + 36.0, rect.center().y),
                Align2::LEFT_CENTER,
                format!("{name} {range}"),
                theme::body(tokens::FONT_BODY),
                tone,
            );
            ui.painter().text(
                pos2(rect.right() - 8.0, rect.center().y),
                Align2::RIGHT_CENTER,
                count.to_string(),
                theme::body(tokens::FONT_CAPTION),
                color(t.text_2),
            );
            if response.clicked() {
                review.selected = if chosen { None } else { group };
            }
        }
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, tokens::RADIUS_CONTROL, color(t.hover));
        }
        icons::paint(
            ui,
            Icon::Eye,
            Rect::from_center_size(
                pos2(rect.left() + 18.0, rect.center().y),
                vec2(tokens::ICON, tokens::ICON),
            ),
            16.0,
            color(t.text),
        );
        ui.painter().text(
            pos2(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            if review.hidden {
                "Tampilkan as"
            } else {
                "Sembunyikan as"
            },
            theme::body(tokens::FONT_BODY),
            color(t.text),
        );
        if response.clicked() {
            review.hidden = !review.hidden;
        }

        let can_scale = review.grid.scale.is_some();
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let (both, scale) = ui
            .with_layout(Layout::bottom_up(Align::Min), |ui| {
                dialog::actions(ui, "Skala dan koordinat", ("Terapkan", can_scale))
            })
            .inner;
        if escape {
            Some(Done::Close)
        } else if both && can_scale {
            Some(Done::Apply(true))
        } else if scale {
            Some(Done::Apply(false))
        } else {
            None
        }
    }

    /// Pasang skala halaman, dan bila diminta 4 titik acuan lokal; lalu tutup panel.
    fn apply_grid(&mut self, refs: bool) {
        let Some(review) = self.grid_review.take() else {
            return;
        };
        let Some(scale) = &review.grid.scale else {
            return;
        };
        let points = if refs {
            crate::grid::local_refs(&review.grid, scale.mm_per_pt)
        } else {
            Vec::new()
        };
        let count = self.sizes.len();
        if let Some(project) = &mut self.project {
            project
                .takeoff
                .set_scale(review.page, scale.mm_per_pt / 1000.0, count);
            for r in &points {
                project
                    .takeoff
                    .add_coord_ref(review.page, r.pt, r.north, r.east, None);
            }
        }
        let note = if refs {
            "Skala dan 4 titik acuan dipasang"
        } else {
            "Skala dipasang"
        };
        self.toast(note.into(), true);
    }
}

enum Done {
    Close,
    Apply(bool),
}
