//! Layer PDF (konten opsional, OCG): tampilkan atau sembunyikan per layer. Hanya tampilan:
//! byte dokumen di proyek tidak berubah, yang dikirim ke penampil adalah salinan dengan daftar OFF baru.

use std::collections::HashSet;

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Layout, Margin, Rect, Sense, Stroke, Ui, pos2, vec2,
};
use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::dialog;
use crate::panel::width;
use crate::theme::{self, color, palette, tokens};
use crate::viewer::Viewer;

pub struct Layers {
    /// (objek, nama, tampil).
    list: Vec<(ObjectId, String, bool)>,
}

fn dict<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Dictionary> {
    match object {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn refs(doc: &Document, object: Option<&Object>) -> Vec<ObjectId> {
    let Some(object) = object else {
        return Vec::new();
    };
    let array = match object {
        Object::Array(a) => Some(a),
        Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_array().ok()),
        _ => None,
    };
    array
        .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default()
}

/// Daftar layer dokumen dan keadaan awalnya; kosong bila tidak ada konten opsional.
pub fn list(pdf: &[u8]) -> Vec<(ObjectId, String, bool)> {
    let Ok(doc) = Document::load_mem(pdf) else {
        return Vec::new();
    };
    let Some(props) = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"OCProperties").ok())
        .and_then(|o| dict(&doc, o))
    else {
        return Vec::new();
    };
    let config = props.get(b"D").ok().and_then(|o| dict(&doc, o));
    let off: HashSet<_> = refs(&doc, config.and_then(|c| c.get(b"OFF").ok()))
        .into_iter()
        .collect();
    let on: HashSet<_> = refs(&doc, config.and_then(|c| c.get(b"ON").ok()))
        .into_iter()
        .collect();
    let base_off = config
        .and_then(|c| c.get(b"BaseState").ok())
        .and_then(|o| o.as_name().ok())
        == Some(b"OFF".as_slice());
    refs(&doc, props.get(b"OCGs").ok())
        .into_iter()
        .map(|id| {
            let name = doc
                .get_dictionary(id)
                .ok()
                .and_then(|d| d.get(b"Name").ok())
                .and_then(|n| n.as_str().ok())
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_else(|| format!("Layer {}", id.0));
            let shown = if base_off {
                on.contains(&id)
            } else {
                !off.contains(&id)
            };
            (id, name, shown)
        })
        .collect()
}

