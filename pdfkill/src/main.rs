//! Prototipe uji `egui` + `hayro` (Tahap 1 dan 2).

mod bench;
mod dock;
mod edit;
mod extract;
mod icons;
mod measure;
mod merge;
mod outline;
mod panel;
mod pkp;
mod probe;
mod project;
mod recovery;
mod render;
mod shell;
mod sidebar;
mod snap;
mod takeoff;
mod theme;
#[cfg(test)]
mod ui_tests;
mod viewer;
mod worker;

use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let first = args.next();

    let mode = first
        .as_deref()
        .and_then(|a| a.to_str())
        .filter(|a| a.starts_with("--"));
    let result = if mode == Some("--gabung") {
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
            ("--simpan-ulang", Some(file), Some(out)) => probe::resave(&file, &out),
            _ => Err(
                "pakai: pdfkill [--bench|--vektor|--tulis berkas.pdf folder] [--pkp berkas.pkp] [--isi berkas.pdf] [--total berkas.pkp] [--simpan-ulang berkas.pkp hasil.pkp] [--gabung hasil.pdf a.pdf b.pdf ...]"
                    .into(),
            ),
        }
    } else {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1440.0, 900.0]),
            ..Default::default()
        };
        eframe::run_native(
            "PDFKill",
            options,
            Box::new(|cc| {
                theme::install(&cc.egui_ctx);
                egui_extras::install_image_loaders(&cc.egui_ctx);
                Ok(Box::new(viewer::Viewer::new(cc.egui_ctx.clone(), first)))
            }),
        )
        .map_err(|e| e.to_string())
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
