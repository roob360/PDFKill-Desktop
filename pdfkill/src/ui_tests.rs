//! Tes antarmuka tanpa jendela: klik widget menurut nama, periksa keadaan.

use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::measure::{Projection, Tool};
use crate::viewer::{Mode, Viewer};

/// PDF kecil dua halaman untuk dibuka oleh aplikasi.
fn sample() -> std::path::PathBuf {
    use lopdf::{Document, Object, dictionary, text_string};
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let kids: Vec<Object> = (0..2)
            .map(|_| {
                let page = dictionary! { "Type" => "Page", "Parent" => pages_id };
                doc.add_object(page).into()
            })
            .collect();
        let (first, second) = (kids[0].clone(), kids[1].clone());
        doc.objects.insert(
            pages_id,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => 2,
                "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
            }
            .into(),
        );
        let root = doc.new_object_id();
        let chapter = doc.new_object_id();
        let child = doc.add_object(dictionary! {
            "Title" => text_string("Pasal"), "Dest" => vec![second, "Fit".into()],
        });
        doc.objects.insert(
            chapter,
            dictionary! {
                "Title" => text_string("Bab"), "First" => child, "Count" => -1,
                "Dest" => vec![first, "Fit".into()],
            }
            .into(),
        );
        doc.objects.insert(
            root,
            dictionary! { "Type" => "Outlines", "First" => chapter }.into(),
        );
        let catalog = doc.add_object(
            dictionary! { "Type" => "Catalog", "Pages" => pages_id, "Outlines" => root },
        );
        doc.trailer.set("Root", catalog);
        let path = std::env::temp_dir().join(format!("pdfkill-uji-{}.pdf", std::process::id()));
        doc.save(&path).unwrap();
        path
    })
    .clone()
}

/// Aplikasi dengan dokumen terbuka.
fn app() -> Harness<'static, Option<Viewer>> {
    app_with(sample())
}

fn app_with(file: std::path::PathBuf) -> Harness<'static, Option<Viewer>> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .wgpu()
        .build_ui_state(
            move |ui, state: &mut Option<Viewer>| {
                // Bingkai pertama hanya memasang huruf dan tema.
                match state {
                    None => {
                        crate::theme::install(ui.ctx());
                        egui_extras::install_image_loaders(ui.ctx());
                        *state = Some(Viewer::new(ui.ctx().clone(), Some(file.clone())));
                    }
                    Some(viewer) => viewer.show(ui),
                }
            },
            None,
        );
    let start = Instant::now();
    while viewer(&harness).sizes.is_empty() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "dokumen tidak terbuka"
        );
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
    harness.run_steps(3);
    harness
}

fn viewer<'a>(harness: &'a Harness<'static, Option<Viewer>>) -> &'a Viewer {
    harness.state().as_ref().expect("aplikasi belum siap")
}

/// Klik tombol menurut nama (judul panel bisa bernama sama, jadi dibatasi ke tombol).
fn click(harness: &mut Harness<'static, Option<Viewer>>, label: &str) {
    harness
        .get_by_role_and_label(egui::Role::Button, label)
        .click();
    harness.run_steps(3);
}

fn press(harness: &mut Harness<'static, Option<Viewer>>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run_steps(3);
}

#[test]
fn logo_menu_switches_mode_even_over_the_dock() {
    let mut app = app();
    assert_eq!(viewer(&app).mode, Mode::Read);
    click(&mut app, "Menu aplikasi");
    click(&mut app, "Engineering");
    assert_eq!(viewer(&app).mode, Mode::Engineering);
    // Dock mode baru tampil utuh sampai kelompok terakhir.
    app.get_by_label("Laporan");
    app.get_by_label("Otomatis");
}

#[test]
fn read_and_edit_modes_use_the_ribbon() {
    use crate::ribbon::Tab;
    use crate::viewer::Mode;
    let mut app = app();
    // Mode Baca: diciutkan sebagai bawaan.
    assert_eq!(viewer(&app).mode, Mode::Read);
    let compact = viewer(&app).ribbon_height();
    click(&mut app, "Kelompok Teks");
    click(&mut app, "Cari");
    assert!(viewer(&app).find.open);
    press(&mut app, Modifiers::NONE, Key::Escape);
    click(&mut app, "Bentangkan ribbon");
    assert!(viewer(&app).ribbon_height() > compact + 40.0);

    press(&mut app, Modifiers::COMMAND, Key::Num2);
    // Ganti mode selalu kembali ke Beranda; tab Halaman dipilih sendiri.
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Home);
    viewer_mut(&mut app).ribbon.other = Some(Tab::Pages);
    app.run_steps(3);
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Pages);
    app.get_by_label("Potong jadi halaman");
    click(&mut app, "Anotasi");
    app.get_by_label("Garis bawah");

    // Pindah mode kembali ke tab bawaan dan menutup flyout.
    press(&mut app, Modifiers::COMMAND, Key::Num1);
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Home);
    assert_eq!(viewer(&app).ribbon.open, None);
}

#[test]
fn hand_tool_snap_find_and_close() {
    let mut app = app();
    // Mode Baca diciutkan sebagai bawaan.
    click(&mut app, "Bentangkan ribbon");
    click(&mut app, "Geser");
    assert_eq!(viewer(&app).drawing.tool, Tool::Hand);
    click(&mut app, "Pilih");
    assert_eq!(viewer(&app).drawing.tool, Tool::Select);

    press(&mut app, Modifiers::COMMAND, Key::Num3);
    assert!(viewer(&app).snap_on);
    click(&mut app, "Snap (F9)");
    assert!(!viewer(&app).snap_on);
    press(&mut app, Modifiers::NONE, Key::F9);
    assert!(viewer(&app).snap_on);

    press(&mut app, Modifiers::COMMAND, Key::F);
    assert!(viewer(&app).find.open);
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert!(!viewer(&app).find.open);

    let zoom = viewer(&app).zoom;
    click(&mut app, "Perbesar (Ctrl +)");
    assert!(viewer(&app).zoom > zoom);

    click(&mut app, "Tutup dokumen");
    assert!(viewer(&app).sizes.is_empty() && viewer(&app).name.is_empty());
    app.get_by_label("Buka berkas");
}

#[test]
fn fitted_page_follows_room_but_manual_zoom_is_kept() {
    let mut app = app();
    // Persempit sampai lebar menentukan ukuran pas.
    app.set_size(egui::vec2(560.0, 900.0));
    app.run_steps(3);
    let before = viewer(&app).zoom;
    click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
    assert!(viewer(&app).zoom < before);
    click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
    assert!((viewer(&app).zoom - before).abs() < 1e-6);

    press(&mut app, Modifiers::COMMAND, Key::Plus);
    let manual = viewer(&app).zoom;
    click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
    assert_eq!(viewer(&app).zoom, manual);
}

#[test]
fn sidebar_shows_thumbnails_jumps_and_lists_contents() {
    use crate::sidebar::{Contents, Tab};
    let mut app = app();
    assert!(viewer(&app).sidebar.shown, "bawaan terbuka");
    click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
    let without = viewer(&app).left_inset();
    let fitted_zoom = viewer(&app).zoom;
    click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
    assert!(viewer(&app).sidebar.shown);
    assert!(
        viewer(&app).zoom <= fitted_zoom,
        "halaman tetap pas di ruang yang menyempit"
    );
    assert!(
        viewer(&app).left_inset() > without,
        "dock dan halaman bergeser"
    );

    let start = Instant::now();
    while viewer(&app).sidebar.thumbs.len() < 2 {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "thumbnail tidak muncul"
        );
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }

    let before = viewer(&app).center.1;
    click(&mut app, "Halaman 2");
    assert!(viewer(&app).center.1 > before, "pindah ke halaman 2");

    click(&mut app, "Isi");
    assert_eq!(viewer(&app).sidebar.tab, Tab::Contents);
    let start = Instant::now();
    while !matches!(viewer(&app).sidebar.contents, Contents::Ready { .. }) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "daftar isi tidak terbaca"
        );
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }
    app.run_steps(2);
    // Induk tertutup sejak awal; klik segitiganya membuka anak.
    app.get_by_label("Bab");
    assert!(app.query_by_label("Pasal").is_none());
    let row = app.get_by_label("Bab").rect();
    let triangle = egui::pos2(row.left() + 12.0, row.center().y);
    for pressed in [true, false] {
        app.event(egui::Event::PointerMoved(triangle));
        app.event(egui::Event::PointerButton {
            pos: triangle,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    app.run_steps(3);
    let before = viewer(&app).center.1;
    click(&mut app, "Pasal");
    assert!(viewer(&app).center.1 != before || viewer(&app).page_at(before) == 1);
    assert_eq!(viewer(&app).page_at(viewer(&app).center.1), 1);

    click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
    assert!(!viewer(&app).sidebar.shown);
}

/// Gambar tampilan tanpa jendela untuk dicek mata:
/// `PDFKILL_FOTO=<folder> PDFKILL_FOTO_PDF=<berkas> cargo test --release foto -- --ignored`
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    let file = std::env::var("PDFKILL_FOTO_PDF").map_or_else(|_| sample(), Into::into);
    std::fs::create_dir_all(&folder).unwrap();
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let mut app = app_with(file.clone());
        app.ctx.set_theme(theme);
        // Tunggu render dan thumbnail selesai.
        let shot = |app: &mut Harness<'static, Option<Viewer>>, name: &str| {
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(30));
                app.step();
            }
            let image = app.render().expect("render");
            let tone = format!("{theme:?}").to_lowercase();
            image
                .save(folder.join(format!("{name}-{tone}.png")))
                .unwrap();
        };
        click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
        shot(&mut app, "halaman");
        click(&mut app, "Isi");
        shot(&mut app, "isi");
        click(&mut app, "Panel lembar: tampilkan atau sembunyikan");
        press(&mut app, Modifiers::COMMAND, Key::Num3);
        click(&mut app, "Ukur");
        click(&mut app, "Sematkan");
        shot(&mut app, "semat");
    }
}

type App = Harness<'static, Option<Viewer>>;

/// Tombol paling bawah bernama itu; akses cepat juga punya "Simpan".
fn click_in_dialog(app: &mut App, label: &str) {
    app.get_all_by_label(label)
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("tombol dialog")
        .click();
    app.run_steps(3);
}

fn viewer_mut(app: &mut App) -> &mut Viewer {
    app.state_mut().as_mut().expect("aplikasi belum siap")
}

/// Letak titik halaman di layar.
fn at(app: &App, page: usize, p: [f64; 2]) -> egui::Pos2 {
    let v = viewer(app);
    let view = Projection {
        focus: v.focus_point(v.canvas_rect),
        center: v.center,
        zoom: v.zoom,
    };
    v.to_screen(&view, page, p)
}

fn button(app: &mut App, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) {
    app.event(egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
    app.step();
}

fn click_at(app: &mut App, page: usize, p: [f64; 2], which: egui::PointerButton) {
    let pos = at(app, page, p);
    app.event(egui::Event::PointerMoved(pos));
    app.step();
    button(app, pos, which, true);
    button(app, pos, which, false);
    // Lewati jendela klik ganda.
    app.run_steps(3);
}

fn tap(app: &mut App, p: [f64; 2]) {
    click_at(app, 0, p, egui::PointerButton::Primary);
}

fn type_in(app: &mut App, text: &str) {
    app.event(egui::Event::Text(text.into()));
    app.run_steps(2);
}

fn takeoff(app: &App) -> &crate::takeoff::Takeoff {
    &viewer(app).project.as_ref().expect("proyek").takeoff
}

/// Mode Engineering dengan skala 1:100 di semua halaman.
fn engineering() -> App {
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num3);
    app.run_steps(3);
    viewer_mut(&mut app).open_ratio();
    app.run_steps(3);
    type_in(&mut app, "1:100");
    press(&mut app, Modifiers::NONE, Key::Enter);
    assert_eq!(takeoff(&app).data.scales.len(), 2);
    app
}

const S100: f64 = 100.0 * crate::takeoff::M_PER_PAPER_PT;

#[test]
fn line_area_count_totals_undo_and_delete() {
    let mut app = engineering();

    press(&mut app, Modifiers::NONE, Key::L);
    tap(&mut app, [100.0, 300.0]);
    tap(&mut app, [300.0, 300.0]);
    assert!(takeoff(&app).data.measures.is_empty(), "belum selesai");
    press(&mut app, Modifiers::NONE, Key::Enter);
    let line = takeoff(&app).data.measures[0].clone();
    assert!((takeoff(&app).quantity(&line).unwrap() - 200.0 * S100).abs() < 0.05);

    // Luas, diselesaikan dengan klik kanan; Backspace membuang titik salah.
    press(&mut app, Modifiers::NONE, Key::A);
    for p in [
        [100.0, 400.0],
        [200.0, 400.0],
        [200.0, 500.0],
        [400.0, 400.0],
    ] {
        tap(&mut app, p);
    }
    press(&mut app, Modifiers::NONE, Key::Backspace);
    tap(&mut app, [100.0, 500.0]);
    click_at(&mut app, 0, [150.0, 450.0], egui::PointerButton::Secondary);
    let area = takeoff(&app).data.measures[1].clone();
    assert_eq!(area.pts.len(), 4);
    let expected = 100.0 * 100.0 * S100 * S100;
    assert!((takeoff(&app).quantity(&area).unwrap() - expected).abs() < 0.2);

    press(&mut app, Modifiers::NONE, Key::C);
    tap(&mut app, [100.0, 600.0]);
    tap(&mut app, [200.0, 600.0]);
    assert_eq!(takeoff(&app).data.items.len(), 3);
    assert_eq!(takeoff(&app).data.measures.len(), 4);

    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(takeoff(&app).data.measures.len(), 3);
    press(&mut app, Modifiers::COMMAND, Key::Y);
    assert_eq!(takeoff(&app).data.measures.len(), 4);

    // Pilih garis lalu hapus.
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert_eq!(viewer(&app).drawing.tool, Tool::Select);
    tap(&mut app, [200.0, 300.0]);
    assert_eq!(viewer(&app).drawing.selected, Some(line.id));
    press(&mut app, Modifiers::NONE, Key::Delete);
    assert!(takeoff(&app).data.measures.iter().all(|m| m.id != line.id));
    // Tombol di toast (paling bawah); akses cepat juga bernama "Urungkan".
    app.get_all_by_label("Urungkan")
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("tombol toast")
        .click();
    app.run_steps(3);
    assert!(takeoff(&app).data.measures.iter().any(|m| m.id == line.id));

    let table = viewer(&app).table();
    assert!(table.contains("Garis 1\tGaris\t7,06\tm"), "{table}");
}

#[test]
fn deduct_calibrate_and_escape_order() {
    let mut app = engineering();
    press(&mut app, Modifiers::NONE, Key::S);
    tap(&mut app, [100.0, 300.0]);
    tap(&mut app, [200.0, 300.0]);
    type_in(&mut app, "5 m");
    press(&mut app, Modifiers::NONE, Key::Enter);
    let scale = takeoff(&app).scale_of(0).unwrap();
    assert!((scale - 0.05).abs() < 0.0005, "{scale}");
    assert_eq!(viewer(&app).drawing.tool, Tool::Select);

    press(&mut app, Modifiers::NONE, Key::C);
    press(&mut app, Modifiers::NONE, Key::D);
    tap(&mut app, [100.0, 400.0]);
    assert!(takeoff(&app).data.measures[0].deduct);

    press(&mut app, Modifiers::NONE, Key::L);
    tap(&mut app, [100.0, 500.0]);
    let steps = [
        (0, true, Tool::Linear),
        (0, false, Tool::Linear),
        (0, false, Tool::Select),
    ];
    for expected in steps {
        press(&mut app, Modifiers::NONE, Key::Escape);
        let d = &viewer(&app).drawing;
        assert_eq!((d.points.len(), d.deduct, d.tool), expected);
    }
}

#[test]
fn item_properties_change_totals() {
    let mut app = engineering();
    click(&mut app, "+ Item");
    click(&mut app, "Tambah item Garis");
    assert_eq!(viewer(&app).drawing.tool, Tool::Linear);
    tap(&mut app, [100.0, 300.0]);
    tap(&mut app, [200.0, 300.0]);
    press(&mut app, Modifiers::NONE, Key::Enter);
    let item = takeoff(&app).data.items[0].id;

    click(&mut app, "Properti");
    app.get_by_role_and_label(egui::Role::TextInput, "Tinggi (m)")
        .focus();
    app.run_steps(2);
    type_in(&mut app, "3");
    click_in_dialog(&mut app, "Simpan");
    let totals = takeoff(&app).totals(item);
    assert_eq!(totals.unit, Some(crate::takeoff::Unit::Square));
    assert!((totals.amount - 100.0 * S100 * 3.0).abs() < 0.1);
}

