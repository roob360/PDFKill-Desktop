//! Sorot, Garis bawah, Coret: seret di atas teks, tandai beberapa baris, lalu simpan salinan PDF
//! dengan anotasi PDF standar (Highlight, Underline, StrikeOut) yang tampil di semua pembaca.

use eframe::egui::{self, Align2, CornerRadius, Painter, Rect, Stroke, Ui, pos2};
use lopdf::{Document, Object, Stream, dictionary};

use crate::app_extra::DragTool;
use crate::dialog::{self, Kind};
use crate::edit::err;
use crate::measure::Projection;
use crate::overlay_text::{display_matrix, geometry};
use crate::shell;
use crate::viewer::Viewer;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MarkKind {
    Highlight,
    Underline,
    Strike,
}

impl MarkKind {
    /// Warna RGB 0..1 anotasi di PDF.
    fn rgb(self) -> [f32; 3] {
        match self {
            MarkKind::Highlight => [1.0, 0.92, 0.24],
            MarkKind::Underline => [0.15, 0.4, 0.9],
            MarkKind::Strike => [0.85, 0.15, 0.15],
        }
    }

    fn subtype(self) -> &'static str {
        match self {
            MarkKind::Highlight => "Highlight",
            MarkKind::Underline => "Underline",
            MarkKind::Strike => "StrikeOut",
        }
    }
}

/// Satu seretan: halaman (mulai 0), jenis, dan kotak tiap baris (koordinat tampilan, asal kiri atas).
pub struct TextMark {
    pub page: usize,
    pub kind: MarkKind,
    pub boxes: Vec<[f64; 4]>,
}

impl Viewer {
    fn mark_kind(&self) -> Option<MarkKind> {
        match self.drag_tool? {
            DragTool::Highlight => Some(MarkKind::Highlight),
            DragTool::Underline => Some(MarkKind::Underline),
            DragTool::Strike => Some(MarkKind::Strike),
            _ => None,
        }
    }

    pub(crate) fn add_text_mark(&mut self, page: usize, boxes: Vec<[f64; 4]>) {
        let Some(kind) = self.mark_kind() else {
            return;
        };
        if boxes.is_empty() {
            self.toast("Tidak ada teks di kotak itu".into(), false);
            return;
        }
        self.text_marks.push(TextMark { page, kind, boxes });
    }

    /// Pratinjau tanda di atas halaman.
    pub(crate) fn draw_text_marks(
        &self,
        painter: &Painter,
        view: &Projection,
        pages: &std::ops::RangeInclusive<usize>,
    ) {
        for mark in &self.text_marks {
            let Some(&(w, _)) = self.sizes.get(mark.page) else {
                continue;
            };
            if !pages.contains(&mark.page) {
                continue;
            }
            let [r, g, b] = mark.kind.rgb().map(|v| (v * 255.0) as u8);
            for [x0, y0, x1, y1] in &mark.boxes {
                let at =
                    |x: f64, y: f64| view.screen(x - f64::from(w) / 2.0, y + self.tops[mark.page]);
                let rect = Rect::from_two_pos(at(*x0, *y0), at(*x1, *y1));
                match mark.kind {
                    MarkKind::Highlight => {
                        painter.rect_filled(
                            rect,
                            CornerRadius::ZERO,
                            egui::Color32::from_rgba_unmultiplied(r, g, b, 90),
                        );
                    }
                    MarkKind::Underline | MarkKind::Strike => {
                        let y = if mark.kind == MarkKind::Underline {
                            rect.bottom() - 1.0
                        } else {
                            rect.center().y
                        };
                        painter.line_segment(
                            [pos2(rect.left(), y), pos2(rect.right(), y)],
                            Stroke::new(2.0, egui::Color32::from_rgb(r, g, b)),
                        );
                    }
                }
            }
        }
    }

    /// Pil kecil: jumlah tanda, simpan, batal.
    pub(crate) fn text_marks_pill(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.text_marks.is_empty() {
            return;
        }
        let count: usize = self.text_marks.iter().map(|m| m.boxes.len()).sum();
        let (mut save, mut cancel) = (false, false);
        egui::Area::new(egui::Id::unique("pil-tanda-teks"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(self.focus_point(canvas).x, canvas.top() + 16.0))
            .show(ui.ctx(), |ui| {
                shell::floating(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!("{count} baris ditandai"));
                        save = dialog::button(ui, Kind::Primary, "Simpan sebagai…").clicked();
                        cancel = dialog::button(ui, Kind::Plain, "Batal").clicked();
                    });
                });
            });
        if cancel {
            self.text_marks.clear();
        } else if save {
            self.save_text_marks();
        }
    }

    fn save_text_marks(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let Some(path) = self.save_picker("tanda", "pdf") else {
            return;
        };
        let result = add_marks(&project.pdf, &self.text_marks)
            .and_then(|bytes| self.write_copy(&path, &bytes));
        match result {
            Ok(()) => {
                self.toast_file("PDF dengan tanda teks disimpan".into(), &path);
                self.text_marks.clear();
            }
            Err(error) => self.toast(error, false),
        }
    }
}

