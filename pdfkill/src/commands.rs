//! Perintah bernama untuk menyuruh aplikasi yang sedang terbuka dari CLI atau MCP.
//! Perubahan data memakai fungsi model yang sama dengan tombol, jadi satu urungkan.
//!
//! Halaman dihitung mulai 1. Koordinat dalam satuan PDF, asal kiri atas halaman.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::pages::PageOp;
use crate::progress::{self, Shape, StageInput, Stamp};
use crate::report::Report;
use crate::takeoff::{Kind, M_PER_PAPER_PT, Point};
use crate::viewer::{Mode, PanelTab, Viewer};

pub struct Command {
    pub id: &'static str,
    pub help: &'static str,
    /// (nama, tipe JSON Schema, wajib, keterangan)
    pub params: &'static [(&'static str, &'static str, bool, &'static str)],
}

const PAGE: (&str, &str, bool, &str) = ("page", "integer", true, "Nomor halaman, mulai 1");
const IDS: (&str, &str, bool, &str) = ("ids", "array", true, "Daftar id penanda");
const POINTS: (&str, &str, bool, &str) = ("points", "array", true, "Daftar [x, y] satuan PDF");

pub const COMMANDS: &[Command] = &[
    Command {
        id: "app.state",
        help: "Keadaan aplikasi: berkas, halaman, mode, perubahan belum disimpan",
        params: &[],
    },
    Command {
        id: "file.open",
        help: "Buka PDF atau proyek .pkp; ditolak bila ada perubahan belum disimpan",
        params: &[("path", "string", true, "Path lengkap berkas")],
    },
    Command {
        id: "file.save",
        help: "Simpan proyek .pkp",
        params: &[
            (
                "path",
                "string",
                false,
                "Kosong = berkas proyek yang sedang dibuka",
            ),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas lain yang sudah ada",
            ),
        ],
    },
    Command {
        id: "report.excel",
        help: "Ekspor rekap takeoff atau progres ke .xlsx",
        params: &[
            ("kind", "string", true, "takeoff atau progress"),
            ("path", "string", true, "Path lengkap berkas .xlsx"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "report.pdf",
        help: "Salinan PDF dengan penanda progres bertanggal",
        params: &[
            ("path", "string", true, "Path lengkap berkas .pdf baru"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "page.edit",
        help: "Buat PDF baru: rotate, delete, extract, atau duplicate halaman terpilih",
        params: &[
            (
                "op",
                "string",
                true,
                "rotate, delete, extract, atau duplicate",
            ),
            ("pages", "string", true, "Nomor halaman, mis. 1-3,5"),
            ("path", "string", true, "Berkas .pdf hasil"),
            (
                "degrees",
                "integer",
                false,
                "Untuk rotate: 90 (bawaan), -90, atau 180",
            ),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "page.merge",
        help: "Buat PDF baru: dokumen terbuka digabung dengan berkas lain",
        params: &[
            (
                "files",
                "array",
                true,
                "Path PDF yang ditambahkan, berurutan",
            ),
            ("path", "string", true, "Berkas .pdf hasil"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "view.page",
        help: "Tampilkan halaman",
        params: &[PAGE],
    },
    Command {
        id: "edit.undo",
        help: "Urungkan satu langkah (Takeoff atau Progres)",
        params: &[],
    },
    Command {
        id: "edit.redo",
        help: "Ulangi satu langkah",
        params: &[],
    },
    Command {
        id: "takeoff.summary",
        help: "Skala per halaman dan total tiap item takeoff",
        params: &[],
    },
    Command {
        id: "takeoff.set_scale",
        help: "Atur skala cetak 1:n",
        params: &[PAGE, ("ratio", "number", true, "n pada 1:n, mis. 100")],
    },
    Command {
        id: "takeoff.add",
        help: "Tambah ukuran ke item aktif jenis itu (dibuat bila belum ada)",
        params: &[
            PAGE,
            (
                "kind",
                "string",
                true,
                "count, linear, area, segment, circle, atau arc",
            ),
            POINTS,
            ("deduct", "boolean", false, "Ukuran pengurang"),
        ],
    },
    Command {
        id: "progress.summary",
        help: "Persen selesai dan jumlah per tahap tiap halaman",
        params: &[],
    },
    Command {
        id: "progress.list",
        help: "Daftar penanda progres",
        params: &[("page", "integer", false, "Hanya halaman ini")],
    },
    Command {
        id: "progress.set_sheet",
        help: "Atur nama pekerjaan dan tahap satu halaman; tanpa work = hapus pengaturan",
        params: &[
            PAGE,
            ("work", "string", false, "Nama pekerjaan"),
            ("stages", "array", false, "Nama tahap berurutan"),
        ],
    },
    Command {
        id: "progress.add",
        help: "Tambah penanda: point (1 titik), line (2+), poly (3+)",
        params: &[
            PAGE,
            ("shape", "string", true, "point, line, atau poly"),
            POINTS,
            ("stage", "string", false, "Id tahap, bersama date"),
            ("date", "string", false, "YYYY-MM-DD atau hh-bb-tttt"),
        ],
    },
    Command {
        id: "progress.set_date",
        help: "Beri tanggal (tanpa date = hapus) pada penanda di satu halaman",
        params: &[
            IDS,
            ("date", "string", false, "YYYY-MM-DD atau hh-bb-tttt"),
            (
                "stage",
                "string",
                false,
                "Id tahap; wajib untuk memberi tanggal di lembar bertahap",
            ),
        ],
    },
    Command {
        id: "progress.rename",
        help: "Ganti nama penanda; nama kosong = otomatis. Banyak id diberi nomor berurutan",
        params: &[
            IDS,
            (
                "name",
                "string",
                true,
                "Nama, atau awalan bila lebih dari satu",
            ),
            ("start", "integer", false, "Nomor pertama (bawaan 1)"),
        ],
    },
    Command {
        id: "progress.move_point",
        help: "Pindahkan satu titik penanda",
        params: &[
            ("id", "integer", true, "Id penanda"),
            ("index", "integer", true, "Urutan titik, mulai 0"),
            ("point", "array", true, "[x, y] satuan PDF"),
        ],
    },
    Command {
        id: "progress.remove",
        help: "Hapus penanda",
        params: &[IDS],
    },
];

/// Perintah yang mengubah data; ditolak selama ada dialog yang menunggu jawaban.
fn changes(id: &str) -> bool {
    !matches!(
        id,
        "app.state"
            | "takeoff.summary"
            | "progress.summary"
            | "progress.list"
            | "view.page"
            | "report.excel"
            | "report.pdf"
            | "page.edit"
            | "page.merge"
    )
}

struct Params<'a>(&'a Map<String, Value>);

impl Params<'_> {
    fn text(&self, key: &str) -> Option<String> {
        match self.0.get(key)? {
            Value::String(text) => Some(text.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    fn need_text(&self, key: &str) -> Result<String, String> {
        self.text(key)
            .ok_or_else(|| format!("Parameter {key} wajib"))
    }

    fn flag(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    fn list<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<T, String> {
        let value = self
            .0
            .get(key)
            .ok_or_else(|| format!("Parameter {key} wajib"))?;
        serde_json::from_value(value.clone()).map_err(|e| format!("Parameter {key}: {e}"))
    }

    fn points(&self) -> Result<Vec<Point>, String> {
        let points: Vec<Point> = self.list("points")?;
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("Parameter points: angka tidak sah".into());
        }
        Ok(points)
    }

    fn date(&self) -> Result<Option<String>, String> {
        self.text("date")
            .map(|text| {
                progress::parse_date(&text).ok_or_else(|| format!("Tanggal tidak dikenali: {text}"))
            })
            .transpose()
    }
}

impl Viewer {
    /// Indeks halaman (mulai 0) dari parameter `page`.
    fn page_param(&self, params: &Params) -> Result<usize, String> {
        let page = params.0.get("page").and_then(Value::as_u64);
        let count = self.sizes.len();
        match page {
            Some(page) if page >= 1 && page as usize <= count => Ok(page as usize - 1),
            _ => Err(format!("Parameter page harus 1 sampai {count}")),
        }
    }

    pub(crate) fn execute(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        if !COMMANDS.iter().any(|c| c.id == id) {
            return Err(format!("Perintah tidak dikenal: {id}"));
        }
        let empty = Map::new();
        let params = Params(params.as_object().unwrap_or(&empty));
        if changes(id) && (self.dialogs.any_open() || self.recoverable.is_some()) {
            return Err("Aplikasi sedang menunggu jawaban dialog".into());
        }
        if id == "app.state" {
            return Ok(self.state_value());
        }
        if id == "file.open" {
            return self.command_open(PathBuf::from(params.need_text("path")?));
        }
        if self.project.is_none() || self.sizes.is_empty() {
            return Err("Belum ada dokumen yang siap".into());
        }
        let count = self.sizes.len();
        match id {
            "file.save" => self.command_save(params.text("path"), params.flag("overwrite")),
            "report.excel" => {
                let report = match params.need_text("kind")?.as_str() {
                    "takeoff" => Report::Takeoff,
                    "progress" => Report::Progress,
                    _ => return Err("kind harus takeoff atau progress".into()),
                };
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
                {
                    return Err("Nama berkas harus berakhiran .xlsx".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                self.export_report(report, &path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "report.pdf" => {
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                {
                    return Err("Nama berkas harus berakhiran .pdf".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                let pages = self.export_progress_pdf(&path)?;
                Ok(json!({ "saved": path.display().to_string(), "pages": pages }))
            }
            "page.edit" | "page.merge" => {
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                {
                    return Err("Nama berkas harus berakhiran .pdf".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                if id == "page.merge" {
                    let files: Vec<PathBuf> = params.list("files")?;
                    self.write_pages(PageOp::Merge, "", 0, &files, &path)?;
                } else {
                    let op = match params.need_text("op")?.as_str() {
                        "rotate" => PageOp::Rotate,
                        "delete" => PageOp::Delete,
                        "extract" => PageOp::Extract,
                        "duplicate" => PageOp::Duplicate,
                        _ => return Err("op harus rotate, delete, extract, atau duplicate".into()),
                    };
                    let degrees = params
                        .0
                        .get("degrees")
                        .and_then(Value::as_i64)
                        .unwrap_or(90);
                    self.write_pages(op, &params.need_text("pages")?, degrees, &[], &path)?;
                }
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "view.page" => {
                let page = self.page_param(&params)?;
                self.go_to(page);
                Ok(json!({ "page": page + 1 }))
            }
            "edit.undo" | "edit.redo" => {
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let label = if id == "edit.undo" {
                    project.undo()
                } else {
                    project.redo()
                };
                self.drawing.cancel();
                self.drawing.selected = None;
                self.forget_missing_marks();
                Ok(json!({ "step": label }))
            }
            "takeoff.summary" => Ok(self.takeoff_value()),
            "takeoff.set_scale" => {
                let page = self.page_param(&params)?;
                let ratio = params
                    .0
                    .get("ratio")
                    .and_then(Value::as_f64)
                    .filter(|r| r.is_finite() && *r > 0.0)
                    .ok_or("Parameter ratio harus angka lebih dari 0")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                project
                    .takeoff
                    .set_scale(page, ratio * M_PER_PAPER_PT, count);
                Ok(self.takeoff_value())
            }
            "takeoff.add" => {
                let page = self.page_param(&params)?;
                let kind: Kind = params.list("kind")?;
                let points = params.points()?;
                let enough = match kind {
                    Kind::Count => points.len() == 1,
                    Kind::Segment | Kind::Circle => points.len() == 2,
                    Kind::Arc => points.len() == 3,
                    Kind::Linear | Kind::Area => points.len() >= kind.min_points(),
                };
                if !enough {
                    return Err("Jumlah titik tidak sesuai jenis ukuran".into());
                }
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let item = project.takeoff.ensure_item(kind);
                let before = project.takeoff.data.measures.len();
                project
                    .takeoff
                    .add_measure(item, page, points, params.flag("deduct"));
                let added = project.takeoff.data.measures.get(before);
                let added = added.ok_or("Ukuran ditolak (item terkunci atau titik tidak sah)")?;
                Ok(json!({ "id": added.id, "item": item }))
            }
            "progress.summary" => Ok(self.progress_value()),
            "progress.list" => {
                let only = match params.0.get("page") {
                    Some(_) => Some(self.page_param(&params)?),
                    None => None,
                };
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let items: Vec<Value> = project
                    .progress
                    .data
                    .items
                    .iter()
                    .filter(|m| only.is_none_or(|page| m.page == page))
                    .map(|m| {
                        json!({
                            "id": m.id, "page": m.page + 1, "shape": m.shape, "name": m.name(),
                            "date": m.date, "stages": m.st, "points": m.pts,
                        })
                    })
                    .collect();
                Ok(json!({ "items": items }))
            }
            "progress.set_sheet" => {
                let page = self.page_param(&params)?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let sheet = match params.text("work") {
                    Some(work) => {
                        let names: Vec<String> = params.list("stages")?;
                        let old = project.progress.sheet(page).cloned();
                        let rows: Vec<StageInput> = names
                            .iter()
                            .enumerate()
                            .map(|(i, name)| {
                                // Nama yang sama mempertahankan tanggal dan warnanya.
                                let kept = old.as_ref().and_then(|s| {
                                    s.stages
                                        .iter()
                                        .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
                                });
                                StageInput {
                                    id: kept.map(|s| s.id.clone()),
                                    name: name.clone(),
                                    color: kept.map_or_else(
                                        || progress::PALETTE[i % progress::PALETTE.len()].into(),
                                        |s| s.color.clone(),
                                    ),
                                }
                            })
                            .collect();
                        Some(progress::build_sheet(&work, &rows)?)
                    }
                    None => None,
                };
                project.progress.set_sheet(page, sheet);
                self.stop_brush();
                let sheet = self.project.as_ref().and_then(|p| p.progress.sheet(page));
                Ok(json!({ "sheet": sheet }))
            }
            "progress.add" => {
                let page = self.page_param(&params)?;
                let shape: Shape = params.list("shape")?;
                let points = params.points()?;
                let size = self.sizes[page];
                let date = params.date()?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let stamp = match (params.text("stage"), date) {
                    (Some(stage), Some(date)) => {
                        let known = project
                            .progress
                            .sheet(page)
                            .is_some_and(|s| s.stages.iter().any(|s| s.id == stage));
                        if !known {
                            return Err("Tahap tidak ada di halaman ini".into());
                        }
                        Some(Stamp { stage, date })
                    }
                    (None, None) => None,
                    _ => return Err("stage dan date diisi bersama, atau tidak keduanya".into()),
                };
                let extra = if shape == Shape::Point {
                    let size = (size.0 as f64, size.1 as f64);
                    progress::point_extra(project.progress.auto_radius(page, size))
                } else {
                    Map::new()
                };
                let added = project
                    .progress
                    .add(page, shape, points, extra, stamp.as_ref())
                    .ok_or("Jumlah titik tidak sesuai bentuk")?;
                project.progress.set_shown(true);
                Ok(json!({ "id": added }))
            }
            "progress.set_date" => {
                let ids: BTreeSet<u64> = params.list("ids")?;
                let date = params.date()?;
                let stage = params.text("stage");
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if let Some(missing) = ids
                    .iter()
                    .find(|&&id| project.progress.marker(id).is_none())
                {
                    return Err(format!("Penanda {missing} tidak ada"));
                }
                let changed = project
                    .progress
                    .set_date(&ids, date.as_deref(), stage.as_deref())?;
                Ok(json!({ "changed": changed }))
            }
            "progress.rename" => {
                let ids: BTreeSet<u64> = params.list("ids")?;
                let name = params.need_text("name")?;
                let start = params.0.get("start").and_then(Value::as_u64).unwrap_or(1);
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if let Some(missing) = ids
                    .iter()
                    .find(|&&id| project.progress.marker(id).is_none())
                {
                    return Err(format!("Penanda {missing} tidak ada"));
                }
                let changed = match ids.first() {
                    Some(&id) if ids.len() == 1 => project.progress.rename(&[(id, name)])?,
                    _ => project.progress.name_in_order(&ids, &name, start)?,
                };
                Ok(json!({ "changed": changed }))
            }
            "progress.move_point" => {
                let id: u64 = params.list("id")?;
                let index: usize = params.list("index")?;
                let point: Point = params.list("point")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let known = project
                    .progress
                    .marker(id)
                    .is_some_and(|m| index < m.pts.len());
                if !known {
                    return Err("Penanda atau titik itu tidak ada".into());
                }
                let changed = project.progress.move_vertex(id, index, point);
                Ok(json!({ "changed": changed }))
            }
            "progress.remove" => {
                let ids: BTreeSet<u64> = params.list("ids")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let changed = project.progress.remove(&ids);
                self.forget_missing_marks();
                Ok(json!({ "changed": changed }))
            }
            _ => Err(format!("Perintah belum dibuat: {id}")),
        }
    }

    fn state_value(&self) -> Value {
        let project = self.project.as_ref();
        json!({
            "file": project.map(|p| p.path.as_ref().unwrap_or(&p.source_path).display().to_string()),
            "ready": project.is_some() && !self.sizes.is_empty(),
            "error": self.error,
            "dirty": project.is_some_and(|p| p.dirty()),
            "pages": self.sizes.len(),
            "page": (!self.sizes.is_empty()).then(|| self.page_at(self.center.1) + 1),
            "mode": match self.mode {
                Mode::Engineering => "engineering",
                Mode::Edit => "edit",
                Mode::Read => "read",
            },
            "tab": match self.tab {
                PanelTab::Takeoff => "takeoff",
                PanelTab::Progress => "progress",
            },
            "canUndo": project.is_some_and(|p| p.can_undo()),
            "canRedo": project.is_some_and(|p| p.can_redo()),
            "dialog": self.dialogs.any_open() || self.recoverable.is_some(),
        })
    }

    fn takeoff_value(&self) -> Value {
        let Some(project) = &self.project else {
            return Value::Null;
        };
        let takeoff = &project.takeoff;
        let items: Vec<Value> = takeoff
            .data
            .items
            .iter()
            .map(|item| {
                let t = takeoff.totals(item.id);
                json!({
                    "id": item.id, "name": item.name, "kind": item.kind, "count": t.count,
                    "unscaled": t.unscaled, "value": t.value, "final": t.amount,
                    "unit": t.unit.map(|u| u.label()),
                })
            })
            .collect();
        let scales: Map<String, Value> = (0..self.sizes.len())
            .filter_map(|page| {
                let ratio = takeoff.scale_of(page)? / M_PER_PAPER_PT;
                Some(((page + 1).to_string(), json!(ratio)))
            })
            .collect();
        json!({ "scaleRatio": scales, "items": items })
    }

    fn progress_value(&self) -> Value {
        let Some(project) = &self.project else {
            return Value::Null;
        };
        let marks = &project.progress;
        let pages: BTreeSet<usize> = marks
            .data
            .items
            .iter()
            .map(|m| m.page)
            .chain(marks.data.sheets.keys().filter_map(|k| k.parse().ok()))
            .collect();
        let rows: Vec<Value> = pages
            .into_iter()
            .map(|page| {
                let s = marks.summary(page);
                let sheet = marks.sheet(page);
                let stages: Vec<Value> = sheet
                    .iter()
                    .flat_map(|sheet| &sheet.stages)
                    .zip(&s.stage_counts)
                    .map(|(stage, count)| {
                        json!({ "id": stage.id, "name": stage.name, "count": count })
                    })
                    .collect();
                json!({
                    "page": page + 1, "work": sheet.map(|s| &s.work), "total": s.total,
                    "dated": s.dated, "percent": s.overall, "stages": stages,
                })
            })
            .collect();
        json!({ "pages": rows })
    }

    fn command_open(&mut self, path: PathBuf) -> Result<Value, String> {
        if self.project.as_ref().is_some_and(|p| p.dirty()) {
            return Err("Ada perubahan belum disimpan; simpan atau urungkan dulu".into());
        }
        if !path.is_file() {
            return Err(format!("Berkas tidak ada: {}", path.display()));
        }
        self.open(path);
        match &self.error {
            Some(error) => Err(error.clone()),
            None => Ok(json!({ "opening": true })),
        }
    }

    fn command_save(&mut self, path: Option<String>, overwrite: bool) -> Result<Value, String> {
        let current = self.project.as_ref().and_then(|p| p.path.clone());
        let path = match path {
            Some(path) => {
                let path = PathBuf::from(path);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pkp"))
                {
                    return Err("Nama berkas harus berakhiran .pkp".into());
                }
                if path.exists() && current.as_ref() != Some(&path) && !overwrite {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                path
            }
            None => current.ok_or("Dokumen belum punya berkas proyek; isi path")?,
        };
        self.write_project(&path)?;
        Ok(json!({ "saved": path.display().to_string() }))
    }
}