#[test]
fn unsaved_changes_are_protected_and_saved_project_reopens() {
    let mut app = engineering();
    press(&mut app, Modifiers::NONE, Key::C);
    tap(&mut app, [100.0, 300.0]);

    click(&mut app, "Tutup dokumen");
    assert!(!viewer(&app).sizes.is_empty(), "belum ditutup");
    click(&mut app, "Batal");
    assert!(!viewer(&app).sizes.is_empty());

    // Berkas tujuan sudah ditentukan agar tidak memunculkan dialog sistem.
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-ui.pkp");
    viewer_mut(&mut app).project.as_mut().unwrap().path = Some(target.clone());
    press(&mut app, Modifiers::COMMAND, Key::S);
    assert!(!viewer(&app).project.as_ref().unwrap().dirty());
    click(&mut app, "Tutup dokumen");
    assert!(
        viewer(&app).sizes.is_empty(),
        "tersimpan, langsung tertutup"
    );

    viewer_mut(&mut app).open(target);
    let start = Instant::now();
    while viewer(&app).sizes.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }
    app.run_steps(3);
    assert_eq!(viewer(&app).mode, Mode::Engineering);
    assert_eq!(takeoff(&app).data.measures.len(), 1);

    press(&mut app, Modifiers::NONE, Key::C);
    tap(&mut app, [150.0, 300.0]);
    click(&mut app, "Tutup dokumen");
    click(&mut app, "Jangan simpan");
    assert!(viewer(&app).sizes.is_empty());
}

/// Gambar layar Takeoff: `PDFKILL_FOTO=<folder> PDFKILL_FOTO_PKP=<berkas.pkp> cargo test --release foto_takeoff -- --ignored`
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_takeoff() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let shot = |app: &mut App, name: &str| {
        for _ in 0..80 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        let image = app.render().expect("render");
        image.save(folder.join(format!("{name}.png"))).unwrap();
    };
    if let Ok(project) = std::env::var("PDFKILL_FOTO_PKP") {
        let mut app = app_with(project.into());
        app.run_steps(3);
        shot(&mut app, "proyek");
        // Halaman dengan ukuran terbanyak, untuk memeriksa letaknya pada gambar.
        let mut count = std::collections::BTreeMap::new();
        for m in &takeoff(&app).data.measures {
            *count.entry(m.page).or_insert(0) += 1;
        }
        let page = count.into_iter().max_by_key(|&(_, n)| n).unwrap().0;
        viewer_mut(&mut app).go_to(page);
        shot(&mut app, "proyek-ukuran");
        let v = viewer_mut(&mut app);
        v.zoom_around(egui::Vec2::ZERO, 2.5);
        shot(&mut app, "proyek-perbesar");
    }
    let mut app = engineering();
    app.ctx.set_theme(egui::Theme::Light);
    press(&mut app, Modifiers::NONE, Key::A);
    for p in [
        [80.0, 200.0],
        [380.0, 200.0],
        [380.0, 450.0],
        [250.0, 450.0],
        [250.0, 330.0],
        [80.0, 330.0],
    ] {
        tap(&mut app, p);
    }
    press(&mut app, Modifiers::NONE, Key::Enter);
    press(&mut app, Modifiers::NONE, Key::C);
    for p in [[450.0, 220.0], [500.0, 220.0], [450.0, 300.0]] {
        tap(&mut app, p);
    }
    press(&mut app, Modifiers::NONE, Key::L);
    for p in [[80.0, 520.0], [300.0, 520.0], [300.0, 620.0]] {
        tap(&mut app, p);
    }
    shot(&mut app, "menggambar");
    press(&mut app, Modifiers::NONE, Key::Enter);
    press(&mut app, Modifiers::NONE, Key::Escape);
    tap(&mut app, [150.0, 250.0]);
    shot(&mut app, "terpilih");
    press(&mut app, Modifiers::NONE, Key::S);
    tap(&mut app, [100.0, 700.0]);
    tap(&mut app, [300.0, 700.0]);
    shot(&mut app, "kalibrasi");
}

#[test]
fn crash_leaves_recovery_that_is_offered_again() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-pemulihan-ui");
    let _ = std::fs::remove_dir_all(&folder);
    let count = || std::fs::read_dir(&folder).map_or(0, Iterator::count);
    let reopen = |app: &mut App| {
        viewer_mut(app).recovery_folder = Some(folder.clone());
        viewer_mut(app).open(sample());
        let start = Instant::now();
        while viewer(app).sizes.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
            app.step();
        }
        app.run_steps(3);
    };

    let mut first = engineering();
    viewer_mut(&mut first).recovery_folder = Some(folder.clone());
    press(&mut first, Modifiers::NONE, Key::C);
    tap(&mut first, [100.0, 300.0]);
    assert_eq!(count(), 1);
    drop(first); // aplikasi mati tanpa menyimpan

    let mut second = app();
    reopen(&mut second);
    assert!(viewer(&second).recoverable.is_some());
    // Esc tidak boleh membuang tawaran.
    press(&mut second, Modifiers::NONE, Key::Escape);
    assert!(viewer(&second).recoverable.is_some());
    click(&mut second, "Pulihkan");
    assert!(viewer(&second).project.as_ref().unwrap().dirty());
    assert_eq!(takeoff(&second).data.items.len(), 1);
    assert_eq!(count(), 1);

    // Sengaja tidak disimpan: salinan ikut dibuang.
    click(&mut second, "Tutup dokumen");
    click(&mut second, "Jangan simpan");
    assert_eq!(count(), 0);
}

/// Ortho tidak mematikan snap: garis tetap lurus dan berakhir tepat di garis gambar.
#[test]
fn ortho_end_point_still_snaps_to_the_drawing() {
    use hayro::kurbo::Point as P;
    let mut app = engineering();
    let wall = [P::new(300.0, 100.0), P::new(300.0, 500.0)];
    let index = crate::snap::SnapIndex::new(&[], vec![wall]);
    viewer_mut(&mut app)
        .snaps
        .insert(0, std::sync::Arc::new(index));
    viewer_mut(&mut app).ortho_on = true;
    press(&mut app, Modifiers::NONE, Key::L);
    tap(&mut app, [100.0, 200.0]);
    tap(&mut app, [296.0, 204.0]);
    press(&mut app, Modifiers::NONE, Key::Enter);
    let points = &takeoff(&app).data.measures[0].pts;
    assert!((points[1][0] - 300.0).abs() < 0.01, "{points:?}");
    assert_eq!(points[1][1], points[0][1]);
}

/// Klik dekat titik awal menempel ke sana dan menutup luas.
#[test]
fn clicking_near_the_first_point_closes_an_area() {
    let mut app = engineering();
    press(&mut app, Modifiers::NONE, Key::A);
    for p in [
        [100.0, 100.0],
        [300.0, 100.0],
        [300.0, 300.0],
        [105.0, 104.0],
    ] {
        tap(&mut app, p);
        app.run_steps(20);
    }
    let measures = &takeoff(&app).data.measures;
    assert_eq!(measures.len(), 1);
    assert_eq!(measures[0].pts.len(), 3);
}

#[test]
fn dragging_a_vertex_moves_it_without_panning() {
    let mut app = engineering();
    press(&mut app, Modifiers::NONE, Key::L);
    tap(&mut app, [100.0, 300.0]);
    tap(&mut app, [300.0, 300.0]);
    press(&mut app, Modifiers::NONE, Key::Enter);
    press(&mut app, Modifiers::NONE, Key::Escape);
    tap(&mut app, [200.0, 300.0]);
    let center = viewer(&app).center;
    let from = at(&app, 0, [300.0, 300.0]);
    let to = at(&app, 0, [300.0, 450.0]);
    app.event(egui::Event::PointerMoved(from));
    app.step();
    button(&mut app, from, egui::PointerButton::Primary, true);
    for part in [0.3, 0.7, 1.0] {
        app.event(egui::Event::PointerMoved(from + (to - from) * part));
        app.step();
    }
    button(&mut app, to, egui::PointerButton::Primary, false);
    app.run_steps(3);
    let moved = takeoff(&app).data.measures[0].pts[1];
    assert!((moved[1] - 450.0).abs() < 1.0, "{moved:?}");
    assert_eq!(viewer(&app).center, center, "kanvas tidak ikut bergeser");
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert!((takeoff(&app).data.measures[0].pts[1][1] - 300.0).abs() < 1.0);
}

#[test]
fn segment_circle_arc_finish_by_themselves() {
    use crate::takeoff::Kind;
    let mut app = engineering();
    press(&mut app, Modifiers::NONE, Key::G);
    for p in [
        [100.0, 300.0],
        [200.0, 300.0],
        [100.0, 340.0],
        [150.0, 340.0],
    ] {
        tap(&mut app, p);
    }
    assert_eq!(takeoff(&app).data.measures.len(), 2, "dua ruas lepas");
    press(&mut app, Modifiers::NONE, Key::O);
    tap(&mut app, [200.0, 450.0]);
    tap(&mut app, [250.0, 450.0]);
    press(&mut app, Modifiers::NONE, Key::B);
    for p in [[100.0, 600.0], [150.0, 550.0], [200.0, 600.0]] {
        tap(&mut app, p);
    }
    let t = takeoff(&app);
    let kinds: Vec<Kind> = t.data.items.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [Kind::Segment, Kind::Circle, Kind::Arc]);
    let circle = t.totals(t.data.items[1].id);
    let radius = 50.0 * S100;
    assert!((circle.value - std::f64::consts::PI * radius * radius).abs() < 0.2);
    let arc = t.totals(t.data.items[2].id).value;
    assert!((arc - std::f64::consts::PI * radius).abs() < 0.1, "{arc}");

    // Busur bisa dipilih pada lengkungnya, bukan hanya pada garis lurus antartitik.
    press(&mut app, Modifiers::NONE, Key::Escape);
    let half = 50.0 * std::f64::consts::FRAC_1_SQRT_2;
    let on_curve = [150.0 - half, 600.0 - half];
    tap(&mut app, on_curve);
    assert_eq!(
        viewer(&app).drawing.selected,
        Some(takeoff(&app).data.measures[3].id)
    );
}

#[test]
fn dimensions_are_drawn_selected_deleted_and_hidden() {
    use crate::takeoff::DimKind;
    let mut app = engineering();
    press(&mut app, Modifiers::NONE, Key::M);
    tap(&mut app, [100.0, 300.0]);
    tap(&mut app, [300.0, 300.0]);
    press(&mut app, Modifiers::NONE, Key::N);
    for p in [[200.0, 400.0], [100.0, 400.0], [200.0, 500.0]] {
        tap(&mut app, p);
    }
    let t = takeoff(&app);
    assert_eq!(t.data.dimensions.len(), 2);
    assert!(t.data.items.is_empty(), "dimensi bukan item takeoff");
    assert_eq!(t.data.dimensions[1].kind(), DimKind::Angle);
    let angle = t.dimension_value(&t.data.dimensions[1]).unwrap();
    assert!((angle - 45.0).abs() < 0.5, "{angle}");

    press(&mut app, Modifiers::NONE, Key::Escape);
    tap(&mut app, [200.0, 300.0]);
    assert_eq!(
        viewer(&app).drawing.selected,
        Some(takeoff(&app).data.dimensions[0].id)
    );
    press(&mut app, Modifiers::NONE, Key::Delete);
    assert_eq!(takeoff(&app).data.dimensions.len(), 1);
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(takeoff(&app).data.dimensions.len(), 2);

    app.get_by_label("Tampilkan").click();
    app.run_steps(3);
    assert!(!takeoff(&app).dimensions_shown());
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_bentuk() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.ctx.set_theme(egui::Theme::Light);
    let draw = |app: &mut App, key, points: &[[f64; 2]]| {
        press(app, Modifiers::NONE, key);
        for &p in points {
            tap(app, p);
        }
    };
    draw(
        &mut app,
        Key::G,
        &[[80.0, 150.0], [250.0, 150.0], [80.0, 190.0], [200.0, 190.0]],
    );
    draw(&mut app, Key::O, &[[150.0, 300.0], [210.0, 300.0]]);
    draw(
        &mut app,
        Key::B,
        &[[300.0, 330.0], [370.0, 260.0], [440.0, 330.0]],
    );
    draw(&mut app, Key::M, &[[80.0, 420.0], [300.0, 420.0]]);
    draw(&mut app, Key::J, &[[420.0, 460.0], [480.0, 460.0]]);
    draw(&mut app, Key::I, &[[80.0, 500.0], [200.0, 500.0]]);
    draw(
        &mut app,
        Key::N,
        &[[400.0, 600.0], [300.0, 600.0], [380.0, 540.0]],
    );
    draw(&mut app, Key::B, &[[80.0, 650.0], [150.0, 600.0]]);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    app.render()
        .expect("render")
        .save(folder.join("bentuk.png"))
        .unwrap();
}

/// Label yang ada di ribbon dan di panel: ambil milik panel (paling kanan).
fn panel_click(app: &mut App, label: &str) {
    app.get_all_by_label(label)
        .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .expect("tombol panel")
        .click();
    app.run_steps(3);
}

/// Ribbon juga punya tab "Progres"; tab panel ada di paling kanan.
fn progress_tab(app: &mut App) {
    panel_click(app, "Progres");
}

/// Proyek dengan satu lembar bertahap dan tiga penanda di halaman 1.
fn progress_project() -> std::path::PathBuf {
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let json = serde_json::json!({
            "format": "pdfkill-project", "version": 6,
            "takeoff": { "items": [], "measures": [] },
            "progress": {
                "sheets": { "0": { "work": "Dinding", "stages": [
                    { "id": "s1", "name": "Pasang bata", "color": "#2a8089" },
                    { "id": "s2", "name": "Plester", "color": "#d9822b" }
                ] } },
                "items": [
                    { "id": 1, "page": 0, "shape": "line", "pts": [[100, 200], [400, 200]], "date": "2026-11-20", "st": { "s1": "2026-11-18", "s2": "2026-11-20" }, "label": "D-01" },
                    { "id": 2, "page": 0, "shape": "poly", "pts": [[100, 300], [250, 300], [250, 420], [100, 420]], "date": "2026-11-12", "st": { "s1": "2026-11-12" }, "label": "D-02" },
                    { "id": 3, "page": 0, "shape": "point", "pts": [[400, 360]], "date": null, "r": 14 }
                ]
            }
        });
        let project = crate::pkp::Project {
            data: json,
            pdf: std::fs::read(sample()).unwrap(),
        };
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-progres.pkp");
        std::fs::write(&path, crate::pkp::encode(&project).unwrap()).unwrap();
        path
    })
    .clone()
}

