//! Prototipe Tahap 1: uji render `egui` + `hayro`.

mod bench;
mod render;
mod viewer;
mod worker;

use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let first = args.next();

    let result = if first.as_deref().is_some_and(|a| a.as_os_str() == "--bench") {
        match (args.next(), args.next()) {
            (Some(file), Some(out)) => bench::run(&file, &out),
            _ => Err("pakai: pdfkill --bench berkas.pdf folder-hasil".into()),
        }
    } else {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1440.0, 900.0]),
            ..Default::default()
        };
        eframe::run_native(
            "PDFKill (uji render)",
            options,
            Box::new(|cc| Ok(Box::new(viewer::Viewer::new(cc.egui_ctx.clone(), first)))),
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
