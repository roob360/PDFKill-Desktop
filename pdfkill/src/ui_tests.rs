//! Tes antarmuka tanpa jendela: klik widget menurut nama, periksa keadaan.

use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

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
    app.get_by_label("Tampilan");
}

#[test]
fn flyout_opens_pins_and_closes() {
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num3);
    click(&mut app, "Ukur");
    assert_eq!(viewer(&app).flyout, Some(1));
    let free = viewer(&app).left_inset();

    click(&mut app, "Sematkan");
    assert!(viewer(&app).pinned);
    assert_eq!(viewer(&app).flyout, Some(1));
    assert!(
        viewer(&app).left_inset() > free,
        "kanvas bergeser saat disematkan"
    );

    // Esc tidak menutup flyout yang disematkan.
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert_eq!(viewer(&app).flyout, Some(1));

    click(&mut app, "Lepas sematan");
    assert!(!viewer(&app).pinned);
    press(&mut app, Modifiers::NONE, Key::Escape);
    assert_eq!(viewer(&app).flyout, None);
}

#[test]
fn group_button_toggles_and_mode_change_closes_flyout() {
    let mut app = app();
    press(&mut app, Modifiers::COMMAND, Key::Num2);
    click(&mut app, "Halaman");
    assert_eq!(viewer(&app).flyout, Some(0));
    click(&mut app, "Halaman");
    assert_eq!(viewer(&app).flyout, None);
    click(&mut app, "Sisipkan");
    press(&mut app, Modifiers::COMMAND, Key::Num1);
    assert_eq!(viewer(&app).flyout, None);
}

#[test]
fn hand_tool_snap_find_and_close() {
    let mut app = app();
    click(&mut app, "Geser");
    assert!(viewer(&app).hand);
    click(&mut app, "Pilih");
    assert!(!viewer(&app).hand);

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

    click(&mut app, "×");
    assert!(viewer(&app).sizes.is_empty() && viewer(&app).name.is_empty());
    app.get_by_label("Pilih berkas…");
}

#[test]
fn fitted_page_follows_room_but_manual_zoom_is_kept() {
    let mut app = app();
    // Persempit sampai lebar menentukan ukuran pas.
    app.set_size(egui::vec2(560.0, 900.0));
    app.run_steps(3);
    let before = viewer(&app).zoom;
    click(&mut app, "Panel lembar");
    assert!(viewer(&app).zoom < before);
    click(&mut app, "Panel lembar");
    assert!((viewer(&app).zoom - before).abs() < 1e-6);

    press(&mut app, Modifiers::COMMAND, Key::Plus);
    let manual = viewer(&app).zoom;
    click(&mut app, "Panel lembar");
    assert_eq!(viewer(&app).zoom, manual);
}

#[test]
fn sidebar_shows_thumbnails_jumps_and_lists_contents() {
    use crate::sidebar::{Contents, Tab};
    let mut app = app();
    let without = viewer(&app).left_inset();
    let fitted_zoom = viewer(&app).zoom;
    click(&mut app, "Panel lembar");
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

    click(&mut app, "Panel lembar");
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
        click(&mut app, "Panel lembar");
        shot(&mut app, "halaman");
        click(&mut app, "Isi");
        shot(&mut app, "isi");
        click(&mut app, "Panel lembar");
        press(&mut app, Modifiers::COMMAND, Key::Num3);
        click(&mut app, "Ukur");
        click(&mut app, "Sematkan");
        shot(&mut app, "semat");
    }
}