#[test]
fn progress_tab_shows_summary_and_selects_markers() {
    use crate::viewer::PanelTab;
    let mut app = app_with(progress_project());
    assert_eq!(viewer(&app).mode, Mode::Engineering);
    assert_eq!(viewer(&app).tab, PanelTab::Progress, "proyek progres saja");
    app.get_by_label("3 elemen · 50% selesai");
    app.get_by_label("Lembar 1 · Dinding");

    // Klik di gambar memilih; Ctrl menambah; daftar ikut menandai.
    click_at(&mut app, 0, [250.0, 200.0], egui::PointerButton::Primary);
    assert_eq!(
        viewer(&app)
            .marks
            .selected
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [1]
    );
    app.get_by_label("Titik 3").click();
    app.run_steps(3);
    assert_eq!(viewer(&app).marks.selected.len(), 2);
    click_at(&mut app, 0, [170.0, 360.0], egui::PointerButton::Primary);
    assert_eq!(
        viewer(&app)
            .marks
            .selected
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [2]
    );
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert!(viewer(&app).marks.selected.is_empty());

    panel_click(&mut app, "Takeoff");
    assert_eq!(viewer(&app).tab, PanelTab::Takeoff);
    app.get_by_label("Skala: belum diatur");
    progress_tab(&mut app);

    // Alat ukur membawa kembali ke tab Takeoff; M hanya milik Takeoff.
    press(&mut app, Modifiers::NONE, Key::M);
    assert_eq!(viewer(&app).tab, PanelTab::Takeoff);

    progress_tab(&mut app);
    assert_eq!(viewer(&app).drawing.tool, Tool::Select);
    assert!(
        !viewer(&app).project.as_ref().unwrap().dirty(),
        "hanya melihat"
    );
    app.get_by_label("Tampilkan di gambar").click();
    app.run_steps(3);
    assert!(!viewer(&app).project.as_ref().unwrap().progress.data.show);
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_progres() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let shot = |app: &mut App, name: &str| {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    };
    let mut app = app_with(progress_project());
    app.ctx.set_theme(egui::Theme::Light);
    click_at(&mut app, 0, [170.0, 360.0], egui::PointerButton::Primary);
    shot(&mut app, "progres-contoh");
    // Ribbon mengikuti panel kanan (tab Progres), bukan Beranda.
    viewer_mut(&mut app).ribbon.other = None;
    app.run_steps(3);
    click(&mut app, "Legenda dan warna");
    shot(&mut app, "progres-legenda");
    press(&mut app, Modifiers::NONE, Key::Escape);
    viewer_mut(&mut app).start_task(|| {
        crate::background::Task::spawn("Membaca teks (OCR)", 3, egui::Context::default(), |p| {
            p.step();
            std::thread::sleep(Duration::from_secs(4));
            Ok(String::new())
        })
    });
    shot(&mut app, "pil-proses");
    // Tahap aktif, alat titik, dan Sampai tanggal.
    press(&mut app, Modifiers::NONE, Key::Escape);
    click(&mut app, "Kuas");
    press(&mut app, Modifiers::NONE, Key::C);
    click_at(&mut app, 0, [200.0, 520.0], egui::PointerButton::Primary);
    shot(&mut app, "progres-aktif");
    press(&mut app, Modifiers::NONE, Key::Escape);
    press(&mut app, Modifiers::NONE, Key::Escape);
    press(&mut app, Modifiers::NONE, Key::Escape);
    app.get_by_label("D-01").click();
    app.run_steps(3);
    shot(&mut app, "progres-tanggal");
    panel_click(&mut app, "Atur lembar");
    shot(&mut app, "progres-atur");
    click(&mut app, "Batal");

    // Ribbon: ringkas dengan flyout, akses cepat di bawah, dan tab Takeoff.
    press(&mut app, Modifiers::NONE, Key::Escape);
    press(&mut app, Modifiers::NONE, Key::Escape);
    press(&mut app, Modifiers::COMMAND, Key::F1);
    click(&mut app, "Kelompok Tandai");
    shot(&mut app, "ribbon-ringkas");
    press(&mut app, Modifiers::COMMAND, Key::F1);
    let settings = &mut viewer_mut(&mut app).ribbon.settings;
    settings.quick_below = true;
    settings.favorites = vec!["Progres/Garis".into(), "Progres/Rekap Excel".into()];
    app.run_steps(2);
    shot(&mut app, "ribbon-cepat-bawah");
    viewer_mut(&mut app).ribbon.settings.quick_below = false;
    press(&mut app, Modifiers::NONE, Key::L);
    press(&mut app, Modifiers::NONE, Key::Escape);
    press(&mut app, Modifiers::NONE, Key::M);
    app.ctx.set_theme(egui::Theme::Dark);
    shot(&mut app, "ribbon-takeoff");
    if let Ok(project) = std::env::var("PDFKILL_FOTO_PKP") {
        let mut app = app_with(project.into());
        app.run_steps(3);
        if viewer(&app).tab != crate::viewer::PanelTab::Progress {
            progress_tab(&mut app);
        }
        let page = viewer(&app).project.as_ref().unwrap().progress.data.items[0].page;
        viewer_mut(&mut app).go_to(page);
        shot(&mut app, "progres-asli");
        // Hasil Ekspor PDF dibuka sebagai PDF biasa.
        let marked = folder.join("bertanda.pdf");
        let _ = std::fs::remove_file(&marked);
        viewer_mut(&mut app).export_progress_pdf(&marked).unwrap();
        let mut app = app_with(marked);
        app.run_steps(3);
        shot(&mut app, "ekspor-pdf");
    }
}

#[test]
fn mark_point_line_area_delete_and_undo() {
    use crate::progress::{MarkTool, Shape};
    use crate::viewer::PanelTab;
    let mut app = app_with(progress_project());
    let count = |app: &App| {
        viewer(app)
            .project
            .as_ref()
            .unwrap()
            .progress
            .data
            .items
            .len()
    };
    let last = |app: &App| {
        let items = &viewer(app).project.as_ref().unwrap().progress.data.items;
        let m = items.last().unwrap();
        (m.shape, m.pts.len())
    };
    let left = egui::PointerButton::Primary;

    // C di tab Progres membuat penanda, bukan Hitung milik Takeoff.
    press(&mut app, Modifiers::NONE, Key::C);
    assert_eq!(viewer(&app).drawing.tool, Tool::Mark(MarkTool::Point));
    assert_eq!(viewer(&app).tab, PanelTab::Progress);
    click_at(&mut app, 0, [200.0, 520.0], left);
    assert_eq!((count(&app), last(&app)), (4, (Shape::Point, 1)));
    // Klik di titik yang sama tidak menumpuk.
    click_at(&mut app, 0, [201.0, 520.0], left);
    assert_eq!(count(&app), 4);

    press(&mut app, Modifiers::NONE, Key::L);
    click_at(&mut app, 0, [100.0, 560.0], left);
    click_at(&mut app, 0, [300.0, 560.0], left);
    press(&mut app, Modifiers::NONE, Key::Enter);
    assert_eq!((count(&app), last(&app)), (5, (Shape::Line, 2)));

    press(&mut app, Modifiers::NONE, Key::R);
    click_at(&mut app, 0, [320.0, 540.0], left);
    click_at(&mut app, 0, [420.0, 620.0], left);
    assert_eq!((count(&app), last(&app)), (6, (Shape::Poly, 4)));
    assert!(viewer(&app).project.as_ref().unwrap().dirty());
    assert!(takeoff(&app).data.measures.is_empty());

    // Disimpan untuk diperiksa dengan pembaca aplikasi lama (`alat-uji/progres.mjs`).
    let saved = viewer(&app)
        .project
        .as_ref()
        .unwrap()
        .encode("uji.pdf", 2)
        .unwrap();
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-tandai.pkp");
    std::fs::write(target, saved).unwrap();

    // Hapus yang baru dibuat (terpilih), lalu urungkan.
    press(&mut app, Modifiers::NONE, Key::Delete);
    assert_eq!(count(&app), 5);
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(count(&app), 6);
    press(&mut app, Modifiers::COMMAND, Key::Z);
    press(&mut app, Modifiers::COMMAND, Key::Z);
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(count(&app), 3);
    assert!(viewer(&app).marks.selected.is_empty());
    press(&mut app, Modifiers::COMMAND, Key::Y);
    assert_eq!(count(&app), 4);

    // Esc kembali ke Pilih; pindah tab melepas alat tandai.
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert_eq!(viewer(&app).drawing.tool, Tool::Select);
    click(&mut app, "Garis");
    assert_eq!(viewer(&app).drawing.tool, Tool::Mark(MarkTool::Line));
    panel_click(&mut app, "Takeoff");
    assert_eq!(viewer(&app).drawing.tool, Tool::Select);
}

#[test]
fn stage_steps_brush_until_and_sheet_setup() {
    use crate::progress::MarkTool;
    let mut app = app_with(progress_project());
    viewer_mut(&mut app).ribbon.other = Some(crate::ribbon::Tab::Progress);
    app.run_steps(3);
    let left = egui::PointerButton::Primary;
    let marker = |app: &App, id: u64| {
        let progress = &viewer(app).project.as_ref().unwrap().progress;
        let m = progress.marker(id).expect("penanda");
        (m.date.clone(), m.st.len())
    };
    let stage = |app: &mut App, name: &str| {
        app.get_by_role_and_label(egui::Role::CheckBox, name)
            .click();
        app.run_steps(3);
    };

    // Pilih titik lalu centang tahap pertama: tanggal terakhir dipakai.
    app.get_by_label("Titik 3").click();
    app.run_steps(3);
    viewer_mut(&mut app).marks.date = "03-11-2026".into();
    stage(&mut app, "Tahap Pasang bata");
    assert_eq!(marker(&app, 3), (Some("2026-11-03".into()), 1));
    stage(&mut app, "Tahap Pasang bata");
    assert_eq!(marker(&app, 3), (None, 0));
    // Tahap kedua saja: yang pertama ditandai terlompati.
    stage(&mut app, "Tahap Plester");
    app.get_by_label("terlompati");
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(marker(&app, 3), (None, 0));
    press(&mut app, Modifiers::NONE, Key::Escape);

    // Kuas: klik mengisi, klik lagi membatalkan, angka mengganti tahap.
    click(&mut app, "Kuas");
    assert!(viewer(&app).brush().is_some());
    viewer_mut(&mut app).marks.active.as_mut().unwrap().date = "07-11-2026".into();
    app.run_steps(2);
    click_at(&mut app, 0, [400.0, 360.0], left);
    assert_eq!(marker(&app, 3), (Some("2026-11-07".into()), 1));
    assert_eq!(viewer(&app).marks.recent, [3]);
    click_at(&mut app, 0, [400.0, 360.0], left);
    assert_eq!(marker(&app, 3), (None, 0));
    press(&mut app, Modifiers::NONE, Key::Num2);
    assert_eq!(viewer(&app).brush().unwrap().2, 1);

    // Seret kotak: hanya yang seluruhnya di dalam dan belum bertahap itu.
    let (from, to) = (at(&app, 0, [60.0, 280.0]), at(&app, 0, [450.0, 450.0]));
    app.event(egui::Event::PointerMoved(from));
    app.step();
    button(&mut app, from, left, true);
    for k in 1..=4 {
        app.event(egui::Event::PointerMoved(
            from + (to - from) * (k as f32 / 4.0),
        ));
        app.step();
    }
    button(&mut app, to, left, false);
    app.run_steps(3);
    assert_eq!(marker(&app, 2).1, 2, "area di dalam kotak");
    assert_eq!(marker(&app, 3).1, 1, "titik di dalam kotak");
    assert_eq!(marker(&app, 1).1, 2, "garis di luar kotak tidak berubah");
    assert_eq!(viewer(&app).marks.recent.len(), 2);

    // Penanda baru saat kuas menyala langsung bertahap.
    press(&mut app, Modifiers::NONE, Key::C);
    assert_eq!(viewer(&app).drawing.tool, Tool::Mark(MarkTool::Point));
    click_at(&mut app, 0, [200.0, 520.0], left);
    assert_eq!(marker(&app, 4), (Some("2026-11-07".into()), 1));
    assert!(viewer(&app).marks.selected.is_empty());
    assert_eq!(viewer(&app).marks.recent.first(), Some(&4));
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert!(viewer(&app).marks.active.is_none());

    // Disimpan untuk diperiksa dengan pembaca aplikasi lama (`alat-uji/progres.mjs`).
    if let Some(project) = viewer_mut(&mut app).project.as_mut() {
        project.progress.set_legend(false);
        let saved = project.encode("uji.pdf", 2).unwrap();
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-tahap.pkp");
        std::fs::write(target, saved).unwrap();
    }

    // Sampai tanggal menyembunyikan yang dikerjakan sesudahnya.
    viewer_mut(&mut app).marks.until = Some("2026-11-12".into());
    press(&mut app, Modifiers::NONE, Key::Escape);
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert_eq!(viewer(&app).drawing.tool, Tool::Select);
    click_at(&mut app, 0, [250.0, 200.0], left);
    assert!(viewer(&app).marks.selected.is_empty(), "bertanggal 20/11");

    // Atur lembar: tahap tanpa nama ditolak, batal tidak mengubah apa pun.
    panel_click(&mut app, "Atur lembar");
    app.get_by_label("Atur lembar 1");
    click(&mut app, "Tambah tahap");
    click(&mut app, "Simpan tahap");
    app.get_by_label("Ada tahap tanpa nama.");
    click(&mut app, "Batal");
    let sheet = viewer(&app)
        .project
        .as_ref()
        .unwrap()
        .progress
        .sheet(0)
        .unwrap()
        .clone();
    assert_eq!(sheet.stages.len(), 2);
    assert_eq!(marker(&app, 1).1, 2);
}

#[test]
fn commands_drive_the_open_document() {
    use serde_json::json;
    let mut app = app_with(progress_project());
    let run = |app: &mut App, id: &str, params: serde_json::Value| {
        let result = viewer_mut(app).execute(id, &params);
        app.run_steps(2);
        result
    };

    let state = run(&mut app, "app.state", json!({})).unwrap();
    assert_eq!(
        (&state["pages"], &state["dirty"]),
        (&json!(2), &json!(false))
    );
    let summary = run(&mut app, "progress.summary", json!({})).unwrap();
    assert_eq!(summary["pages"][0]["percent"], 50);

    let params = json!({
        "page": 1, "shape": "point", "points": [[200, 520]], "stage": "s1", "date": "5-11-2026"
    });
    let added = run(&mut app, "progress.add", params).unwrap();
    let id = added["id"].as_u64().unwrap();
    let params = json!({ "ids": [id], "date": "2026-11-08", "stage": "s2" });
    run(&mut app, "progress.set_date", params).unwrap();
    let list = run(&mut app, "progress.list", json!({ "page": 1 })).unwrap();
    let last = list["items"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&last["date"], &last["page"]),
        (&json!("2026-11-08"), &json!(1))
    );
    app.get_by_label("4 elemen · 63% selesai");

    let params = json!({ "page": 1, "ratio": 100 });
    run(&mut app, "takeoff.set_scale", params).unwrap();
    let params = json!({ "page": 1, "kind": "linear", "points": [[0, 0], [72, 0]] });
    run(&mut app, "takeoff.add", params).unwrap();
    let totals = run(&mut app, "takeoff.summary", json!({})).unwrap();
    assert!((totals["items"][0]["value"].as_f64().unwrap() - 2.54).abs() < 1e-9);
    // Satu urungkan untuk keduanya.
    run(&mut app, "edit.undo", json!({})).unwrap();
    assert!(takeoff(&app).data.measures.is_empty());

    for (id, params) in [
        (
            "progress.add",
            json!({ "page": 3, "shape": "point", "points": [[1, 1]] }),
        ),
        (
            "progress.add",
            json!({ "page": 1, "shape": "poly", "points": [[1, 1]] }),
        ),
        (
            "progress.set_date",
            json!({ "ids": [999], "date": "2026-11-08" }),
        ),
        ("file.open", json!({ "path": "tidak-ada.pdf" })),
        ("file.save", json!({ "path": "x.pdf" })),
        ("hapus.semua", json!({})),
    ] {
        assert!(run(&mut app, id, params).is_err(), "{id}");
    }
    // Berkas dengan perubahan tidak boleh diganti diam-diam.
    let other = json!({ "path": sample() });
    assert!(
        run(&mut app, "file.open", other)
            .unwrap_err()
            .contains("belum disimpan")
    );
    // Selama dialog terbuka, hanya membaca.
    viewer_mut(&mut app).open_sheet_setup();
    app.run_steps(2);
    assert!(run(&mut app, "progress.remove", json!({ "ids": [id] })).is_err());
    assert!(run(&mut app, "progress.list", json!({})).is_ok());
}