/// Tulis anotasi Highlight, Underline, StrikeOut dengan tampilan (AP) sendiri.
pub fn add_marks(pdf: &[u8], marks: &[TextMark]) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(pdf).map_err(err)?;
    if doc.is_encrypted() {
        return Err("PDF terkunci sandi tidak bisa diubah".into());
    }
    for mark in marks {
        let id = *doc
            .get_pages()
            .get(&(mark.page as u32 + 1))
            .ok_or("Halaman tidak ada")?;
        let (area, rotate) = geometry(&doc, id)?;
        let (m, _, h) = display_matrix(area, rotate);
        // Titik tampilan (asal kiri atas) ke koordinat PDF.
        let pdf_point = |x: f64, y: f64| {
            let (px, py) = (x, h - y);
            [m[0] * px + m[2] * py + m[4], m[1] * px + m[3] * py + m[5]]
        };
        let [r, g, b] = mark.kind.rgb();
        for [x0, y0, x1, y1] in &mark.boxes {
            let tl = pdf_point(*x0, *y0);
            let tr = pdf_point(*x1, *y0);
            let bl = pdf_point(*x0, *y1);
            let br = pdf_point(*x1, *y1);
            let xs = [tl[0], tr[0], bl[0], br[0]];
            let ys = [tl[1], tr[1], bl[1], br[1]];
            let min = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min);
            let max = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max);
            let rect = [min(xs), min(ys), max(xs), max(ys)];
            let drawing = match mark.kind {
                MarkKind::Highlight => format!(
                    "/G gs {r} {g} {b} rg {} {} m {} {} l {} {} l {} {} l h f",
                    tl[0], tl[1], tr[0], tr[1], br[0], br[1], bl[0], bl[1]
                ),
                MarkKind::Underline => format!(
                    "{r} {g} {b} RG 1 w {} {} m {} {} l S",
                    bl[0], bl[1], br[0], br[1]
                ),
                MarkKind::Strike => format!(
                    "{r} {g} {b} RG 1 w {} {} m {} {} l S",
                    (tl[0] + bl[0]) / 2.0,
                    (tl[1] + bl[1]) / 2.0,
                    (tr[0] + br[0]) / 2.0,
                    (tr[1] + br[1]) / 2.0
                ),
            };
            let appearance = doc.add_object(Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Form",
                    "BBox" => rect.iter().map(|v| Object::Real(*v as f32)).collect::<Vec<_>>(),
                    "Resources" => dictionary! {
                        "ExtGState" => dictionary! { "G" => dictionary! { "BM" => "Multiply" } },
                    },
                },
                drawing.into_bytes(),
            ));
            let quad = [tl, tr, bl, br]
                .iter()
                .flatten()
                .map(|v| Object::Real(*v as f32))
                .collect::<Vec<_>>();
            let annotation = doc.add_object(dictionary! {
                "Type" => "Annot",
                "Subtype" => mark.kind.subtype(),
                "Rect" => rect.iter().map(|v| Object::Real(*v as f32)).collect::<Vec<_>>(),
                "QuadPoints" => quad,
                "C" => vec![Object::Real(r), Object::Real(g), Object::Real(b)],
                "F" => 4,
                "P" => id,
                "AP" => dictionary! { "N" => appearance },
            });
            let mut annots = match doc.get_dictionary(id).map_err(err)?.get(b"Annots") {
                Ok(value) => doc
                    .dereference(value)
                    .and_then(|(_, v)| v.as_array())
                    .map_err(err)?
                    .clone(),
                Err(_) => Vec::new(),
            };
            annots.push(annotation.into());
            doc.get_object_mut(id)
                .and_then(Object::as_dict_mut)
                .map_err(err)?
                .set("Annots", annots);
        }
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_page() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
        });
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn marks_become_standard_annotations_in_pdf_space() {
        let marks = [
            TextMark {
                page: 0,
                kind: MarkKind::Highlight,
                boxes: vec![[10.0, 10.0, 90.0, 22.0]],
            },
            TextMark {
                page: 0,
                kind: MarkKind::Strike,
                boxes: vec![[10.0, 30.0, 90.0, 42.0]],
            },
        ];
        let out = add_marks(&blank_page(), &marks).unwrap();
        let doc = Document::load_mem(&out).unwrap();
        let page = *doc.get_pages().get(&1).unwrap();
        let annots = doc
            .get_dictionary(page)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(annots.len(), 2);
        let first = doc
            .get_dictionary(annots[0].as_reference().unwrap())
            .unwrap();
        assert_eq!(
            first.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Highlight"
        );
        // Tampilan: y dari atas 10..22 pada halaman setinggi 100 menjadi 78..90 di PDF.
        let rect: Vec<f32> = first
            .get(b"Rect")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_float().unwrap())
            .collect();
        assert_eq!(rect, vec![10.0, 78.0, 90.0, 90.0]);
        let second = doc
            .get_dictionary(annots[1].as_reference().unwrap())
            .unwrap();
        assert_eq!(
            second.get(b"Subtype").unwrap().as_name().unwrap(),
            b"StrikeOut"
        );
    }

    #[test]
    fn letters_on_one_baseline_make_one_line_box() {
        use crate::extract::{Char, line_boxes};
        use hayro::kurbo::Point;
        let c = |t: &str, x0: f64, x1: f64, y: f64| Char {
            text: t.into(),
            origin: Point::new(x0, y),
            end: Point::new(x1, y),
            size: 10.0,
        };
        let boxes = line_boxes(&[
            c("A", 10.0, 16.0, 50.0),
            c(" ", 16.0, 19.0, 50.0),
            c("B", 19.0, 25.0, 50.5),
            c("C", 10.0, 16.0, 80.0),
        ]);
        assert_eq!(boxes.len(), 2);
        assert_eq!((boxes[0][0], boxes[0][2]), (10.0, 25.0));
        assert!(boxes[1][1] > boxes[0][3]);
    }
}
