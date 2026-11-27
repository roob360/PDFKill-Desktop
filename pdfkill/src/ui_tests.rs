//! Tes antarmuka tanpa jendela: klik widget menurut nama, periksa keadaan.

use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::viewer::{Mode, Viewer};

/// PDF kecil dua halaman untuk dibuka oleh aplikasi.
fn sample() -> std::path::PathBuf {
    use lopdf::{Document, Object, dictionary};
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
        doc.objects.insert(
            pages_id,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => 2,
                "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
            }
            .into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        let path = std::env::temp_dir().join(format!("pdfkill-uji-{}.pdf", std::process::id()));
        doc.save(&path).unwrap();
        path
    })
    .clone()
}

/// Aplikasi dengan dokumen terbuka.
fn app() -> Harness<'static, Option<Viewer>> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_ui_state(
            |ui, state: &mut Option<Viewer>| {
                // Bingkai pertama hanya memasang huruf dan tema.
                match state {
                    None => {
                        crate::theme::install(ui.ctx());
                        egui_extras::install_image_loaders(ui.ctx());
                        *state = Some(Viewer::new(ui.ctx().clone(), Some(sample())));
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