#[test]
fn export_report_command() {
    use serde_json::json;
    let mut app = app_with(progress_project());
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-rekap.xlsx");
    let _ = std::fs::remove_file(&target);
    let viewer = viewer_mut(&mut app);
    let params = json!({ "kind": "progress", "path": target });
    viewer.execute("report.excel", &params).unwrap();
    let bytes = std::fs::read(&target).unwrap();
    assert!(bytes.starts_with(b"PK"));
    // ZIP tanpa kompresi: garis kisi mati terbaca langsung.
    assert!(String::from_utf8_lossy(&bytes).contains(r#"showGridLines="0""#));
    assert!(
        viewer
            .execute("report.excel", &params)
            .unwrap_err()
            .contains("sudah ada")
    );
    let empty = json!({ "kind": "takeoff", "path": target, "overwrite": true });
    assert!(
        viewer.execute("report.excel", &empty).is_err(),
        "belum ada item takeoff"
    );
    app.run_steps(3);
    assert!(app.get_all_by_label("Rekap Excel").count() >= 1);
}

#[test]
fn export_marked_pdf() {
    use serde_json::json;
    let mut app = app_with(progress_project());
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-bertanda.pdf");
    let _ = std::fs::remove_file(&target);
    let viewer = viewer_mut(&mut app);
    let result = viewer
        .execute("report.pdf", &json!({ "path": target }))
        .unwrap();
    assert_eq!(result["pages"], 1);
    let out = lopdf::Document::load(&target).unwrap();
    assert_eq!(out.get_pages().len(), 2, "semua halaman tetap ada");
    let page = out.get_pages()[&1];
    let content = String::from_utf8_lossy(&out.get_page_content(page)).into_owned();
    // "D-01" dalam heksadesimal; penanda belum bertanggal tidak ikut.
    assert!(content.contains("<442D3031>"), "nama elemen");
    assert!(content.contains("<32302F3131>"), "tanggal 20/11");
    assert!(
        viewer
            .execute("report.pdf", &json!({ "path": target }))
            .is_err()
    );
    app.run_steps(3);
    // Dokumen dibuka di tab Beranda; tab Progres dipilih lebih dulu agar ribbonnya tampil.
    viewer_mut(&mut app).ribbon.other = Some(crate::ribbon::Tab::Progress);
    app.run_steps(3);
    assert_eq!(
        app.get_all_by_label("Ekspor PDF").count(),
        2,
        "ribbon dan panel"
    );
}

#[test]
fn ribbon_tabs_collapse_flyout_and_quick_access() {
    use crate::progress::MarkTool;
    use crate::ribbon::Tab;
    use crate::viewer::PanelTab;
    let mut app = app_with(progress_project());
    // Dokumen selalu dibuka di Beranda; tab Progres dipilih sendiri.
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Home);
    viewer_mut(&mut app).ribbon.other = Some(Tab::Progress);
    app.run_steps(3);
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Progress);
    let full = viewer(&app).ribbon_height();

    // Alat dipilih dari ribbon; pintasan memindahkan tab.
    click(&mut app, "Persegi");
    assert_eq!(viewer(&app).drawing.tool, Tool::Mark(MarkTool::Rect));
    press(&mut app, Modifiers::NONE, Key::M);
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Takeoff);
    assert_eq!(
        app.query_all_by_label("Kalibrasi").count(),
        0,
        "skala hanya di kotak skala panel, bukan ribbon"
    );
    app.get_by_label("Salin ke halaman");
    click(&mut app, "Markup");
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Markup);
    assert_eq!(
        viewer(&app).tab,
        PanelTab::Takeoff,
        "panel tidak ikut berpindah"
    );
    app.get_by_label("Awan revisi");
    progress_tab(&mut app);
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Progress);

    // Diciutkan: tombol kelompok membuka flyout yang tertutup sesudah memilih.
    press(&mut app, Modifiers::COMMAND, Key::F1);
    assert!(viewer(&app).ribbon.settings.collapsed);
    assert!(viewer(&app).ribbon_height() < full - 40.0);
    click(&mut app, "Kelompok Tandai");
    assert_eq!(viewer(&app).ribbon.open, Some(1));
    click(&mut app, "Lingkaran");
    assert_eq!(viewer(&app).drawing.tool, Tool::Mark(MarkTool::Circle));
    assert_eq!(viewer(&app).ribbon.open, None);
    // Disematkan: tetap terbuka.
    click(&mut app, "Kelompok Tandai");
    click(&mut app, "Sematkan");
    click(&mut app, "Titik");
    assert_eq!(viewer(&app).ribbon.open, Some(1));
    click(&mut app, "Bentangkan ribbon");
    assert!(!viewer(&app).ribbon.settings.collapsed);

    // Akses cepat kosong sejak awal, diisi lewat panahnya.
    assert!(viewer(&app).ribbon.settings.favorites.is_empty());
    click(&mut app, "Sesuaikan akses cepat");
    app.get_by_role_and_label(egui::Role::CheckBox, "Kuas")
        .click();
    app.run_steps(3);
    app.get_by_label("Tampilkan di bawah ribbon").click();
    app.run_steps(3);
    assert_eq!(viewer(&app).ribbon.settings.favorites, ["Progres/Kuas"]);
    assert!(viewer(&app).ribbon.settings.quick_below);
    assert!(viewer(&app).ribbon_height() > full);
    app.get_by_label("Cepat: Kuas");
    assert!(
        !viewer(&app).project.as_ref().unwrap().dirty(),
        "pengaturan bukan isi proyek"
    );
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_aksen() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app_with(progress_project());
    for (name, theme) in [("Terang", egui::Theme::Light), ("Gelap", egui::Theme::Dark)] {
        app.ctx.set_theme(theme);
        app.run_steps(2);
        click_at(&mut app, 0, [170.0, 360.0], egui::PointerButton::Primary);
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        let file = folder.join(format!("aksen-{name}.png"));
        app.render().expect("render").save(file).unwrap();
    }
}

#[test]
fn drag_marker_points_and_rename() {
    use serde_json::json;
    let mut app = app_with(progress_project());
    let points = |app: &App, id: u64| {
        let progress = &viewer(app).project.as_ref().unwrap().progress;
        progress.marker(id).unwrap().pts.clone()
    };
    let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 2.0 && (a[1] - b[1]).abs() < 2.0;
    let left = egui::PointerButton::Primary;
    viewer_mut(&mut app).snap_on = false;

    let drag = |app: &mut App, from: [f64; 2], to: [f64; 2]| {
        let (a, b) = (at(app, 0, from), at(app, 0, to));
        app.event(egui::Event::PointerMoved(a));
        app.step();
        button(app, a, egui::PointerButton::Primary, true);
        for k in 1..=4 {
            app.event(egui::Event::PointerMoved(a + (b - a) * (k as f32 / 4.0)));
            app.step();
        }
        button(app, b, egui::PointerButton::Primary, false);
        app.run_steps(3);
    };

    // Penanda belum dipilih tidak ikut terseret.
    drag(&mut app, [250.0, 200.0], [250.0, 230.0]);
    assert_eq!(points(&app, 1), [[100.0, 200.0], [400.0, 200.0]]);
    assert!(!viewer(&app).project.as_ref().unwrap().dirty());
    press(&mut app, Modifiers::COMMAND, Key::Num0);

    // Pilih garis lalu seret ujungnya.
    click_at(&mut app, 0, [250.0, 200.0], left);
    assert_eq!(viewer(&app).marks.selected.len(), 1);
    drag(&mut app, [400.0, 200.0], [440.0, 240.0]);
    let moved = points(&app, 1);
    assert!(
        close(moved[0], [100.0, 200.0]) && close(moved[1], [440.0, 240.0]),
        "{moved:?}"
    );
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(points(&app, 1), [[100.0, 200.0], [400.0, 200.0]]);

    // Seret badan garis: seluruhnya bergeser.
    click_at(&mut app, 0, [250.0, 200.0], left);
    if viewer(&app).marks.selected.is_empty() {
        click_at(&mut app, 0, [250.0, 200.0], left);
    }
    drag(&mut app, [250.0, 200.0], [250.0, 230.0]);
    let moved = points(&app, 1);
    assert!(
        close(moved[0], [100.0, 230.0]) && close(moved[1], [400.0, 230.0]),
        "{moved:?}"
    );

    // Nama: lewat perintah, banyak sekaligus diberi nomor.
    let result =
        viewer_mut(&mut app).execute("progress.rename", &json!({ "ids": [1], "name": "Utara" }));
    assert_eq!(result.unwrap()["changed"], true);
    app.run_steps(2);
    app.get_by_label("Utara");
    viewer_mut(&mut app).marks.selected = [1, 2, 3].into();
    app.run_steps(2);
    viewer_mut(&mut app).marks.start = "5".into();
    click(&mut app, "Beri nama");
    for name in ["D-5", "D-6", "D-7"] {
        app.get_by_label(name);
    }
    press(&mut app, Modifiers::COMMAND, Key::Z);
    app.get_by_label("Utara");

    let bad = json!({ "id": 1, "index": 9, "point": [1, 1] });
    assert!(
        viewer_mut(&mut app)
            .execute("progress.move_point", &bad)
            .is_err()
    );
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_baca_edit() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let shot = |app: &mut App, name: &str| {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        let file = folder.join(format!("{name}.png"));
        app.render().expect("render").save(file).unwrap();
    };
    let mut app = app();
    app.ctx.set_theme(egui::Theme::Light);
    shot(&mut app, "baca-ringkas");
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    shot(&mut app, "edit-halaman");
    click(&mut app, "Putar");
    shot(&mut app, "edit-dialog");
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_laporan() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    click(&mut app, "+ Item");
    click(&mut app, "Tambah item Garis");
    tap(&mut app, [100.0, 300.0]);
    tap(&mut app, [200.0, 300.0]);
    press(&mut app, Modifiers::NONE, Key::Enter);
    click(&mut app, "Laporan");
    for name in ["ribbon", "rab", "nama"] {
        match name {
            "rab" => viewer_mut(&mut app).open_rab(),
            "nama" => viewer_mut(&mut app).open_naming(),
            _ => {}
        }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn takeoff_commands_for_groups_measures_and_regions() {
    use serde_json::json;
    let mut app = app();
    let viewer = viewer_mut(&mut app);
    viewer
        .execute("takeoff.set_scale", &json!({ "page": 1, "ratio": 100 }))
        .unwrap();
    let line = json!({ "page": 1, "kind": "linear", "points": [[10, 10], [110, 10]] });
    viewer.execute("takeoff.add", &line).unwrap();
    let list = viewer.execute("takeoff.measures", &json!({})).unwrap();
    let id = list["measures"][0]["id"].as_u64().unwrap();
    let item = list["measures"][0]["item"].as_u64().unwrap();

    let set = json!({ "id": id, "height": 3, "tag": "K1" });
    assert_eq!(
        viewer.execute("takeoff.set_measure", &set).unwrap()["changed"],
        true
    );
    let group = viewer
        .execute("takeoff.add_group", &json!({ "name": "Dinding" }))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let change = json!({ "id": item, "group": group, "location": "Lantai 1" });
    viewer.execute("takeoff.set_item", &change).unwrap();
    assert!(
        viewer
            .execute("takeoff.set_item", &json!({ "id": item, "group": 999 }))
            .is_err()
    );
    viewer
        .execute("takeoff.copy_pages", &json!({ "page": 1, "to": "2" }))
        .unwrap();
    let region = json!({ "page": 1, "points": [[0, 0], [200, 200]], "ratio": 50 });
    viewer.execute("takeoff.add_region", &region).unwrap();

    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-takeoff.csv");
    let _ = std::fs::remove_file(&out);
    viewer
        .execute("report.csv", &json!({ "path": out }))
        .unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("Dinding") && text.contains("Lantai 1"));

    viewer
        .execute("takeoff.set_item", &json!({ "id": item, "price": 1000 }))
        .unwrap();
    for (kind, name) in [
        ("rab", "uji-rab.xlsx"),
        ("report", "uji-laporan.pdf"),
        ("markup", "uji-markup.pdf"),
        ("annotations", "uji-anotasi.pdf"),
    ] {
        let path = out.with_file_name(name);
        let _ = std::fs::remove_file(&path);
        viewer
            .execute("report.takeoff", &json!({ "kind": kind, "path": path }))
            .unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 500, "{kind}");
    }
    assert!(
        viewer
            .execute("report.takeoff", &json!({ "kind": "rab", "path": "x.pdf" }))
            .is_err()
    );
}

#[test]
fn page_tools_write_new_files_only() {
    use serde_json::json;
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    viewer_mut(&mut app).ribbon.other = Some(crate::ribbon::Tab::Pages);
    app.run_steps(3);
    let before = std::fs::read(sample()).unwrap();

    // Panel samping punya tombol bernama sama; yang diuji tombol pita (paling atas).
    app.get_all_by_label("Hapus halaman")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("tombol pita")
        .click();
    app.run_steps(3);
    app.get_by_label(
        "Diterapkan di dokumen yang terbuka dan bisa diurungkan. Berkas baru ditulis saat Anda menyimpan.",
    );
    click(&mut app, "Batal");
    assert!(!viewer(&app).dialogs.any_open());

    // Terapkan bekerja di memori: tanpa dialog simpan, berkas sumber utuh, bisa diurungkan.
    click(&mut app, "Duplikat");
    click(&mut app, "Terapkan");
    assert!(!viewer(&app).dialogs.any_open());
    assert_eq!(viewer(&app).sizes.len(), 3);
    assert!(viewer(&app).dirty());
    assert_eq!(std::fs::read(sample()).unwrap(), before);
    viewer_mut(&mut app).undo();
    for _ in 0..50 {
        app.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(viewer(&app).sizes.len(), 2);

    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    let out = folder.join("uji-halaman.pdf");
    let _ = std::fs::remove_file(&out);
    let viewer = viewer_mut(&mut app);
    let params = json!({ "op": "duplicate", "pages": "1", "path": out });
    viewer.execute("page.edit", &params).unwrap();
    assert_eq!(lopdf::Document::load(&out).unwrap().get_pages().len(), 3);
    assert!(
        viewer
            .execute("page.edit", &params)
            .unwrap_err()
            .contains("sudah ada")
    );
    // Berkas sumber tidak boleh tertimpa, sekalipun diminta.
    let over = json!({ "op": "extract", "pages": "1", "path": sample(), "overwrite": true });
    assert!(
        viewer
            .execute("page.edit", &over)
            .unwrap_err()
            .contains("sumber")
    );
    assert_eq!(std::fs::read(sample()).unwrap(), before);
    assert!(!viewer.project.as_ref().unwrap().dirty());
    let bad = json!({ "op": "delete", "pages": "9", "path": folder.join("uji-x.pdf") });
    assert!(viewer.execute("page.edit", &bad).is_err());

    let merged = folder.join("uji-gabungan.pdf");
    let _ = std::fs::remove_file(&merged);
    let params = json!({ "files": [out], "path": merged });
    viewer.execute("page.merge", &params).unwrap();
    assert_eq!(lopdf::Document::load(&merged).unwrap().get_pages().len(), 5);
}

/// Gambar semua dialog: `PDFKILL_FOTO=<folder> cargo test --release foto_dialog -- --ignored`
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_dialog() {
    use crate::pages::PageOp;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let names = [
        "simpan",
        "pemulihan",
        "kalibrasi",
        "skala",
        "properti",
        "lembar",
        "gabung",
        "putar",
        "tentang",
        "tampilan-takeoff",
        "rincian",
        "komponen",
        "segitiga",
        "ukuran-penanda",
        "header",
        "pangkas",
    ];
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        for name in names {
            let mut app = engineering();
            app.ctx.set_theme(theme);
            match name {
                "simpan" => viewer_mut(&mut app).dialogs.unsaved = true,
                "pemulihan" => {
                    let project = viewer(&app).project.as_ref().unwrap();
                    let entry = crate::recovery::Entry {
                        source: project.source_path.clone(),
                        written: "2026-11-27T10:46:00.000Z".into(),
                        takeoff: project.takeoff.data.clone(),
                        progress: project.progress.data.clone(),
                        markup: None,
                        testing: None,
                        sheets: None,
                        pdf: false,
                    };
                    viewer_mut(&mut app).recoverable = Some(entry);
                }
                "kalibrasi" => viewer_mut(&mut app).drawing.calibration = Some((0, 100.0)),
                "skala" => {
                    viewer_mut(&mut app).open_ratio();
                    app.run_steps(3);
                }
                "properti" => {
                    click(&mut app, "+ Item");
                    click(&mut app, "Tambah item Garis");
                    tap(&mut app, [100.0, 300.0]);
                    tap(&mut app, [200.0, 300.0]);
                    press(&mut app, Modifiers::NONE, Key::Enter);
                    click(&mut app, "Properti");
                }
                "lembar" => viewer_mut(&mut app).open_sheet_setup(),
                "gabung" => viewer_mut(&mut app).open_page_tool(PageOp::Merge),
                "putar" => viewer_mut(&mut app).open_page_tool(PageOp::Rotate),
                "tampilan-takeoff" => viewer_mut(&mut app).open_takeoff_options(),
                "rincian" | "komponen" => {
                    click(&mut app, "+ Item");
                    click(&mut app, "Tambah item Garis");
                    tap(&mut app, [100.0, 300.0]);
                    tap(&mut app, [200.0, 300.0]);
                    press(&mut app, Modifiers::NONE, Key::Enter);
                    let viewer = viewer_mut(&mut app);
                    let data = &viewer.project.as_ref().unwrap().takeoff.data;
                    let (measure, item) = (data.measures[0].id, data.measures[0].item_id);
                    if name == "rincian" {
                        viewer.open_measure_form(measure);
                    } else {
                        viewer.open_components(item);
                    }
                }
                "segitiga" => viewer_mut(&mut app).open_triangle(),
                "ukuran-penanda" => viewer_mut(&mut app).open_mark_size(),
                "header" => viewer_mut(&mut app).open_page_tool(PageOp::Header),
                "pangkas" => viewer_mut(&mut app).open_page_tool(PageOp::Crop),
                _ => viewer_mut(&mut app).about = true,
            }
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(30));
                app.step();
            }
            let tone = format!("{theme:?}").to_lowercase();
            app.render()
                .expect("render")
                .save(folder.join(format!("{name}-{tone}.png")))
                .unwrap();
        }
    }
}

/// Foto dialog pembaruan: `PDFKILL_FOTO=<folder> cargo test foto_pembaruan -- --ignored`
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_pembaruan() {
    use crate::app_extra::AppForm;
    use crate::pdfkill_updater::{self as up, Info, State};
    use std::sync::atomic::Ordering;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let info = Info {
        version: "2.0.1".into(),
        notes: "Yang baru\n\u{2022} Edit teks hasil OCR di halaman pindaian\n\u{2022} Bobot persentase tiap tahap progres\n\u{2022} Perbaikan simpan dan operasi halaman".into(),
        url: "https://example.invalid/x.exe".into(),
        signature: String::new(),
    };
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        for name in ["tersedia", "mengunduh", "terbaru", "galat", "pengaturan"] {
            let mut app = engineering();
            app.ctx.set_theme(theme);
            up::shared().done.store(13_000_000, Ordering::Relaxed);
            up::shared().total.store(21_000_000, Ordering::Relaxed);
            up::set_state(match name {
                "tersedia" => State::Available(info.clone()),
                "mengunduh" => State::Downloading(info.clone()),
                "terbaru" => State::UpToDate("2.0.0".into()),
                "galat" => State::Failed("Tidak ada koneksi ke github.com".into()),
                _ => State::Idle,
            });
            if name == "pengaturan" {
                viewer_mut(&mut app).open_app_form(AppForm::Settings);
            }
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(30));
                app.step();
            }
            let tone = format!("{theme:?}").to_lowercase();
            app.render()
                .expect("render")
                .save(folder.join(format!("pembaruan-{name}-{tone}.png")))
                .unwrap();
        }
    }
    up::set_state(State::Idle);
}