/// Salinan PDF yang menyembunyikan tepat layer di `hidden`.
pub fn with_hidden(pdf: &[u8], hidden: &[ObjectId]) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(pdf).map_err(|e| e.to_string())?;
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|e| e.to_string())?;
    let props_ref = doc
        .get_dictionary(catalog_id)
        .ok()
        .and_then(|c| c.get(b"OCProperties").ok())
        .and_then(|o| o.as_reference().ok());
    let off = Object::Array(hidden.iter().map(|id| Object::Reference(*id)).collect());
    let set = |props: &mut Dictionary| {
        let mut config = match props.get(b"D") {
            Ok(Object::Dictionary(d)) => d.clone(),
            _ => Dictionary::new(),
        };
        config.set("BaseState", Object::Name(b"ON".to_vec()));
        config.set("OFF", off.clone());
        config.remove(b"ON");
        props.set("D", Object::Dictionary(config));
    };
    match props_ref {
        Some(id) => set(doc.get_dictionary_mut(id).map_err(|e| e.to_string())?),
        None => {
            let catalog = doc
                .get_dictionary_mut(catalog_id)
                .map_err(|e| e.to_string())?;
            let Ok(Object::Dictionary(props)) = catalog.get_mut(b"OCProperties") else {
                return Err("Dokumen tidak punya layer".into());
            };
            set(props);
        }
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Salinan PDF dengan semua halaman diputar `turns` x 90 derajat searah jarum jam dari putaran aslinya.
pub fn with_turn(pdf: &[u8], turns: u8) -> Result<Vec<u8>, String> {
    if turns.is_multiple_of(4) {
        return Ok(pdf.to_vec());
    }
    let mut doc = Document::load_mem(pdf).map_err(|e| e.to_string())?;
    for (_, id) in doc.get_pages() {
        let mut node = id;
        let mut own = 0;
        // Putaran bisa diwarisi dari induk halaman.
        for _ in 0..16 {
            let Ok(d) = doc.get_dictionary(node) else {
                break;
            };
            if let Ok(r) = d.get(b"Rotate").and_then(Object::as_i64) {
                own = r;
                break;
            }
            match d.get(b"Parent").and_then(Object::as_reference) {
                Ok(parent) => node = parent,
                Err(_) => break,
            }
        }
        let turned = (own + 90 * i64::from(turns)).rem_euclid(360);
        doc.get_dictionary_mut(id)
            .map_err(|e| e.to_string())?
            .set("Rotate", Object::Integer(turned));
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

impl Viewer {
    pub(crate) fn open_layers(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let mut list = list(&project.pdf);
        if let Some(hidden) = &self.layer_hidden {
            list.iter_mut().for_each(|l| l.2 = !hidden.contains(&l.0));
        }
        if list.is_empty() {
            self.toast("Dokumen ini tidak punya layer".into(), false);
            return;
        }
        self.layers = Some(Layers { list });
    }

    /// Simpan pilihan layer dari panel dan perbarui tampilan.
    fn show_layers(&mut self) {
        let Some(layers) = &self.layers else {
            return;
        };
        self.layer_hidden = Some(layers.list.iter().filter(|l| !l.2).map(|l| l.0).collect());
        self.refresh_display();
    }

    /// Kirim ke penampil salinan dokumen dengan layer tersembunyi dan putaran tampilan terkini.
    pub(crate) fn refresh_display(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        let result = match &self.layer_hidden {
            Some(hidden) => with_hidden(&project.pdf, hidden),
            None => Ok(project.pdf.to_vec()),
        }
        .and_then(|bytes| with_turn(&bytes, self.view_turn));
        match result {
            Ok(bytes) => self.redisplay(bytes),
            Err(error) => self.toast(error, false),
        }
    }

    /// Putar tampilan 90 derajat searah jarum jam; berkas tidak berubah.
    pub(crate) fn turn_view(&mut self) {
        if self.mode == crate::viewer::Mode::Engineering {
            self.toast("Putar tampilan tersedia di mode Baca".into(), false);
            return;
        }
        self.view_turn = (self.view_turn + 1) % 4;
        self.refresh_display();
        self.toast("Hanya tampilan; berkas tidak berubah".into(), false);
    }

    pub(crate) fn layers_panel(&mut self, ui: &mut Ui, canvas: Rect) {
        if self.layers.is_none() {
            return;
        }
        let t = palette(ui.ctx());
        let height = canvas.height() - 2.0 * tokens::SPACE_4;
        let at = canvas.right_top() + vec2(-tokens::SPACE_4, tokens::SPACE_4);
        let (mut changed, mut close) = (false, false);
        egui::Area::new(egui::Id::unique("panel-layers"))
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
                        (changed, close) = self.layers_content(ui);
                    });
            });
        if changed {
            self.show_layers();
        }
        if close {
            self.layers = None;
        }
    }

    fn layers_content(&mut self, ui: &mut Ui) -> (bool, bool) {
        let t = palette(ui.ctx());
        let Some(layers) = &mut self.layers else {
            return (false, false);
        };
        ui.label(egui::RichText::new("Layer PDF").font(theme::strong(tokens::FONT_HEADING)));
        ui.label(
            egui::RichText::new(format!("{} layer di dokumen ini", layers.list.len()))
                .color(color(t.text_2))
                .size(tokens::FONT_CAPTION),
        );
        ui.add_space(tokens::SPACE_2);
        let mut changed = false;
        let list = (ui.available_height() - tokens::CONTROL_MD - tokens::SPACE_2).max(60.0);
        egui::ScrollArea::vertical()
            .max_height(list)
            .min_scrolled_height(list)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (_, name, shown) in &mut layers.list {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::CheckBox, true, *shown, &*name)
                    });
                    let label = Rect::from_min_max(rect.min, pos2(rect.right() - 52.0, rect.max.y));
                    ui.painter_at(label).text(
                        pos2(rect.left(), rect.center().y),
                        Align2::LEFT_CENTER,
                        &*name,
                        theme::body(tokens::FONT_BODY),
                        color(t.text),
                    );
                    let track = Rect::from_center_size(
                        pos2(rect.right() - 18.0, rect.center().y),
                        vec2(36.0, 20.0),
                    );
                    let fill = if *shown { t.accent } else { t.line };
                    ui.painter().rect_filled(track, 10.0, color(fill));
                    let knob = pos2(
                        if *shown {
                            track.right() - 10.0
                        } else {
                            track.left() + 10.0
                        },
                        track.center().y,
                    );
                    ui.painter().circle_filled(knob, 8.0, color(t.surface));
                    if response.clicked() {
                        *shown = !*shown;
                        changed = true;
                    }
                }
            });
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let (all, none) = ui
            .with_layout(Layout::bottom_up(Align::Min), |ui| {
                dialog::pair_plain(ui, ("Tampilkan semua", true), ("Sembunyikan", true))
            })
            .inner;
        if all || none {
            layers.list.iter_mut().for_each(|l| l.2 = all);
            changed = true;
        }
        (changed, escape)
    }
}

