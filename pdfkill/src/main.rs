//! Prototipe uji `egui` + `hayro` (Tahap 1 dan 2).
// Tanpa jendela konsol pada build release; keluaran perintah `--...` tetap bisa dialihkan lewat pipa.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_extra;
mod background;
mod bench;
mod brush;
mod canvas_menu;
mod color_pick;
mod commands;
mod comments;
mod confine;
mod control;
mod coords;
mod deskew;
mod detect_log;
mod dialog;
mod doc_ops;
mod doc_tools;
mod dock;
mod earthwork;
mod edit;
mod extract;
mod file_types;
mod find_flow;
mod grid;
mod grid_view;
mod history;
mod icons;
mod image_menu;
mod keymap;
mod labels;
mod layers;
mod mapping;
mod mapping_view;
mod markup;
mod markup_export;
mod markup_view;
mod measure;
mod merge;
mod motion;
mod ocr;
mod ocr_view;
mod outline;
mod overlay_text;
mod page_grid;
mod page_labels;
mod pages;
mod panel;
mod pdf_export;
mod pdfkill_updater;
mod pkp;
mod placement;
mod presets;
mod print;
mod print_dialog;
mod probe;
mod progress;
mod progress_dialog;
mod progress_table;
mod progress_tools;
mod progress_view;
mod project;
mod rab;
mod recovery;
mod rectify;
mod remap;
mod render;
mod report;
mod report_pdf;
mod report_tools;
mod revision;
mod ribbon;
mod rooms;
mod scales;
mod sheets;
mod sheets_view;
mod shell;
mod sidebar;
mod signature;
mod skrip;
mod slope;
mod snap;
mod symbols;
mod sysfont;
mod tag_view;
mod tags;
mod takeoff;
mod takeoff_list;
mod takeoff_more;
mod takeoff_tools;
mod text_edit;
mod text_edit_view;
mod text_marks;
mod theme;
mod timing;
#[cfg(windows)]
#[cfg(test)]
mod ui_tests;
mod updater_view;
mod vector_view;
mod vectorize;
mod viewer;
mod worker;
mod workspace;
mod xlsx;
mod xref_view;
mod zones;

use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;

fn main() -> ExitCode {
    timing::mark("main");
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let first = args.next();

    let mode = first
        .as_deref()
        .and_then(|a| a.to_str())
        .filter(|a| a.starts_with("--"));
    let result = if mode == Some("--perintah") {
        let args: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
        control::run_command(&args)
    } else if mode == Some("--daftar-berkas") {
        std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| file_types::register(&exe))
    } else if mode == Some("--lepas-berkas") {
        file_types::unregister()
    } else if mode == Some("--tanpa-jendela") {
        let rest: Vec<PathBuf> = args.collect();
        headless(&rest)
    } else if mode == Some("--mcp") {
        let args: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
        control::run_mcp(&args)
    } else if mode == Some("--kendali") {
        match args.next().and_then(|a| a.to_str()?.parse().ok()) {
            Some(port) => open_window(args.next(), Some(port)),
            None => Err("pakai: pdfkill --kendali <port, 0 = otomatis> [berkas]".into()),
        }
    } else if mode == Some("--gabung") {
        let files: Vec<PathBuf> = args.collect();
        probe::combine(&files)
    } else if let Some(mode) = mode {
        match (mode, args.next(), args.next()) {
            ("--bench", Some(file), Some(out)) => bench::run(&file, &out),
            ("--vektor", Some(file), Some(out)) => probe::vectors(&file, &out),
            ("--tulis", Some(file), Some(out)) => probe::write(&file, &out),
            ("--pkp", Some(file), None) => probe::project(&file),
            ("--isi", Some(file), None) => probe::contents(&file),
            ("--total", Some(file), None) => probe::totals(&file),
            ("--progres", Some(file), None) => probe::progress(&file),
            ("--rekap", Some(file), Some(out)) => probe::report(&file, &out),
            ("--simpan-ulang", Some(file), Some(out)) => probe::resave(&file, &out),
            _ => Err(
                "pakai: pdfkill [--bench|--vektor|--tulis berkas.pdf folder] [--pkp berkas.pkp] [--isi berkas.pdf] [--total|--progres berkas.pkp] [--simpan-ulang berkas.pkp hasil.pkp] [--rekap berkas.pkp folder] [--gabung hasil.pdf a.pdf b.pdf ...]"
                    .into(),
            ),
        }
    } else {
        open_window(first, None)
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// `pdfkill --tanpa-jendela SKRIP [BERKAS.pdf] [--lanjut]`: jalankan skrip perintah tanpa jendela.
fn headless(args: &[PathBuf]) -> Result<(), String> {
    let keep_going = args.iter().any(|a| a == "--lanjut");
    let mut files = args.iter().filter(|a| *a != "--lanjut");
    let script = files
        .next()
        .ok_or("pakai: pdfkill --tanpa-jendela <skrip.jsonl> [berkas.pdf] [--lanjut]")?;
    let text = std::fs::read_to_string(script).map_err(|e| format!("{}: {e}", script.display()))?;
    skrip::run_headless(&text, files.next().cloned(), keep_going)
}

/// Tampilkan jendela. Mesin gambar bawaan `glow` (OpenGL): mulai jauh lebih cepat dan hemat
/// memori daripada `wgpu`. Bila OpenGL gagal menyala, aplikasi dijalankan ulang dengan `wgpu`
/// (`PDFKILL_WGPU`), karena jendela tidak bisa dibuat dua kali dalam satu proses.
fn open_window(first: Option<PathBuf>, control: Option<u16>) -> Result<(), String> {
    let fallback = std::env::var_os("PDFKILL_WGPU").is_some();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_icon(window_icon())
            .with_min_inner_size([900.0, 600.0])
            .with_inner_size(ribbon::saved_window())
            .with_maximized(true),
        renderer: if fallback {
            eframe::Renderer::Wgpu
        } else {
            eframe::Renderer::Glow
        },
        ..Default::default()
    };
    let mut started = false;
    let result = eframe::run_native(
        "PDFKill",
        options,
        Box::new(|cc| {
            // Jendela dan GPU sudah siap saat penutup ini dipanggil.
            started = true;
            timing::mark("jendela");
            theme::install(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            let mut app = viewer::Viewer::new(cc.egui_ctx.clone(), first);
            if let Some(port) = control {
                app.start_control(port, &cc.egui_ctx);
            }
            Ok(Box::new(workspace::Workspace::new(app)))
        }),
    );
    // Jendela sudah tertutup: pasang pembaruan yang sudah diunduh dan diverifikasi.
    pdfkill_updater::launch_pending();
    match result {
        Err(error) if !started && !fallback => {
            let program = std::env::current_exe().map_err(|e| e.to_string())?;
            std::process::Command::new(program)
                .args(std::env::args_os().skip(1))
                .env("PDFKILL_WGPU", "1")
                .spawn()
                .map_err(|e| format!("{error}; menjalankan ulang gagal: {e}"))?;
            Ok(())
        }
        other => other.map_err(|e| e.to_string()),
    }
}

/// Ikon jendela (taskbar dan Alt+Tab), dari `desain/app-icon/64.png`.
fn window_icon() -> egui::IconData {
    let png = include_bytes!("../../desain/app-icon/64.png");
    let img = image::load_from_memory(png)
        .expect("ikon aplikasi")
        .to_rgba8();
    egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }
}