/// Foto dialog baru sesi 02-12-2026 untuk dibandingkan dengan desain.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_baru() {
    use crate::app_extra::AppForm;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let names = [
        "laporkan",
        "riwayat",
        "tanda-tangan",
        "galian",
        "kemiringan",
        "cetak",
        "pintasan",
        "panduan",
    ];
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        for name in names {
            let mut app = engineering();
            app.ctx.set_theme(theme);
            let v = viewer_mut(&mut app);
            match name {
                "laporkan" => v.open_app_form(AppForm::Report {
                    note: String::new(),
                    log: true,
                    show: false,
                }),
                "riwayat" => v.open_app_form(AppForm::DetectHistory),
                "tanda-tangan" => v.open_sign(),
                "galian" => {
                    let st = |n: &str, d: f64, c: f64, f: f64| crate::earthwork::Station {
                        name: n.into(),
                        dist: d,
                        cut: c,
                        fill: f,
                    };
                    v.project.as_mut().unwrap().takeoff.set_earthwork(&[
                        st("STA 0+000", 0.0, 12.4, 0.0),
                        st("STA 0+025", 25.0, 9.8, 1.2),
                        st("STA 0+050", 25.0, 4.1, 6.5),
                        st("STA 0+075", 25.0, 0.0, 11.3),
                    ]);
                    v.open_app_form(AppForm::Earthwork {
                        message: String::new(),
                    });
                }
                "kemiringan" => v.open_slope(0, [100.0, 100.0], [300.0, 100.0]),
                "cetak" => v.open_print(),
                "pintasan" => v.open_app_form(AppForm::Shortcuts),
                _ => v.open_app_form(AppForm::Guide),
            }
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(30));
                app.step();
            }
            let tone = format!("{theme:?}").to_lowercase();
            app.render()
                .expect("render")
                .save(folder.join(format!("{name}-{tone}.png")))
                .unwrap();
        }
    }
}

#[test]
fn palette_focus_mode_zoom_and_text_grab() {
    let mut app = engineering();
    press(&mut app, Modifiers::COMMAND, Key::K);
    type_in(&mut app, "kalibrasi");
    press(&mut app, Modifiers::NONE, Key::Enter);
    assert_eq!(viewer(&app).drawing.tool, Tool::Calibrate);
    assert!(viewer(&app).app_form.is_none());

    press(&mut app, Modifiers::NONE, Key::F11);
    assert!(viewer(&app).focus_mode);
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert!(!viewer(&app).focus_mode);

    viewer_mut(&mut app).zoom_to(150.0);
    assert!((viewer(&app).zoom - 2.0).abs() < 1e-9);

    press(&mut app, Modifiers::COMMAND, Key::Comma);
    app.get_by_label("Mode saat PDF dibuka");
    click(&mut app, "Selesai");
    assert!(viewer(&app).app_form.is_none());

    // Salinan cetak berisi dokumen utuh.
    let path = viewer_mut(&mut app)
        .print_copy(crate::app_extra::PrintWith::Plain)
        .unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        std::fs::read(sample()).unwrap()
    );
    let _ = std::fs::remove_file(path);
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_harian() {
    use crate::app_extra::AppForm;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["pengaturan", "palet", "pintasan", "cetak"] {
        let mut app = engineering();
        app.ctx.set_theme(egui::Theme::Light);
        if name == "cetak" {
            viewer_mut(&mut app).open_print();
        } else {
            viewer_mut(&mut app).open_app_form(match name {
                "pengaturan" => AppForm::Settings,
                "palet" => AppForm::Palette {
                    query: String::new(),
                },
                _ => AppForm::Shortcuts,
            });
        }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    }
}

/// Seret dari satu titik halaman ke titik lain.
fn drag_page(app: &mut App, from: [f64; 2], to: [f64; 2]) {
    let (a, b) = (at(app, 0, from), at(app, 0, to));
    app.event(egui::Event::PointerMoved(a));
    app.step();
    button(app, a, egui::PointerButton::Primary, true);
    app.step();
    app.event(egui::Event::PointerMoved(a + (b - a) * 0.5));
    app.step();
    app.event(egui::Event::PointerMoved(b));
    app.step();
    button(app, b, egui::PointerButton::Primary, false);
    app.run_steps(3);
}

#[test]
fn dragging_with_a_shape_tool_makes_that_shape() {
    use crate::markup::ShapeKind;
    use crate::markup_view::MarkupTool;
    let mut app = engineering();
    viewer_mut(&mut app).set_markup_tool(MarkupTool::Shape(ShapeKind::Rect));
    app.run_steps(2);
    drag_page(&mut app, [100.0, 300.0], [300.0, 400.0]);
    tap(&mut app, [400.0, 400.0]);
    let items = &viewer(&app).project.as_ref().unwrap().markup.data.items;
    assert_eq!(items.len(), 1, "klik tanpa seretan tidak membuat bentuk");
    assert_eq!((items[0].label(), items[0].pts.len()), ("Kotak", 5));
}

#[test]
fn check_stamp_places_one_mark_per_click_in_its_own_colour() {
    use crate::markup_view::MarkupTool;
    let mut app = engineering();
    viewer_mut(&mut app).set_markup_tool(MarkupTool::Check);
    app.run_steps(3);
    tap(&mut app, [100.0, 300.0]);
    click(&mut app, "Silang");
    tap(&mut app, [200.0, 300.0]);
    let items = &viewer(&app).project.as_ref().unwrap().markup.data.items;
    let got: Vec<_> = items.iter().map(|a| (a.label(), a.color())).collect();
    assert_eq!(got, [("Centang", "#2fa84f"), ("Silang", "#ff3b30")]);
    let [x0, y0, x1, y1] = items[1].bounds();
    assert!((x1 - x0 - 16.0).abs() < 0.1 && ((y0 + y1) / 2.0 - 300.0).abs() < 1.0);
}

#[test]
fn comments_panel_jumps_filters_removes_listed_and_flattens_to_a_copy() {
    use serde_json::json;
    let mut app = engineering();
    for (page, kind) in [(1, "check"), (2, "cross")] {
        let params = json!({ "kind": kind, "page": page, "points": [[80, 80], [96, 96]] });
        viewer_mut(&mut app).execute("markup.add", &params).unwrap();
    }
    click(&mut app, "Markup");
    click(&mut app, "Komentar");
    click(&mut app, "Silang, Hal 2");
    let view = viewer(&app);
    assert_eq!(view.page_at(view.center.1), 1, "lompat ke halaman markup");
    assert!(view.markup_state.selected.is_some());

    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-rata.pdf");
    let _ = std::fs::remove_file(&out);
    let params = json!({ "path": out });
    viewer_mut(&mut app)
        .execute("markup.flatten", &params)
        .unwrap();
    assert!(std::fs::metadata(&out).unwrap().len() > 0);
    assert!(
        viewer_mut(&mut app)
            .execute("markup.flatten", &params)
            .is_err()
    );

    click(&mut app, "Hapus semua");
    click(&mut app, "Hapus");
    let left = |app: &App| {
        viewer(app)
            .project
            .as_ref()
            .unwrap()
            .markup
            .data
            .items
            .len()
    };
    assert_eq!(left(&app), 0);
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert_eq!(left(&app), 2, "satu langkah urungkan");
}

#[test]
#[ignore]
fn foto_edit_teks() {
    let Ok(folder) = std::env::var("PDFKILL_FOTO") else {
        return;
    };
    let file = std::env::var("PDFKILL_UJI_PDF").expect("PDFKILL_UJI_PDF");
    let mut app = app_with(file.into());
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    viewer_mut(&mut app).ribbon.other = Some(crate::ribbon::Tab::Text);
    app.run_steps(3);
    click(&mut app, "Objek");
    let list = viewer_mut(&mut app)
        .execute("text.list", &serde_json::json!({ "page": 1 }))
        .unwrap();
    // Potongan terpanjang: paling mudah dilihat.
    let run = list["text"]
        .as_array()
        .unwrap()
        .iter()
        .max_by_key(|r| r["text"].as_str().map_or(0, str::len))
        .unwrap();
    let r: Vec<f64> = (0..4).map(|i| run["rect"][i].as_f64().unwrap()).collect();
    let centre = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
    let pos = at(&app, 0, centre);
    let anchor = pos - viewer(&app).focus_point(viewer(&app).canvas_rect);
    viewer_mut(&mut app).zoom_around(anchor, 2.0);
    app.run_steps(3);
    let pos = at(&app, 0, centre);
    app.hover_at(pos);
    app.run_steps(2);
    button(&mut app, pos, egui::PointerButton::Primary, true);
    button(&mut app, pos, egui::PointerButton::Primary, false);
    // Tunggu halaman selesai digambar.
    for _ in 0..600 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    let shot = |app: &mut App, name: &str| {
        let image = app.render().expect("gambar layar");
        image.save(format!("{folder}/{name}.png")).unwrap();
    };
    shot(&mut app, "edit-teks-isian");
    app.event(egui::Event::Text("Ж".into()));
    app.run_steps(3);
    shot(&mut app, "edit-teks-huruf-tidak-ada");
    // Buang "Ж" dan satu huruf asli, terapkan dengan Enter.
    press(&mut app, Modifiers::NONE, Key::Backspace);
    press(&mut app, Modifiers::NONE, Key::Backspace);
    press(&mut app, Modifiers::NONE, Key::Enter);
    for _ in 0..600 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    shot(&mut app, "edit-teks-sesudah");
    let wait = |app: &mut App| {
        for _ in 0..600 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
    };
    click(&mut app, "Cari dan ganti");
    app.event(egui::Event::Text("PENGADAAN".into()));
    app.run_steps(3);
    wait(&mut app);
    shot(&mut app, "cari-ganti");
    press(&mut app, Modifiers::NONE, Key::Escape);
    app.run_steps(3);
    // Lambang di puncak halaman pertama.
    press(&mut app, Modifiers::NONE, Key::Home);
    app.run_steps(3);
    let width = f64::from(viewer(&app).sizes[0].0);
    let pos = at(&app, 0, [width / 2.0, 100.0]);
    app.hover_at(pos);
    app.run_steps(2);
    button(&mut app, pos, egui::PointerButton::Primary, true);
    button(&mut app, pos, egui::PointerButton::Primary, false);
    wait(&mut app);
    shot(&mut app, "pil-gambar");
}

#[test]
fn text_commands_replace_original_text_and_undo() {
    use serde_json::json;
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    app.run_steps(3);
    let ready = |app: &mut App| {
        let start = Instant::now();
        while viewer(app).sizes.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
            app.step();
        }
        app.run_steps(3);
    };
    let bytes = crate::text_edit::tests::sample();
    viewer_mut(&mut app).apply_bytes(bytes).unwrap();
    ready(&mut app);
    let first = |app: &mut App| {
        let list = viewer_mut(app)
            .execute("text.list", &json!({ "page": 1 }))
            .unwrap();
        list["text"][0].clone()
    };
    let run = first(&mut app);
    assert_eq!(run["text"], "Mutu beton");
    let params = json!({ "page": 1, "id": run["id"], "text": "Mutu baja" });
    viewer_mut(&mut app)
        .execute("text.replace", &params)
        .unwrap();
    ready(&mut app);
    assert_eq!(first(&mut app)["text"], "Mutu baja");
    press(&mut app, Modifiers::COMMAND, Key::Z);
    ready(&mut app);
    assert_eq!(first(&mut app)["text"], "Mutu beton");

    // Alat Objek langsung menyala di tab Edit: klik "Mutu beton", panel Teks, Hapus.
    viewer_mut(&mut app).ribbon.other = Some(crate::ribbon::Tab::Text);
    app.run_steps(3);
    click(&mut app, "Objek");
    let seen = (viewer(&app).center, viewer(&app).zoom);
    let pos = at(&app, 0, [60.0, 96.0]);
    app.hover_at(pos);
    app.run_steps(2);
    button(&mut app, pos, egui::PointerButton::Primary, true);
    button(&mut app, pos, egui::PointerButton::Primary, false);
    app.run_steps(3);
    click(&mut app, "Hapus");
    app.run_steps(2);
    ready(&mut app);
    assert_eq!(first(&mut app)["text"], " K-350");
    assert_eq!(
        (viewer(&app).center, viewer(&app).zoom),
        seen,
        "tampilan tetap"
    );
    assert!(viewer(&app).text_tool_is(crate::text_edit_view::TextTool::Edit));

    // Klik teks: panel muncul, Esc menutup tanpa mengubah.
    let pos = at(&app, 0, [170.0, 96.0]);
    app.hover_at(pos);
    app.run_steps(2);
    button(&mut app, pos, egui::PointerButton::Primary, true);
    button(&mut app, pos, egui::PointerButton::Primary, false);
    app.run_steps(3);
    assert!(app.query_by_label("Terapkan").is_some());
    press(&mut app, Modifiers::NONE, Key::Escape);
    app.run_steps(3);
    assert!(app.query_by_label("Terapkan").is_none());
    assert!(viewer(&app).text_tool_is(crate::text_edit_view::TextTool::Edit));

    // Seret teks: bergeser 30 pt ke kanan, 20 pt ke bawah, satu langkah urungkan.
    let before = first(&mut app)["rect"].clone();
    let from = at(&app, 0, [170.0, 96.0]);
    let to = at(&app, 0, [200.0, 116.0]);
    app.hover_at(from);
    app.run_steps(2);
    button(&mut app, from, egui::PointerButton::Primary, true);
    app.hover_at((from + to.to_vec2()) / 2.0);
    app.run_steps(2);
    app.hover_at(to);
    app.run_steps(2);
    button(&mut app, to, egui::PointerButton::Primary, false);
    app.run_steps(3);
    ready(&mut app);
    let after = first(&mut app)["rect"].clone();
    assert!(
        (after[0].as_f64().unwrap() - before[0].as_f64().unwrap() - 30.0).abs() < 1.5,
        "{before} -> {after}"
    );
    press(&mut app, Modifiers::COMMAND, Key::Z);
    ready(&mut app);
    assert_eq!(first(&mut app)["rect"], before);

    // Ukuran huruf dan warna lewat panel.
    let pos = at(&app, 0, [170.0, 96.0]);
    app.hover_at(pos);
    app.run_steps(2);
    button(&mut app, pos, egui::PointerButton::Primary, true);
    button(&mut app, pos, egui::PointerButton::Primary, false);
    app.run_steps(3);
    click(&mut app, "Merah");
    click(&mut app, "Perbesar huruf");
    click(&mut app, "Terapkan");
    ready(&mut app);
    let list = viewer_mut(&mut app)
        .execute("text.list", &json!({ "page": 1 }))
        .unwrap();
    assert_eq!(list["text"][0]["size"], 21.0);

    // Cari dan ganti, satu langkah urungkan.
    let params = json!({ "find": "350", "replace": "300" });
    let done = viewer_mut(&mut app)
        .execute("text.find_replace", &params)
        .unwrap();
    assert_eq!(done["replaced"], 1);
    ready(&mut app);
    assert_eq!(first(&mut app)["text"], " K-300");
    press(&mut app, Modifiers::COMMAND, Key::Z);
    ready(&mut app);
    assert_eq!(first(&mut app)["text"], " K-350");

    click(&mut app, "Cari dan ganti");
    assert!(app.query_by_label("Ganti semua").is_some());
    press(&mut app, Modifiers::NONE, Key::Escape);
    app.run_steps(3);
    assert!(app.query_by_label("Ganti semua").is_none());
}

#[test]
fn selected_markup_changes_colour_and_size() {
    use serde_json::json;
    let mut app = engineering();
    let params = json!({ "page": 1, "kind": "rect", "points": [[100, 150], [200, 250]] });
    let id = viewer_mut(&mut app).execute("markup.add", &params).unwrap()["id"]
        .as_u64()
        .unwrap();
    let item = |app: &App| {
        viewer(app)
            .project
            .as_ref()
            .unwrap()
            .markup
            .item(id)
            .cloned()
    };
    viewer_mut(&mut app).set_markup_tool(crate::markup_view::MarkupTool::Select);
    viewer_mut(&mut app).markup_state.selected = Some(id);
    app.run_steps(3);
    click(&mut app, "Penuh");
    assert_eq!(item(&app).unwrap().fill(), crate::markup::Fill::Solid);
    // Seret sudut kanan bawah.
    drag_page(&mut app, [200.0, 250.0], [300.0, 300.0]);
    let b = item(&app).unwrap().bounds();
    assert!(
        (b[2] - 300.0).abs() < 2.0 && (b[3] - 300.0).abs() < 2.0,
        "{b:?}"
    );
    assert!((b[0] - 100.0).abs() < 0.5, "sudut seberang tetap");
    click(&mut app, "Hapus");
    assert!(item(&app).is_none());
}

