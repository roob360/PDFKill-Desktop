//! Uji Tahap 2 tanpa jendela.
//! `--vektor berkas.pdf folder` · `--tulis berkas.pdf folder` · `--pkp berkas.pkp`

use std::path::{Path, PathBuf};
use std::time::Instant;

use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Point;
use serde_json::json;

use crate::snap::SnapIndex;
use crate::takeoff::{Data, Takeoff};
use crate::{edit, extract, merge, outline, pkp};

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Ambil garis dan teks halaman awal, tengah, akhir; simpan JSON untuk dibandingkan.
pub fn vectors(file: &Path, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(text)?;
    let pdf = Pdf::new(std::fs::read(file).map_err(text)?).map_err(|e| format!("{e:?}"))?;
    let pages = pdf.pages();
    let cache = InterpreterCache::new();
    let settings = InterpreterSettings::default();
    let mut picks = vec![0, pages.len() / 2, pages.len().saturating_sub(1)];
    picks.dedup();

    for index in picks {
        let Some(page) = pages.get(index) else {
            continue;
        };
        let start = Instant::now();
        let content = extract::page_content(page, &cache, &settings);
        let extract_ms = start.elapsed().as_millis();

        let (plain, _) = extract::plain_text(&content.chars);
        let segs: Vec<[f64; 4]> = content
            .segs
            .iter()
            .map(|[a, b]| [a.x, a.y, b.x, b.y])
            .collect();
        let chars: Vec<_> = content
            .chars
            .iter()
            .map(|c| json!([c.text, c.origin.x, c.origin.y, c.size]))
            .collect();
        // Cari kata pertama yang cukup panjang.
        let word = plain
            .split(|c| !c.is_alphanumeric())
            .find(|w| w.len() >= 4)
            .map(|w| w.iter().collect::<String>());
        let start = Instant::now();
        let found = word.map_or(0, |w| extract::find(&content.chars, &w).len());
        println!(
            "h{} cari_ms={} temuan={found}",
            index + 1,
            start.elapsed().as_millis()
        );
        let verts = content.verts.len();
        let count = content.segs.len();

        let start = Instant::now();
        let snap = SnapIndex::new(&content.verts, content.segs);
        let index_ms = start.elapsed().as_millis();

        // Pencarian di titik-titik tersebar di halaman, radius 8.
        let (w, h) = page.render_dimensions();
        let mut hits = 0;
        let mut slowest = 0;
        let start = Instant::now();
        for i in 0..2000u32 {
            let p = Point::new(
                (i * 7919 % 2000) as f64 / 2000.0 * w as f64,
                (i * 104_729 % 1999) as f64 / 1999.0 * h as f64,
            );
            let one = Instant::now();
            hits += snap.nearest(p, 8.0).is_some() as u32;
            slowest = slowest.max(one.elapsed().as_micros());
        }
        println!(
            "h{} ekstrak_ms={extract_ms} ruas={count} sudut={verts} huruf={} indeks_ms={index_ms} \
             snap_rata_us={} snap_maks_us={slowest} kena={hits}",
            index + 1,
            chars.len(),
            start.elapsed().as_micros() / 2000,
        );
        let dump =
            json!({ "segs": segs, "chars": chars, "text": plain.iter().collect::<String>() });
        std::fs::write(out.join(format!("h{}.json", index + 1)), dump.to_string()).map_err(text)?;
    }
    Ok(())
}

/// Putar + anotasi halaman 1, hapus halaman tengah, gabung dengan diri sendiri.
pub fn write(file: &Path, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(text)?;
    let start = Instant::now();
    let doc = lopdf::Document::load(file).map_err(text)?;
    let count = doc.get_pages().len() as u32;
    println!("muat_ms={} halaman={count}", start.elapsed().as_millis());

    let save = |name: &str, mut doc: lopdf::Document, start: Instant| -> Result<(), String> {
        let path = out.join(name);
        doc.save(&path).map_err(text)?;
        let size = std::fs::metadata(&path).map_err(text)?.len();
        let pages = Pdf::new(std::fs::read(&path).map_err(text)?)
            .map_err(|e| format!("{e:?}"))?
            .pages()
            .len();
        println!(
            "{name} ms={} MB={:.1} halaman={pages}",
            start.elapsed().as_millis(),
            size as f64 / 1e6
        );
        Ok(())
    };

    let start = Instant::now();
    let mut turned = doc.clone();
    edit::rotate(&mut turned, 1, 90)?;
    edit::add_square(&mut turned, 1, [50.0, 50.0, 250.0, 150.0])?;
    save("putar-anotasi.pdf", turned, start)?;

    if count > 1 {
        let start = Instant::now();
        let mut shorter = doc.clone();
        edit::delete(&mut shorter, &[count / 2 + 1])?;
        save("hapus.pdf", shorter, start)?;
    }

    let start = Instant::now();
    save("gabung.pdf", merge::merge(vec![doc.clone(), doc])?, start)?;
    Ok(())
}