#[cfg(test)]
impl Layers {
    /// Untuk foto layar.
    pub(crate) fn demo() -> Self {
        let names = [
            ("Arsitektur", true),
            ("Struktur", true),
            ("Mekanikal", false),
            ("Elektrikal", false),
        ];
        Self {
            list: names
                .iter()
                .enumerate()
                .map(|(i, (n, on))| ((i as u32 + 1, 0), (*n).to_owned(), *on))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn sample() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let a = doc.add_object(
            lopdf::dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Arsitektur") },
        );
        let b = doc.add_object(
            lopdf::dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Struktur") },
        );
        let pages = doc
            .add_object(lopdf::dictionary! { "Type" => "Pages", "Kids" => vec![], "Count" => 0 });
        let root = doc.add_object(lopdf::dictionary! {
            "Type" => "Catalog", "Pages" => pages,
            "OCProperties" => lopdf::dictionary! {
                "OCGs" => vec![a.into(), b.into()],
                "D" => lopdf::dictionary! { "OFF" => vec![b.into()] },
            },
        });
        doc.trailer.set("Root", root);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn lists_layers_and_hides_chosen_ones() {
        let pdf = sample();
        let layers = list(&pdf);
        let shown: Vec<_> = layers.iter().map(|l| (l.1.as_str(), l.2)).collect();
        assert_eq!(shown, [("Arsitektur", true), ("Struktur", false)]);
        let hidden = [layers[0].0];
        let after = list(&with_hidden(&pdf, &hidden).unwrap());
        let shown: Vec<_> = after.iter().map(|l| l.2).collect();
        assert_eq!(shown, [false, true]);
    }

    /// PDF nyata berlayer: `PDFKILL_LAYER_PDF`. Menyembunyikan semua layer harus mengubah gambar.
    #[test]
    #[ignore]
    fn hiding_layers_changes_the_render() {
        let path = std::env::var("PDFKILL_LAYER_PDF").expect("set PDFKILL_LAYER_PDF");
        let pdf = std::fs::read(path).unwrap();
        let layers = list(&pdf);
        eprintln!(
            "layer: {:?}",
            layers.iter().map(|l| (&l.1, l.2)).collect::<Vec<_>>()
        );
        let hidden: Vec<_> = layers.iter().map(|l| l.0).collect();
        let edited = with_hidden(&pdf, &hidden).unwrap();
        let draw = |bytes: Vec<u8>| {
            crate::render::page_to_pic(std::sync::Arc::new(bytes), 0, 800)
                .unwrap()
                .0
        };
        let (a, b) = (draw(pdf), draw(edited));
        let ink = |p: &crate::ocr::Pic| p.data.iter().filter(|v| **v < 200).count();
        eprintln!("tinta sebelum {} sesudah {}", ink(&a), ink(&b));
        assert!(ink(&b) < ink(&a));
    }
}

#[cfg(test)]
mod turn_tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn turning_adds_to_the_page_rotation_and_wraps() {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let page = doc.add_object(lopdf::dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 100.into(), 200.into()], "Rotate" => 270,
        });
        doc.objects.insert(
            pages,
            lopdf::dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }
                .into(),
        );
        let root = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();
        let turned = Document::load_mem(&with_turn(&pdf, 1).unwrap()).unwrap();
        let rotate = turned
            .get_dictionary(page)
            .unwrap()
            .get(b"Rotate")
            .unwrap()
            .as_i64()
            .unwrap();
        assert_eq!(rotate, 0);
        assert_eq!(with_turn(&pdf, 4).unwrap(), pdf);
    }
}