#[test]
fn markup_draw_move_hide_save_and_reload() {
    use crate::markup_view::MarkupTool;
    use serde_json::json;
    let mut app = engineering();
    viewer_mut(&mut app).set_markup_tool(MarkupTool::Pen);
    app.run_steps(2);
    drag_page(&mut app, [100.0, 300.0], [300.0, 300.0]);
    let project = viewer(&app).project.as_ref().unwrap();
    assert_eq!(project.markup.data.items.len(), 1, "pena");
    let before = project.markup.data.items[0].pts[0];
    assert!(takeoff(&app).data.measures.is_empty());

    viewer_mut(&mut app).set_markup_tool(MarkupTool::Select);
    app.run_steps(2);
    drag_page(&mut app, [200.0, 300.0], [200.0, 400.0]);
    let moved = viewer(&app).project.as_ref().unwrap().markup.data.items[0].pts[0];
    assert!((moved[1] - before[1] - 100.0).abs() < 2.0, "{moved:?}");
    press(&mut app, Modifiers::NONE, Key::H);
    assert!(viewer(&app).project.as_ref().unwrap().markup.data.items[0].hidden);
    press(&mut app, Modifiers::COMMAND, Key::Z);
    assert!(!viewer(&app).project.as_ref().unwrap().markup.data.items[0].hidden);

    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    let out = folder.join("uji-markup.pkp");
    let _ = std::fs::remove_file(&out);
    let viewer = viewer_mut(&mut app);
    let note = json!({ "page": 2, "kind": "note", "points": [[20, 20]], "text": "cek" });
    viewer.execute("markup.add", &note).unwrap();
    let bad = json!({ "page": 1, "kind": "stamp", "points": [[20, 20]] });
    assert!(viewer.execute("markup.add", &bad).is_err());
    viewer
        .execute("file.save", &json!({ "path": out }))
        .unwrap();
    let again = crate::project::Opened::load(&out).unwrap();
    assert_eq!(again.markup.data.items.len(), 2);

    // Hasil alat halaman membawa markup yang ikut bergeser.
    let cut = folder.join("uji-markup-ekstrak.pkp");
    let _ = std::fs::remove_file(&cut);
    viewer
        .execute(
            "page.edit",
            &json!({ "op": "extract", "pages": "2", "path": cut }),
        )
        .unwrap();
    let extracted = crate::project::Opened::load(&cut).unwrap();
    assert_eq!(extracted.markup.data.items.len(), 1);
    assert_eq!(extracted.markup.data.items[0].page, 0);

    let pdf = folder.join("uji-markup-saja.pdf");
    let _ = std::fs::remove_file(&pdf);
    viewer
        .execute("report.takeoff", &json!({ "kind": "markup", "path": pdf }))
        .unwrap();
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_markup() {
    use crate::markup_view::MarkupTool;
    use serde_json::json;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.ctx.set_theme(egui::Theme::Light);
    click(&mut app, "Markup");
    for mark in [
        json!({ "kind": "cloud", "points": [[80, 120], [320, 240]] }),
        json!({ "kind": "pen", "points": [[80, 300], [160, 340], [260, 300]], "color": "#0a84ff" }),
        json!({ "kind": "stamp", "points": [[100, 380]], "text": "DISETUJUI", "color": "#2fa84f" }),
        json!({ "kind": "note", "points": [[360, 200]], "text": "Cek ulang ukuran kolom" }),
        json!({ "kind": "rect", "points": [[80, 440], [220, 520]], "fill": "soft" }),
        json!({ "kind": "oval", "points": [[250, 440], [380, 520]], "color": "#0a84ff" }),
        json!({ "kind": "arrow", "points": [[400, 520], [500, 440]] }),
    ] {
        let mut params = mark;
        params["page"] = json!(1);
        viewer_mut(&mut app).execute("markup.add", &params).unwrap();
    }
    viewer_mut(&mut app).set_markup_tool(MarkupTool::Select);
    app.run_steps(3);
    click_at(&mut app, 0, [360.0, 200.0], egui::PointerButton::Primary);
    let shoot = |app: &mut _, name: &str| {
        let app: &mut Harness<'_, _> = app;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(name))
            .unwrap();
    };
    shoot(&mut app, "markup.png");
    click(&mut app, "Kotak");
    shoot(&mut app, "markup-bentuk.png");
    app.ctx.set_theme(egui::Theme::Dark);
    shoot(&mut app, "markup-bentuk-gelap.png");
    app.ctx.set_theme(egui::Theme::Light);
    click(&mut app, "Cap periksa");
    for (name, x) in [
        ("Centang", 100),
        ("Silang", 140),
        ("Bulat", 180),
        ("Kotak", 220),
    ] {
        // "Kotak" juga nama tombol bentuk di pita: pakai yang paling bawah (bilah).
        app.get_all_by_label(name)
            .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .expect("tombol tanda")
            .click();
        app.run_steps(3);
        tap(&mut app, [f64::from(x), 580.0]);
    }
    shoot(&mut app, "markup-cap.png");
    click(&mut app, "Komentar");
    shoot(&mut app, "komentar.png");
    app.ctx.set_theme(egui::Theme::Dark);
    shoot(&mut app, "komentar-gelap.png");
    app.ctx.set_theme(egui::Theme::Light);
    let out = folder.join("markup.pdf");
    let _ = std::fs::remove_file(&out);
    viewer_mut(&mut app)
        .execute("report.takeoff", &json!({ "kind": "markup", "path": out }))
        .unwrap();
}

#[test]
fn locked_pdf_asks_for_password_then_opens() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    let locked = folder.join("uji-terkunci.pdf");
    let bytes = std::fs::read(sample()).unwrap();
    std::fs::write(
        &locked,
        crate::doc_ops::protect(&bytes, "rahasia-1").unwrap(),
    )
    .unwrap();

    let mut app = app();
    viewer_mut(&mut app).request_open(locked.clone());
    for _ in 0..600 {
        std::thread::sleep(Duration::from_millis(10));
        app.step();
        if viewer(&app).doc_form.is_some() {
            break;
        }
    }
    app.run_steps(3);
    app.get_by_label("PDF terkunci");
    let viewer = viewer_mut(&mut app);
    assert!(viewer.unlock_and_open(&locked, "salah-sandi").is_err());
    viewer.unlock_and_open(&locked, "rahasia-1").unwrap();
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(10));
        app.step();
        if self::viewer(&app).sizes.len() == 2 {
            break;
        }
    }
    assert_eq!(self::viewer(&app).sizes.len(), 2);

    // PDF ke gambar tidak menimpa berkas yang sudah ada.
    let out = folder.join("uji-gambar");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let viewer = viewer_mut(&mut app);
    assert_eq!(viewer.export_images(&out, 150, false, false).unwrap(), 2);
    assert!(viewer.export_images(&out, 150, false, false).is_err());
    // JPG di folder yang sama: nama berbeda, jadi tidak bentrok; isinya benar-benar JPEG.
    assert_eq!(viewer.export_images(&out, 72, true, true).unwrap(), 2);
    let jpg = std::fs::read(
        std::fs::read_dir(&out)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "jpg"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
    assert!(viewer.export_images(&out, 5, false, false).is_err());
    // Dengan markup, gambar halaman 1 berbeda dari yang polos.
    viewer
        .execute(
            "markup.add",
            &serde_json::json!({ "kind": "cross", "page": 1, "points": [[40, 40], [90, 90]] }),
        )
        .unwrap();
    let marked = folder.join("uji-gambar-tanda");
    let _ = std::fs::remove_dir_all(&marked);
    std::fs::create_dir_all(&marked).unwrap();
    let plain = folder.join("uji-gambar-polos");
    let _ = std::fs::remove_dir_all(&plain);
    std::fs::create_dir_all(&plain).unwrap();
    viewer.export_images(&plain, 72, false, false).unwrap();
    viewer.export_images(&marked, 72, false, true).unwrap();
    let name = std::fs::read_dir(&marked)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name())
        .min()
        .unwrap();
    assert_ne!(
        std::fs::read(marked.join(&name)).unwrap(),
        std::fs::read(plain.join(&name)).unwrap(),
        "markup ikut tergambar"
    );

    let text = viewer
        .inserted(
            crate::doc_tools::Insert::Text,
            0,
            [50.0, 50.0, 250.0, 70.0],
            "Halo",
            Default::default(),
        )
        .unwrap();
    assert!(hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(text)).is_ok());
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_dokumen() {
    use crate::doc_tools::{DocForm, Insert};
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["sandi", "terkunci", "sisip", "ribbon"] {
        let mut app = app();
        app.ctx.set_theme(egui::Theme::Light);
        press(&mut app, Modifiers::COMMAND, Key::Num2);
        let viewer = viewer_mut(&mut app);
        match name {
            "sandi" => viewer.open_protect(),
            "terkunci" => {
                viewer.doc_form = Some(DocForm::Unlock {
                    path: "Gambar.pdf".into(),
                    password: String::new(),
                    error: String::new(),
                });
            }
            "sisip" => viewer.open_insert(Insert::Image),
            _ => click(&mut app, "Dokumen"),
        }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn mapping_uji_mark_set_save_and_export() {
    use crate::viewer::PanelTab;
    use serde_json::json;
    let mut app = engineering();
    viewer_mut(&mut app).show_tab(crate::viewer::PanelTab::Test);
    app.run_steps(3);
    assert_eq!(viewer(&app).tab, PanelTab::Test);
    click(&mut app, "Titik");
    tap(&mut app, [100.0, 300.0]);
    viewer_mut(&mut app).mapping_tool(Some(crate::mapping::Form::Line));
    app.run_steps(3);
    tap(&mut app, [100.0, 400.0]);
    tap(&mut app, [300.0, 400.0]);
    press(&mut app, Modifiers::NONE, Key::Enter);
    let spots = &viewer(&app).project.as_ref().unwrap().mapping.data.items;
    assert_eq!(spots.len(), 2);
    assert_eq!(
        (spots[1].code.as_str(), spots[1].status.as_str()),
        ("U-02", "Open")
    );
    assert!(takeoff(&app).data.measures.is_empty());

    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    let project = folder.join("uji-mapping.pkp");
    let table = folder.join("uji-mapping.xlsx");
    let _ = std::fs::remove_file(&project);
    let _ = std::fs::remove_file(&table);
    let viewer = viewer_mut(&mut app);
    let set = json!({ "id": 1, "status": "Close", "date": "2026-12-01", "kind": "Slump" });
    viewer.execute("test.set", &set).unwrap();
    assert!(
        viewer
            .execute("test.set", &json!({ "id": 1, "status": "Entah" }))
            .is_err()
    );
    viewer
        .execute("file.save", &json!({ "path": project }))
        .unwrap();
    viewer
        .execute("test.excel", &json!({ "path": table }))
        .unwrap();
    assert!(table.exists());
    let again = crate::project::Opened::load(&project).unwrap();
    assert_eq!(again.mapping.data.items.len(), 2);
    assert_eq!(again.mapping.data.items[0].status, "Close");
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_uji() {
    use serde_json::json;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.ctx.set_theme(egui::Theme::Light);
    viewer_mut(&mut app).show_tab(crate::viewer::PanelTab::Test);
    app.run_steps(3);
    for spot in [
        json!({ "form": "point", "points": [[100, 150]], "kind": "Slump", "field": "Struktur" }),
        json!({ "form": "line", "points": [[100, 260], [360, 260]], "kind": "Tekan pipa", "field": "MEP" }),
        json!({ "form": "area", "points": [[120, 340], [340, 340], [340, 460], [120, 460]], "kind": "Rendam" }),
    ] {
        let mut params = spot;
        params["page"] = json!(1);
        viewer_mut(&mut app).execute("test.add", &params).unwrap();
    }
    viewer_mut(&mut app)
        .execute("test.set", &json!({ "id": 2, "status": "Close" }))
        .unwrap();
    viewer_mut(&mut app).mapping_state.selected = Some(2);
    for name in ["panel", "parameter"] {
        if name == "parameter" {
            let viewer = viewer_mut(&mut app);
            viewer.open_mapping_settings();
        }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn coordinates_overlay_and_replace_sheet() {
    use crate::revision::Overlay;
    use serde_json::json;
    let mut app = engineering();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    let csv = folder.join("uji-titik.csv");
    let replaced = folder.join("uji-revisi.pkp");
    let _ = std::fs::remove_file(&csv);
    let _ = std::fs::remove_file(&replaced);
    let viewer = viewer_mut(&mut app);
    let count = json!({ "page": 1, "kind": "count", "points": [[15, 15]] });
    viewer.execute("takeoff.add", &count).unwrap();
    let reference = json!({ "page": 1, "points": [[10, 10]], "n": 100.0, "e": 200.0 });
    viewer.execute("coords.add", &reference).unwrap();
    viewer
        .execute("coords.csv", &json!({ "path": csv }))
        .unwrap();
    assert!(std::fs::read_to_string(&csv).unwrap().contains("Hitung 1"));

    viewer
        .execute(
            "page.edit",
            &json!({ "op": "replace", "pages": "1", "files": [sample()], "path": replaced }),
        )
        .unwrap();
    let again = crate::project::Opened::load(&replaced).unwrap();
    assert_eq!(
        again.takeoff.data.measures.len(),
        1,
        "data lembar dipertahankan"
    );

    viewer.open_overlay(Overlay::Compare, &replaced).unwrap();
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    app.get_by_label("Bawa pengukuran").click();
    app.run_steps(3);
    assert_eq!(takeoff(&app).data.measures.len(), 2);
    click(&mut app, "Tutup");
    assert!(viewer_mut(&mut app).overlay.is_none());
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_revisi() {
    use crate::report_pdf::{Table, render};
    use crate::revision::Overlay;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let make = |name: &str, last: &str| {
        let table = Table {
            title: "Daftar kolom".into(),
            columns: vec![("Kode", 150.0, false), ("Ukuran", 150.0, false)],
            rows: vec![
                vec!["K1".into(), "400 x 400".into()],
                vec!["K2".into(), last.into()],
            ],
        };
        let path = folder.join(name);
        std::fs::write(&path, render("Denah", "", &[table]).unwrap()).unwrap();
        path
    };
    let new = make("baru.pdf", "500 x 500");
    let old = make("lama.pdf", "350 x 600 lama");
    let mut app = app_with(new);
    app.ctx.set_theme(egui::Theme::Light);
    press(&mut app, Modifiers::COMMAND, Key::Num3);
    viewer_mut(&mut app)
        .open_overlay(Overlay::Compare, &old)
        .unwrap();
    for _ in 0..120 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    app.render()
        .expect("render")
        .save(folder.join("revisi.png"))
        .unwrap();
}

#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_kecil() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.set_size(egui::vec2(1366.0, 768.0));
    app.ctx.set_theme(egui::Theme::Light);
    for name in ["takeoff", "pengaturan"] {
        if name == "pengaturan" {
            viewer_mut(&mut app).open_app_form(crate::app_extra::AppForm::Settings);
        }
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
#[ignore = "foto layar, butuh GPU: PDFKILL_FOTO=<folder>"]
fn foto_ocr() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, theme) in [("terang", egui::Theme::Light), ("gelap", egui::Theme::Dark)] {
        let mut app = engineering();
        app.ctx.set_theme(theme);
        app.run_steps(3);
        for (kind, open) in [("ocr", 0), ("sandi", 1), ("simpan", 2)] {
            if open == 0 {
                viewer_mut(&mut app).open_ocr();
            } else if open == 1 {
                viewer_mut(&mut app).doc_form = None;
                app.run_steps(3);
                viewer_mut(&mut app).open_protect();
            } else {
                viewer_mut(&mut app).doc_form = None;
                viewer_mut(&mut app).dialogs.unsaved = true;
            }
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(30));
                app.step();
            }
            app.render()
                .expect("render")
                .save(folder.join(format!("{kind}-{name}.png")))
                .unwrap();
        }
    }
}

#[test]
fn ocr_review_edit_and_cancel() {
    use crate::ocr::Line;
    let mut app = engineering();
    let line = |text: &str, conf: f32, y: f32| Line {
        text: text.into(),
        conf,
        x0: 100.0,
        y0: y,
        x1: 300.0,
        y1: y + 20.0,
    };
    *viewer_mut(&mut app).ocr_slot.lock().unwrap() = Some((
        true,
        vec![(
            0,
            vec![
                line("DENAH LANTAI 1", 0.98, 100.0),
                line("RUANG RAPAT UTAMA4", 0.61, 160.0),
            ],
        )],
    ));
    app.run_steps(4);
    app.get_by_label("Tinjau OCR");
    app.get_by_label("2 baris · 1 perlu dicek");
    // Memilih baris yang diragukan menandainya sudah dicek.
    app.get_by_label("RUANG RAPAT UTAMA4").click();
    app.run_steps(3);
    app.get_by_label("2 baris");
    click(&mut app, "Batal");
    assert!(viewer(&app).ocr_review.is_none());
}

#[test]
#[ignore = "foto layar, butuh GPU: PDFKILL_FOTO=<folder>"]
fn foto_tinjau_ocr() {
    use crate::ocr::Line;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, theme) in [("terang", egui::Theme::Light), ("gelap", egui::Theme::Dark)] {
        let mut app = engineering();
        app.ctx.set_theme(theme);
        let line = |text: &str, conf: f32, y: f32, x1: f32| Line {
            text: text.into(),
            conf,
            x0: 100.0,
            y0: y,
            x1,
            y1: y + 22.0,
        };
        *viewer_mut(&mut app).ocr_slot.lock().unwrap() = Some((
            true,
            vec![(
                0,
                vec![
                    line("DENAH LANTAI 1", 0.98, 100.0, 330.0),
                    line("SKALA 1:100", 0.96, 160.0, 260.0),
                    line("RUANG RAPAT UTAMA4", 0.61, 230.0, 420.0),
                    line("A-101", 0.99, 300.0, 170.0),
                ],
            )],
        ));
        app.run_steps(4);
        viewer_mut(&mut app)
            .ocr_review
            .as_mut()
            .unwrap()
            .select_for_photo(2);
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("tinjau-{name}.png")))
            .unwrap();
    }
}