/// Baca `.pkp`, tulis ulang di memori, pastikan tidak ada yang berubah. Isi tidak dicetak.
pub fn project(file: &Path) -> Result<(), String> {
    let original = std::fs::read(file).map_err(text)?;
    let project = pkp::decode(&original)?;
    let again = pkp::encode(&project)?;
    let count = |v: &serde_json::Value| v.as_array().map_or(0, Vec::len);
    let takeoff = &project.data["takeoff"];
    let pages = Pdf::new(project.pdf.clone())
        .map(|p| p.pages().len())
        .map_err(|e| format!("{e:?}"))?;
    println!(
        "versi={} item={} ukuran={} dimensi={} progres={} anotasi={} halaman_pdf={pages} (tercatat {}) identik={}",
        project.data["version"],
        count(&takeoff["items"]),
        count(&takeoff["measures"]),
        count(&takeoff["dimensions"]),
        count(&project.data["progress"]["items"]),
        count(&project.data["annotations"]["items"]),
        project.data["pdf"]["pages"],
        again == original,
    );
    Ok(())
}

/// `files[0]` = hasil, sisanya = berkas yang digabung berurutan.
pub fn combine(files: &[PathBuf]) -> Result<(), String> {
    let [out, sources @ ..] = files else {
        return Err("pakai: --gabung hasil.pdf a.pdf b.pdf ...".into());
    };
    if sources.len() < 2 {
        return Err("perlu minimal dua berkas".into());
    }
    let documents = sources
        .iter()
        .map(|s| lopdf::Document::load(s).map_err(text))
        .collect::<Result<Vec<_>, _>>()?;
    merge::merge(documents)?.save(out).map_err(text)?;
    Ok(())
}

/// Cetak daftar isi sebagai JSON `[[tingkat, judul, halaman]]` untuk dibandingkan.
pub fn contents(file: &Path) -> Result<(), String> {
    let list: Vec<_> = outline::load(&std::fs::read(file).map_err(text)?)?
        .into_iter()
        .map(|e| json!([e.depth + 1, e.title, e.page.map_or(-1, |p| p as i64 + 1)]))
        .collect();
    println!("{}", serde_json::Value::from(list));
    Ok(())
}

/// Total tiap item takeoff dari `.pkp` sebagai JSON, untuk dibandingkan dengan aplikasi lama.
/// Nama item tidak dicetak.
pub fn totals(file: &Path) -> Result<(), String> {
    let project = pkp::decode(&std::fs::read(file).map_err(text)?)?;
    let data: Data = serde_json::from_value(project.data["takeoff"].clone()).map_err(text)?;
    let takeoff = Takeoff::new(data);
    let rows: Vec<_> = takeoff
        .data
        .items
        .iter()
        .map(|item| {
            let t = takeoff.totals(item.id);
            json!({
                "id": item.id, "count": t.count, "unscaled": t.unscaled, "gross": t.gross,
                "deduct": t.deduct, "value": t.value, "wallArea": t.wall_area, "volume": t.volume,
                "perimeter": t.perimeter, "final": t.amount,
                "finalUnit": t.unit.map(|u| u.label()), "order": t.order,
            })
        })
        .collect();
    println!("{}", serde_json::Value::from(rows));
    Ok(())
}

/// Buka `.pkp` lalu simpan lagi lewat jalur aplikasi, untuk dibandingkan.
pub fn resave(file: &Path, out: &Path) -> Result<(), String> {
    let mut opened = crate::project::Opened::load(file)?;
    let name = opened.pdf_name().unwrap_or("dokumen.pdf").to_owned();
    let pages = Pdf::new(opened.pdf.to_vec())
        .map(|p| p.pages().len())
        .unwrap_or(1);
    opened.save(out, &name, pages)
}

/// Ringkasan progres per halaman sebagai JSON, untuk dibandingkan dengan aplikasi lama.
/// Nama elemen tidak dicetak.
pub fn progress(file: &Path) -> Result<(), String> {
    let opened = crate::project::Opened::load(file)?;
    let progress = &opened.progress;
    let pages: std::collections::BTreeSet<usize> = progress
        .data
        .items
        .iter()
        .map(|m| m.page)
        .chain(progress.data.sheets.keys().filter_map(|k| k.parse().ok()))
        .collect();
    let rows: Vec<_> = pages
        .into_iter()
        .map(|page| {
            let s = progress.summary(page);
            let sheet = progress.sheet(page);
            let elements: Vec<_> = progress
                .data
                .items
                .iter()
                .filter(|m| m.page == page)
                .map(|m| json!([m.id, m.date, sheet.map(|c| c.percent(&m.st))]))
                .collect();
            json!({
                "page": page, "total": s.total, "dated": s.dated, "pending": s.pending,
                "overall": s.overall, "stages": s.stage_counts, "elements": elements,
            })
        })
        .collect();
    println!("{}", serde_json::Value::from(rows));
    Ok(())
}

/// Tulis rekap Excel progres dan takeoff, serta isi selnya sebagai JSON untuk dibandingkan.
pub fn report(file: &Path, out: &Path) -> Result<(), String> {
    use crate::report::{progress_sheets, takeoff_sheets};
    std::fs::create_dir_all(out).map_err(text)?;
    let opened = crate::project::Opened::load(file)?;
    for (name, sheets) in [
        ("progres", progress_sheets(&opened.progress)),
        ("takeoff", takeoff_sheets(&opened.takeoff)),
    ] {
        let json = serde_json::to_string(&sheets).map_err(text)?;
        std::fs::write(out.join(format!("{name}.json")), json).map_err(text)?;
        let bytes = crate::xlsx::build(&sheets);
        std::fs::write(out.join(format!("{name}.xlsx")), bytes).map_err(text)?;
    }
    Ok(())
}