#[test]
#[ignore = "foto layar, butuh GPU: PDFKILL_FOTO=<folder>"]
fn foto_grid() {
    use crate::grid::{Axes, Axis, Grid, Scale};
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let axis = |pos: f64, label: &str| Axis {
        pos,
        from: 100.0,
        to: 500.0,
        label: Some(label.into()),
        label_at: None,
    };
    for (name, theme) in [("terang", egui::Theme::Light), ("gelap", egui::Theme::Dark)] {
        let mut app = engineering();
        app.ctx.set_theme(theme);
        app.run_steps(3);
        let grid = Grid {
            axes: Axes {
                vertical: vec![axis(120.0, "A"), axis(260.0, "B"), axis(400.0, "C")],
                horizontal: vec![axis(200.0, "1"), axis(420.0, "2")],
            },
            scale: Some(Scale {
                mm_per_pt: 35.0,
                votes: 5,
                total: 6,
                spread: 0.8,
            }),
        };
        viewer_mut(&mut app).grid_review = Some(crate::grid_view::GridReview::new(0, grid));
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("grid-{name}.png")))
            .unwrap();
    }
}

fn tag_line(text: &str, x: f32, y: f32) -> crate::ocr::Line {
    crate::ocr::Line {
        text: text.into(),
        conf: 0.9,
        x0: x - 10.0,
        y0: y - 5.0,
        x1: x + 10.0,
        y1: y + 5.0,
    }
}

/// Hasil OCR -> panel Hasil baca tag -> Terapkan tag menulis `tag` ke pengukuran terdekat.
fn tagged_app() -> App {
    use serde_json::json;
    let mut app = engineering();
    let params = json!({ "page": 1, "kind": "count", "points": [[100, 100]] });
    viewer_mut(&mut app)
        .execute("takeoff.add", &params)
        .unwrap();
    let params = json!({ "page": 1, "kind": "count", "points": [[300, 300]] });
    viewer_mut(&mut app)
        .execute("takeoff.add", &params)
        .unwrap();
    *viewer_mut(&mut app).tag_slot.lock().unwrap() = Some((
        0,
        vec![
            tag_line("K1", 100.0, 110.0),
            tag_line("B1", 300.0, 310.0),
            tag_line("DENAH", 200.0, 50.0),
        ],
    ));
    app.run_steps(4);
    app
}

#[test]
fn tag_review_applies_tags_to_measures() {
    let mut app = tagged_app();
    let review = viewer(&app).tag_review.as_ref().expect("panel terbuka");
    assert_eq!(review.tag_names(), ["B1", "K1"]);
    app.get_by_label("Hasil baca tag");
    viewer_mut(&mut app).apply_tags_for_test();
    let tags: Vec<_> = takeoff(&app)
        .data
        .measures
        .iter()
        .map(|m| {
            m.extra
                .get("tag")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_owned()
        })
        .collect();
    assert_eq!(tags, ["K1", "B1"]);
    assert!(viewer(&app).tag_review.is_none());
}

#[test]
#[ignore = "foto layar, butuh GPU: PDFKILL_FOTO=<folder>"]
fn foto_tag() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = tagged_app();
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    app.render()
        .expect("render")
        .save(folder.join("tag-terang.png"))
        .unwrap();
}

#[test]
#[ignore = "foto layar, butuh GPU: PDFKILL_FOTO=<folder>"]
fn foto_layer() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.ctx.set_theme(egui::Theme::Light);
    app.run_steps(3);
    viewer_mut(&mut app).layers = Some(crate::layers::Layers::demo());
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    app.render()
        .expect("render")
        .save(folder.join("layer-terang.png"))
        .unwrap();
}

#[test]
#[ignore = "foto layar, butuh GPU: PDFKILL_FOTO=<folder>"]
fn foto_awal() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let mut app = app();
        app.ctx.set_theme(theme);
        click(&mut app, "Tutup dokumen");
        let name = if theme == egui::Theme::Light {
            "awal-light"
        } else {
            "awal-dark"
        };
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    }
}

/// Foto dialog Cetak: empat tab, terang dan gelap, 1440 x 900 dan 1366 x 768.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_cetak() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    for (size, tag) in [
        (egui::vec2(1440.0, 900.0), "besar"),
        (egui::vec2(1366.0, 768.0), "kecil"),
    ] {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            for tab in 0..4 {
                if tag == "kecil" && tab > 0 && theme == egui::Theme::Dark {
                    continue;
                }
                let mut app = engineering();
                app.set_size(size);
                app.ctx.set_theme(theme);
                viewer_mut(&mut app).open_print();
                viewer_mut(&mut app).print_tab(tab);
                for _ in 0..40 {
                    std::thread::sleep(Duration::from_millis(30));
                    app.step();
                }
                let tone = format!("{theme:?}").to_lowercase();
                app.render()
                    .expect("render")
                    .save(folder.join(format!("cetak-{tag}-{tone}-{tab}.png")))
                    .unwrap();
            }
        }
    }
}

/// Satu halaman sekali tampil: roda membalik halaman, tidak menggulir di dalamnya.
#[test]
fn paged_view_wheel_flips_page_without_scrolling() {
    let mut app = app();
    viewer_mut(&mut app).paged = true;
    app.run_steps(3);
    let v = viewer(&app);
    assert_eq!(v.page_at(v.center.1), 0);
    let center = v.canvas_rect.center();
    app.event(egui::Event::PointerMoved(center));
    app.step();
    app.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        delta: egui::vec2(0.0, -200.0),
        modifiers: Modifiers::NONE,
    });
    app.run_steps(10);
    let v = viewer(&app);
    assert_eq!(v.page_at(v.center.1), 1, "roda turun pindah ke halaman 2");
    // halaman pas layar: tengah ada di tengah halaman 2
    let mid = v.tops[1] + v.sizes[1].1 as f64 / 2.0;
    assert!((v.center.1 - mid).abs() < 1.0, "pas, tanpa gulir");
}

/// Engineering: roda mouse (langkah utuh) zoom; dua jari di touchpad (delta pecahan) menggeser.
#[test]
fn engineering_wheel_zooms_but_touchpad_pans() {
    let mut app = engineering();
    // Di luar titik tengah, agar zoom ke kursor menggeser pusat tampilan.
    let aside = viewer(&app).canvas_rect.center() + egui::vec2(60.0, 60.0);
    app.event(egui::Event::PointerMoved(aside));
    app.step();
    let wheel = |app: &mut App, delta: egui::Vec2| {
        app.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        app.run_steps(6);
    };
    let (zoom0, c0) = (viewer(&app).zoom, viewer(&app).center);
    wheel(&mut app, egui::vec2(0.0, 1.0));
    assert!(viewer(&app).zoom > zoom0, "roda utuh = zoom");
    app.run_steps(30); // biarkan gulir halus habis
    let (zoom1, c1) = (viewer(&app).zoom, viewer(&app).center);
    assert_ne!(c0, c1);
    wheel(&mut app, egui::vec2(0.0, 0.3));
    let v = viewer(&app);
    assert!((v.zoom - zoom1).abs() < 1e-9, "touchpad tidak zoom");
    assert!(v.center.1 != c1.1, "touchpad menggeser");
}

/// Foto menu klik kanan: Baca, Edit, Engineering kosong, Progres kosong.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_klik_kanan() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app();
    app.ctx.set_theme(egui::Theme::Light);
    app.run_steps(5);
    let shot = |app: &mut App, name: &str| {
        let pos = at(app, 0, [200.0, 300.0]);
        app.event(egui::Event::PointerMoved(pos));
        app.step();
        button(app, pos, egui::PointerButton::Secondary, true);
        button(app, pos, egui::PointerButton::Secondary, false);
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
        press(app, Modifiers::NONE, Key::Escape);
        app.run_steps(4);
    };
    shot(&mut app, "menu-baca");
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    app.run_steps(4);
    shot(&mut app, "menu-edit");
    press(&mut app, Modifiers::COMMAND, Key::Num3);
    app.run_steps(4);
    shot(&mut app, "menu-engineering");
}

/// Foto pita Engineering per tab, untuk dibandingkan dengan desain.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_pita() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.ctx.set_theme(egui::Theme::Light);
    for tab in ["Takeoff", "Progres", "Uji", "Otomatis", "Markup", "Laporan"] {
        // tab pita = yang paling atas; panel kanan juga punya "Takeoff" dan "Progres"
        app.get_all_by_label(tab)
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .expect("tab pita")
            .click();
        app.run_steps(3);
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("pita-{tab}.png")))
            .unwrap();
    }
}

/// Memilih Cari simbol dari tab Otomatis tidak melempar pita kembali ke tab Takeoff.
#[test]
fn auto_tab_stays_when_picking_find_symbol() {
    use crate::ribbon::Tab;
    let mut app = engineering();
    app.get_all_by_label("Otomatis")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("tab pita")
        .click();
    app.run_steps(3);
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Auto);
    click(&mut app, "Cari simbol");
    assert_eq!(viewer(&app).drawing.tool, Tool::Find);
    assert_eq!(viewer(&app).ribbon_tab(), Tab::Auto, "pita tetap Otomatis");
}

/// Klik kiri tidak menggeser lembar; klik tengah menggeser.
#[test]
fn left_drag_does_not_pan_but_middle_does() {
    let mut app = app();
    app.run_steps(3);
    let from = viewer(&app).canvas_rect.center();
    let drag = |app: &mut App, which: egui::PointerButton| {
        app.event(egui::Event::PointerMoved(from));
        app.step();
        button(app, from, which, true);
        for i in 1..=6 {
            app.event(egui::Event::PointerMoved(
                from + egui::vec2(0.0, 12.0 * i as f32),
            ));
            app.step();
        }
        button(app, from + egui::vec2(0.0, 72.0), which, false);
        app.run_steps(3);
    };
    let before = viewer(&app).center;
    drag(&mut app, egui::PointerButton::Primary);
    assert_eq!(viewer(&app).center, before, "klik kiri tidak menggeser");
    drag(&mut app, egui::PointerButton::Middle);
    assert_ne!(viewer(&app).center, before, "klik tengah menggeser");
}

/// Foto alur Cari simbol: langkah area, contoh, dan hasil sementara.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_cari_simbol() {
    use crate::detect_log::Found;
    use crate::find_flow::Stage;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.ctx.set_theme(egui::Theme::Light);
    app.get_all_by_label("Otomatis")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("tab pita")
        .click();
    app.run_steps(3);
    click(&mut app, "Cari simbol");
    let shot = |app: &mut App, name: &str| {
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(name))
            .unwrap();
    };
    shot(&mut app, "cari-1-area.png");
    {
        let v = viewer_mut(&mut app);
        let (w, h) = v.sizes[0];
        v.find_areas.insert(
            0,
            vec![
                [w as f64 * 0.2, h as f64 * 0.2],
                [w as f64 * 0.8, h as f64 * 0.2],
                [w as f64 * 0.8, h as f64 * 0.8],
                [w as f64 * 0.2, h as f64 * 0.8],
            ],
        );
        v.find_flow.as_mut().unwrap().stage = Stage::Sample;
    }
    shot(&mut app, "cari-2-contoh.png");
    {
        let v = viewer_mut(&mut app);
        let (w, h) = v.sizes[0];
        let flow = v.find_flow.as_mut().unwrap();
        // Contoh: setengah lingkaran bertangkai, tidak simetris agar putaran tampak.
        let side = 90;
        let gray = (0..side * side)
            .map(|k| {
                let (x, y) = ((k % side) as f64 - 45.0, (k / side) as f64 - 45.0);
                let arc = y <= 0.0 && (x.hypot(y) - 36.0).abs() < 2.0;
                let base = y.abs() < 2.0 && x.abs() < 42.0;
                let stem = x.abs() < 2.0 && (0.0..36.0).contains(&y);
                let tick = (y - 20.0).abs() < 2.0 && (0.0..20.0).contains(&x);
                if arc || base || stem || tick { 0 } else { 255 }
            })
            .collect();
        flow.set_sample(crate::symbols::Img {
            gray,
            w: side,
            h: side,
        });
        let found: Vec<Found> = (0..5)
            .map(|i| Found {
                turns: i % 4,
                page: 0,
                x: w as f64 * (0.3 + 0.1 * i as f64),
                y: h as f64 * 0.5,
                w: 30.0,
                h: 30.0,
                score: 0.9,
            })
            .collect();
        flow.add_hits(&found);
        flow.add_manual([w as f64 * 0.5, h as f64 * 0.65]);
        flow.picked.insert(2);
        flow.stage = Stage::Review;
    }
    shot(&mut app, "cari-3-hasil.png");
}

/// Area Cari simbol bentuk bebas: klik sudut, Enter menutup.
#[test]
fn find_area_accepts_free_polygon() {
    use crate::find_flow::Stage;
    let mut app = engineering();
    app.get_all_by_label("Otomatis")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("tab pita")
        .click();
    app.run_steps(3);
    click(&mut app, "Cari simbol");
    assert_eq!(viewer(&app).find_flow.as_ref().unwrap().stage, Stage::Area);
    let pts = [[100.0, 100.0], [300.0, 120.0], [200.0, 350.0]];
    for p in pts {
        click_at(&mut app, 0, p, egui::PointerButton::Primary);
    }
    assert_eq!(viewer(&app).find_flow.as_ref().unwrap().poly.len(), 3);
    press(&mut app, Modifiers::NONE, Key::Enter);
    let v = viewer(&app);
    assert_eq!(v.find_flow.as_ref().unwrap().stage, Stage::Sample);
    assert_eq!(v.find_areas.get(&0).map(Vec::len), Some(3));
}

/// Tinjau Cari simbol: klik menambah titik yang terlewat, seret langsung jadi contoh baru.
#[test]
fn find_review_adds_by_click_and_by_drag() {
    use crate::find_flow::Stage;
    let mut app = engineering();
    viewer_mut(&mut app).begin_find();
    viewer_mut(&mut app).drawing.tool = crate::measure::Tool::Find;
    viewer_mut(&mut app).find_flow.as_mut().unwrap().stage = Stage::Review;
    app.run_steps(3);
    tap(&mut app, [200.0, 300.0]);
    assert_eq!(viewer(&app).find_flow.as_ref().unwrap().kept(), 1);
    drag_page(&mut app, [100.0, 100.0], [150.0, 150.0]);
    assert_ne!(
        viewer(&app).find_flow.as_ref().map(|f| f.stage),
        Some(Stage::Area)
    );
    assert_eq!(viewer(&app).find_flow.as_ref().unwrap().kept(), 1);
}

/// Engineering menggambar satu lembar saja, juga saat zoom jauh; Baca tidak dibatasi.
#[test]
fn engineering_draws_only_the_active_sheet_when_zoomed_out() {
    let mut app = engineering();
    viewer_mut(&mut app).zoom = 0.02;
    app.run_steps(5);
    let v = viewer(&app);
    assert_eq!(v.only_page(), Some(v.page_at(v.center.1)));
    press(&mut app, Modifiers::COMMAND, Key::Num1);
    assert_eq!(viewer(&app).only_page(), None);
}

/// Mencoba panel samping dengan berkas nyata: `PDFKILL_UJI_BERKAS=<salinan .pkp/.pdf> cargo test uji_panel_berkas_nyata -- --ignored`
#[test]
#[ignore = "butuh berkas nyata lewat PDFKILL_UJI_BERKAS (pakai salinan, bukan aslinya)"]
fn uji_panel_berkas_nyata() {
    let file =
        std::path::PathBuf::from(std::env::var("PDFKILL_UJI_BERKAS").expect("PDFKILL_UJI_BERKAS"));
    let mut app = app_with(file);
    viewer_mut(&mut app).sidebar.shown = true;
    app.run_steps(5);
    for tab in ["Lembar", "Isi", "Halaman", "Lembar", "Isi", "Halaman"] {
        click(&mut app, tab);
        std::thread::sleep(Duration::from_millis(300));
        app.run_steps(5);
        eprintln!("tab {tab} ok");
    }
    for hint in [
        "Putar kiri 90°",
        "Putar kanan 90°",
        "Duplikat halaman",
        "Sisipkan halaman kosong sesudahnya",
        "Hapus halaman",
    ] {
        click(&mut app, hint);
        let start = Instant::now();
        while viewer(&app).sizes.is_empty() && start.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(20));
            app.step();
        }
        app.run_steps(5);
        eprintln!("alat {hint} ok");
    }
    for mode in [Key::Num1, Key::Num2, Key::Num3] {
        press(&mut app, Modifiers::COMMAND, mode);
        app.run_steps(5);
        eprintln!("mode {mode:?} ok");
    }
}

#[test]
fn result_toast_opens_pdf_in_a_new_tab() {
    let mut app = app();
    let target = sample();
    viewer_mut(&mut app).toast_file("PDF baru disimpan".into(), &target);
    app.run_steps(3);
    app.get_by_label("Folder");
    click(&mut app, "Buka");
    assert_eq!(viewer_mut(&mut app).new_tab_request, Some(target));
    assert!(viewer(&app).toast.is_none(), "toast hilang sesudah Buka");
}

#[test]
fn ocr_is_in_the_engineering_ribbon() {
    let mut app = engineering();
    viewer_mut(&mut app).ribbon.other = Some(crate::ribbon::Tab::Auto);
    app.run_steps(3);
    app.get_by_label("OCR halaman");
}

/// Foto dialog tanda tangan dengan pustaka bergambar.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_tanda_tangan() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = app();
    viewer_mut(&mut app).open_sign_demo();
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(30));
        app.step();
    }
    app.render()
        .expect("render")
        .save(folder.join("tanda-tangan.png"))
        .unwrap();
}

#[test]
fn placement_is_visual_and_enter_inserts_undoably() {
    use crate::doc_tools::Insert;
    let mut app = app();
    for _ in 0..50 {
        app.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(20));
        if !viewer(&app).sizes.is_empty() {
            break;
        }
    }
    viewer_mut(&mut app).start_placement(Insert::Text, "Halo".into());
    app.run_steps(3);
    assert!(viewer(&app).placement.is_some());
    app.get_by_label("Tempatkan");
    assert!(
        !viewer(&app).dirty(),
        "belum ada perubahan sebelum Tempatkan"
    );
    press(&mut app, Modifiers::NONE, Key::Enter);
    app.run_steps(3);
    assert!(viewer(&app).placement.is_none());
    assert!(viewer(&app).dirty());
    viewer_mut(&mut app).start_placement(Insert::Link, "https://example.org".into());
    app.run_steps(3);
    press(&mut app, Modifiers::NONE, Key::Escape);
    app.run_steps(3);
    assert!(
        viewer(&app).placement.is_none(),
        "Esc membatalkan tanpa mengubah"
    );
}

#[test]
fn flatten_bakes_app_markup_and_hides_it() {
    let mut app = app();
    for _ in 0..50 {
        app.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(20));
        if !viewer(&app).sizes.is_empty() {
            break;
        }
    }
    let viewer = viewer_mut(&mut app);
    viewer.flatten_document();
    assert!(
        !viewer.dirty(),
        "tanpa apa pun untuk diratakan tidak ada perubahan"
    );
    let project = viewer.project.as_mut().unwrap();
    project
        .markup
        .add("pen", 0, vec![[10.0, 10.0], [80.0, 40.0]], "#ff3b30", None)
        .unwrap();
    let before = project.pdf.len();
    viewer.flatten_document();
    let project = viewer.project.as_ref().unwrap();
    assert!(project.pdf.len() > before, "garis dilukis ke isi halaman");
    assert!(!project.markup.data.show, "markup aplikasi disembunyikan");
    assert_eq!(project.markup.data.items.len(), 1, "datanya tetap ada");
}

/// Foto fitur 2.0.1: bilah markup, penempatan, dialog Kelola halaman, spanduk skala.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_rilis() {
    use crate::doc_tools::Insert;
    use crate::markup_view::MarkupTool;
    use crate::pages::PageOp;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let shot = |app: &mut App, name: &str| {
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    };
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    shot(&mut app, "edit");
    viewer_mut(&mut app).set_markup_tool(MarkupTool::Pen);
    shot(&mut app, "bilah-markup");
    viewer_mut(&mut app).set_markup_tool(MarkupTool::Pen);
    viewer_mut(&mut app).start_placement(Insert::Text, "DISETUJUI".into());
    shot(&mut app, "penempatan");
    press(&mut app, Modifiers::NONE, Key::Escape);
    viewer_mut(&mut app).open_page_tool(PageOp::Delete);
    shot(&mut app, "kelola-halaman");
    let mut app = engineering();
    shot(&mut app, "spanduk-skala");
}

#[test]
fn right_click_cuts_a_progress_line_then_joins_it_back() {
    let mut app = app_with(progress_project());
    let progress = &viewer(&app).project.as_ref().unwrap().progress;
    let count = progress.data.items.len();
    let line = progress
        .data
        .items
        .iter()
        .find(|m| m.shape == crate::progress::Shape::Line)
        .expect("contoh punya garis");
    let (a, b) = (line.pts[0], line.pts[1]);
    let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    click_at(&mut app, 0, middle, egui::PointerButton::Secondary);
    app.run_steps(3);
    app.get_by_label("Salin ke lembar");
    click(&mut app, "Potong di sini");
    let items = &viewer(&app).project.as_ref().unwrap().progress.data.items;
    assert_eq!(items.len(), count + 1);

    let ids: Vec<u64> = viewer(&app).marks.selected.iter().copied().collect();
    viewer_mut(&mut app)
        .execute("progress.join", &serde_json::json!({ "ids": ids }))
        .unwrap();
    let items = &viewer(&app).project.as_ref().unwrap().progress.data.items;
    assert_eq!(items.len(), count);
}

#[test]
fn crash_after_page_edit_restores_the_edited_pdf() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-pemulihan-edit");
    let _ = std::fs::remove_dir_all(&folder);
    let count = || std::fs::read_dir(&folder).map_or(0, Iterator::count);
    let wait = |app: &mut App, pages: usize| {
        let start = Instant::now();
        while viewer(app).sizes.len() != pages {
            assert!(start.elapsed() < Duration::from_secs(10), "{pages} halaman");
            std::thread::sleep(Duration::from_millis(5));
            app.step();
        }
        app.run_steps(3);
    };

    let mut first = app();
    viewer_mut(&mut first).recovery_folder = Some(folder.clone());
    press(&mut first, Modifiers::COMMAND, Key::Num2);
    viewer_mut(&mut first).ribbon.other = Some(crate::ribbon::Tab::Pages);
    first.run_steps(3);
    click(&mut first, "Duplikat");
    click(&mut first, "Terapkan");
    wait(&mut first, 3);
    assert_eq!(count(), 2, "JSON dan PDF");
    drop(first);

    let mut second = app();
    viewer_mut(&mut second).recovery_folder = Some(folder.clone());
    viewer_mut(&mut second).open(sample());
    wait(&mut second, 2);
    click(&mut second, "Pulihkan");
    wait(&mut second, 3);
    assert!(viewer(&second).dirty());

    // Diurungkan ke berkas asli: salinannya ikut dibuang.
    viewer_mut(&mut second).undo();
    wait(&mut second, 2);
    assert_eq!(count(), 0);
}

#[test]
fn image_on_the_page_is_lifted_placed_again_and_deleted() {
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    app.run_steps(3);
    let old = [100.0, 200.0, 200.0, 260.0];
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(5, 3, image::Rgba([200, 0, 0, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let viewer_now = viewer_mut(&mut app);
    let pdf = viewer_now.project.as_ref().unwrap().pdf.clone();
    let bytes = crate::doc_ops::add_image(&pdf, 0, old, png.get_ref()).unwrap();
    viewer_now.apply_bytes(bytes).unwrap();
    // Utas pekerja memuat ulang dokumen; tanpa menunggu, Enter bisa datang terlalu cepat.
    let start = Instant::now();
    while viewer(&app).sizes.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }
    app.run_steps(5);

    viewer_mut(&mut app).image_hit = Some((0, old));
    viewer_mut(&mut app).image_action(6);
    viewer_mut(&mut app).placement.as_mut().unwrap().rect = [10.0, 10.0, 60.0, 40.0];
    press(&mut app, Modifiers::NONE, Key::Enter);
    app.run_steps(5);
    assert!(viewer(&app).placement.is_none(), "diterapkan");
    // Kotak lama sudah kosong; di kotak baru gambarnya bisa dihapus.
    assert!(viewer(&app).edited_image(0, old, None).is_err());
    viewer_mut(&mut app).image_hit = Some((0, [10.0, 10.0, 60.0, 40.0]));
    viewer_mut(&mut app).image_action(7);
    assert!(
        viewer(&app)
            .edited_image(0, [10.0, 10.0, 60.0, 40.0], None)
            .is_err()
    );
}

/// Menu klik kanan baru dan dialog Salin ke lembar.
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_menu_baru() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let shot = |app: &mut App, name: &str| {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("{name}.png")))
            .unwrap();
    };
    let mut app = app_with(progress_project());
    app.ctx.set_theme(egui::Theme::Light);
    click_at(&mut app, 0, [170.0, 360.0], egui::PointerButton::Primary);
    press(&mut app, Modifiers::COMMAND, Key::A);
    let line = viewer(&app).project.as_ref().unwrap().progress.data.items[0].clone();
    let (a, b) = (line.pts[0], line.pts[1]);
    let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    click_at(&mut app, 0, middle, egui::PointerButton::Secondary);
    shot(&mut app, "menu-garis");
    click(&mut app, "Salin ke lembar");
    shot(&mut app, "dialog-salin");

    let mut app = self::app();
    app.ctx.set_theme(egui::Theme::Light);
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(5, 3, image::Rgba([200, 60, 60, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let pdf = viewer(&app).project.as_ref().unwrap().pdf.clone();
    let bytes =
        crate::doc_ops::add_image(&pdf, 0, [100.0, 200.0, 300.0, 320.0], png.get_ref()).unwrap();
    viewer_mut(&mut app).apply_bytes(bytes).unwrap();
    shot(&mut app, "gambar");
    click_at(&mut app, 0, [200.0, 260.0], egui::PointerButton::Secondary);
    shot(&mut app, "menu-gambar");
    click(&mut app, "Ubah posisi dan ukuran");
    shot(&mut app, "gambar-diangkat");
}

#[test]
fn exported_markup_pdf_carries_the_signature() {
    let mut app = engineering();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 4, image::Rgba([0, 0, 0, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    use base64::Engine as _;
    let url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png.get_ref())
    );
    let project = viewer_mut(&mut app).project.as_mut().unwrap();
    project
        .markup
        .add_sign(0, [100.0, 100.0], &url, 80.0, 40.0)
        .unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/uji-ttd-ekspor.pdf");
    let _ = std::fs::remove_file(&path);
    viewer_mut(&mut app)
        .write_output(crate::report_tools::Output::Markup, &path)
        .unwrap();
    let bytes = std::sync::Arc::new(std::fs::read(&path).unwrap());
    let shown = hayro::hayro_syntax::Pdf::new(bytes).unwrap();
    let content = crate::extract::page_content(
        &shown.pages()[0],
        &hayro::hayro_interpret::InterpreterCache::new(),
        &hayro::hayro_interpret::InterpreterSettings::default(),
    );
    assert_eq!(content.images.len(), 1, "tanda tangan ikut");
}

#[test]
fn page_grid_moves_pages_and_cancel_brings_them_back() {
    use crate::ribbon::Tab;
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    viewer_mut(&mut app).ribbon.other = Some(Tab::Pages);
    app.run_steps(3);
    click(&mut app, "Susun ulang");
    assert!(viewer(&app).page_grid.is_some());
    // Hapus tanpa centang tidak membuka dialog.
    click(&mut app, "Hapus halaman");
    assert!(viewer(&app).dialogs.pages.is_none());
    let before = viewer(&app).project.as_ref().unwrap().pdf.clone();
    click(&mut app, "Lembar 2");
    let grid = viewer(&app).page_grid.as_ref().unwrap();
    assert_eq!(grid.range, "2");
    viewer_mut(&mut app).page_grid.as_mut().unwrap().after = "0".into();
    // Bar judul juga punya "Simpan"; yang terakhir milik panel kisi.
    app.query_all_by_role_and_label(egui::Role::Button, "Simpan")
        .last()
        .unwrap()
        .click();
    app.run_steps(3);
    // Pindahan diterapkan, lalu menunggu halaman terbaca sebelum menyimpan.
    assert!(viewer(&app).project.as_ref().unwrap().pdf != before);
    assert!(viewer(&app).page_history.len() == 1);

    let mut app = self::app();
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    viewer_mut(&mut app).ribbon.other = Some(Tab::Pages);
    app.run_steps(3);
    click(&mut app, "Susun ulang");
    let before = viewer(&app).project.as_ref().unwrap().pdf.clone();
    viewer_mut(&mut app).pages_now(crate::pages::PageOp::Duplicate, &[0], 0);
    let start = Instant::now();
    while viewer(&app).sizes.len() != 3 {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }
    app.run_steps(3);
    click(&mut app, "Batal");
    assert!(viewer(&app).page_grid.is_none());
    assert!(viewer(&app).project.as_ref().unwrap().pdf == before);
}

#[test]
#[ignore = "butuh GPU; jalankan dengan PDFKILL_FOTO"]
fn foto_kisi() {
    use crate::ribbon::Tab;
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    for (theme, name) in [(egui::Theme::Light, "terang"), (egui::Theme::Dark, "gelap")] {
        let mut app = app();
        app.ctx.set_theme(theme);
        press(&mut app, Modifiers::COMMAND, Key::Num2);
        for _ in 0..3 {
            let all: Vec<usize> = (0..viewer(&app).sizes.len()).collect();
            viewer_mut(&mut app).pages_now(crate::pages::PageOp::Duplicate, &all, 0);
            let start = Instant::now();
            while viewer(&app).sizes.is_empty() {
                assert!(start.elapsed() < Duration::from_secs(10));
                app.step();
            }
        }
        viewer_mut(&mut app).ribbon.other = Some(Tab::Pages);
        app.run_steps(3);
        click(&mut app, "Susun ulang");
        for page in ["Lembar 3", "Lembar 4", "Lembar 9"] {
            click(&mut app, page);
        }
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        app.render()
            .expect("render")
            .save(folder.join(format!("kisi-{name}.png")))
            .unwrap();
    }
}

#[test]
fn double_click_adds_and_removes_a_progress_vertex() {
    let mut app = app_with(progress_project());
    let points = |app: &App| {
        let progress = &viewer(app).project.as_ref().unwrap().progress;
        progress.marker(2).unwrap().pts.len()
    };
    let double = |app: &mut App, p: [f64; 2]| {
        let pos = at(app, 0, p);
        app.event(egui::Event::PointerMoved(pos));
        app.step();
        for _ in 0..2 {
            button(app, pos, egui::PointerButton::Primary, true);
            button(app, pos, egui::PointerButton::Primary, false);
        }
        app.run_steps(3);
    };
    // Tiap langkah tiruan 0,25 detik, jadi batas klik ganda dilonggarkan.
    app.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 0.8);
    tap(&mut app, [170.0, 360.0]);
    // Tengah tepi atas area: titik baru.
    double(&mut app, [175.0, 300.0]);
    assert_eq!(points(&app), 5);
    double(&mut app, [175.0, 300.0]);
    assert_eq!(points(&app), 4);
}

/// Gambar Takeoff saat menganggur (pita langkah dan pil mode): `PDFKILL_FOTO=<folder> cargo test foto_pemula -- --ignored`
#[test]
#[ignore = "alat cek visual; butuh GPU dan variabel PDFKILL_FOTO"]
fn foto_pemula() {
    let folder = std::path::PathBuf::from(std::env::var("PDFKILL_FOTO").expect("PDFKILL_FOTO"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = engineering();
    app.get_all_by_label("Takeoff").next().unwrap().click();
    for (theme, name) in [
        (egui::Theme::Light, "pemula-terang"),
        (egui::Theme::Dark, "pemula-gelap"),
    ] {
        app.ctx.set_theme(theme);
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(30));
            app.step();
        }
        let image = app.render().expect("render");
        image.save(folder.join(format!("{name}.png"))).unwrap();
    }
}
