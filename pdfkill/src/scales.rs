//! Deteksi skala otomatis: baca "SKALA 1:100" dari teks gambar di semua halaman. Port dari
//! `chooseScale` di `PDFKill/src/pdf/text.js`. Salah skala = salah semua kuantitas, jadi pilihan
//! berhati-hati: yang ambigu dilewati, dan hasil ditinjau pemilik sebelum diterapkan.

use regex::Regex;

use crate::background::Task;
use crate::sheets::{self, Line};
use crate::zones::{Kind, Row};

#[derive(Debug, PartialEq)]
pub enum Choice {
    Ok(u32),
    Ambiguous(Vec<u32>),
    None,
}

struct Candidate {
    ratio: u32,
    labeled: bool,
    x: f64,
    y: f64,
}

fn candidates(lines: &[Line]) -> Vec<Candidate> {
    let labeled = Regex::new(r"(?i)(?:SKALA|SCALE|SKL|SC)(?:\s*/\s*(?:SKALA|SCALE|SC))?\s*\.?\s*[:=/]?\s*(?:1\s*[:/]\s*|=\s*)(\d{1,5})\b").expect("pola tetap");
    let bare = Regex::new(r"1\s*:\s*(\d{2,4})").expect("pola tetap");
    let label_only = Regex::new(r"(?i)^(?:SKALA|SCALE|SKL|SC)\s*\.?\s*[:=]?$").expect("pola tetap");
    let value_only = Regex::new(r"^1\s*[:/]\s*(\d{1,5})(?:[^\d]|$)").expect("pola tetap");
    let mut out = Vec::new();
    let mut paired_at = std::collections::HashSet::new();
    // Label berdiri sendiri: nilai terdekat sebaris di kanannya atau tepat di bawahnya.
    for l in lines.iter().filter(|l| label_only.is_match(l.text.trim())) {
        let reach = |o: &Line| -> Option<f64> {
            let dy = o.y + o.h / 2.0 - (l.y + l.h / 2.0);
            if dy.abs() < l.h * 0.7 && o.x >= l.x + l.w - 1.0 && o.x - (l.x + l.w) <= l.h * 25.0 {
                return Some((o.x - (l.x + l.w)) / l.h);
            }
            let gap = o.y - (l.y + l.h);
            let overlap = (l.x + l.w + l.h * 2.0).min(o.x + o.w) - (l.x - l.h * 2.0).max(o.x);
            (gap > -l.h * 0.3 && gap <= l.h * 3.0 && overlap > 0.0).then(|| 30.0 + gap / l.h)
        };
        let best = lines
            .iter()
            .filter(|o| !std::ptr::eq(*o, l))
            .filter_map(|o| {
                let ratio: u32 = value_only.captures(o.text.trim())?[1].parse().ok()?;
                Some((reach(o)?, ratio, o))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, ratio, o)) = best
            && (1..=5000).contains(&ratio)
        {
            paired_at.insert((o.x.to_bits(), o.y.to_bits()));
            out.push(Candidate {
                ratio,
                labeled: true,
                x: o.x,
                y: o.y,
            });
        }
    }
    for l in lines {
        if paired_at.contains(&(l.x.to_bits(), l.y.to_bits())) {
            continue;
        }
        let mut seen = Vec::new();
        for m in labeled.captures_iter(&l.text) {
            if let Ok(r) = m[1].parse::<u32>()
                && (1..=5000).contains(&r)
            {
                out.push(Candidate {
                    ratio: r,
                    labeled: true,
                    x: l.x,
                    y: l.y,
                });
                seen.push(r);
            }
        }
        for m in bare.captures_iter(&l.text) {
            let whole = m.get(0).unwrap();
            let before = l.text[..whole.start()].chars().next_back();
            let after = l.text[whole.end()..].chars().next();
            if before.is_some_and(|c| c.is_ascii_digit() || ":/.".contains(c))
                || after.is_some_and(|c| c.is_ascii_digit() || c == ':')
            {
                continue;
            }
            if let Ok(r) = m[1].parse::<u32>()
                && (2..=5000).contains(&r)
                && !seen.contains(&r)
            {
                out.push(Candidate {
                    ratio: r,
                    labeled: false,
                    x: l.x,
                    y: l.y,
                });
            }
        }
    }
    out
}

fn unique(list: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut v: Vec<u32> = list.collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Pilih skala halaman: yang berlabel dulu; bila beberapa, yang di title block (kanan bawah).
pub fn choose(lines: &[Line], size: (f64, f64)) -> Choice {
    let all = candidates(lines);
    let in_block = |c: &Candidate| c.x >= size.0 * 0.6 && c.y >= size.1 * 0.65;
    let labeled: Vec<&Candidate> = all.iter().filter(|c| c.labeled).collect();
    if !labeled.is_empty() {
        let every = unique(labeled.iter().map(|c| c.ratio));
        if let [one] = every[..] {
            return Choice::Ok(one);
        }
        if let [one] = unique(labeled.iter().filter(|c| in_block(c)).map(|c| c.ratio))[..] {
            return Choice::Ok(one);
        }
        return Choice::Ambiguous(every);
    }
    let block = unique(all.iter().filter(|c| in_block(c)).map(|c| c.ratio));
    match block[..] {
        [one] => Choice::Ok(one),
        [] => Choice::None,
        _ => Choice::Ambiguous(block),
    }
}

/// Skala tiap halaman dari teks PDF. `step(halaman)` dipanggil sesudah tiap halaman; false = berhenti
/// (halaman sisanya dianggap tanpa skala).
pub fn scan(
    pdf: &std::sync::Arc<Vec<u8>>,
    count: usize,
    mut step: impl FnMut(usize) -> bool,
) -> Result<Vec<Choice>, String> {
    let doc = hayro::hayro_syntax::Pdf::new(pdf.clone()).map_err(|e| format!("{e:?}"))?;
    let pages = doc.pages();
    let cache = hayro::hayro_interpret::InterpreterCache::new();
    let settings = hayro::hayro_interpret::InterpreterSettings::default();
    let mut out = Vec::with_capacity(count);
    for page in 0..count {
        let choice = pages.get(page).map_or(Choice::None, |sheet| {
            let (w, h) = sheet.render_dimensions();
            let content = crate::extract::page_content(sheet, &cache, &settings);
            choose(&sheets::lines(&content.chars), (f64::from(w), f64::from(h)))
        });
        out.push(choice);
        if !step(page) {
            out.resize_with(count, || Choice::None);
            break;
        }
    }
    Ok(out)
}

impl crate::viewer::Viewer {
    /// Baca skala semua halaman di utas lain; hasil ditinjau di dialog yang sama dengan Baca area.
    pub(crate) fn detect_scales(&mut self, ctx: &eframe::egui::Context) {
        let Some(project) = &self.project else {
            return;
        };
        let (pdf, slot, ctx) = (project.pdf.clone(), self.zone_slot.clone(), ctx.clone());
        let count = self.sizes.len();
        self.start_task(move || {
            Task::spawn("Membaca skala di semua halaman", count, ctx, move |progress| {
                let choices = scan(&pdf, count, |page| {
                    progress.step();
                    !progress.cancelled() || page == 0
                })?;
                let (mut rows, mut ambiguous) = (Vec::new(), 0);
                for (page, choice) in choices.into_iter().enumerate() {
                    let value = match choice {
                        Choice::Ok(r) => Some(r.to_string()),
                        Choice::Ambiguous(_) => {
                            ambiguous += 1;
                            None
                        }
                        Choice::None => None,
                    };
                    rows.push(Row { page, value });
                }
                let found = rows.iter().filter(|r| r.value.is_some()).count();
                if found == 0 {
                    return Err(if ambiguous > 0 {
                        format!("Tidak ada yang pasti: {ambiguous} halaman punya lebih dari satu skala. Atur manual.")
                    } else {
                        "Tidak ada teks skala ditemukan. Atur manual (halaman pindai belum terbaca tanpa OCR).".into()
                    });
                }
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some((Kind::Scale, rows));
                }
                Ok(format!("{found} halaman punya skala; tinjau lalu terapkan"))
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f64, y: f64) -> Line {
        Line {
            text: text.into(),
            x,
            y,
            w: text.len() as f64 * 5.0,
            h: 10.0,
        }
    }
    const SIZE: (f64, f64) = (841.0, 594.0);

    #[test]
    fn labeled_scale_wins_and_bare_needs_the_title_block() {
        assert_eq!(
            choose(&[line("SKALA 1:100", 700.0, 500.0)], SIZE),
            Choice::Ok(100)
        );
        assert_eq!(choose(&[line("1:50", 700.0, 500.0)], SIZE), Choice::Ok(50));
        assert_eq!(choose(&[line("1:50", 100.0, 100.0)], SIZE), Choice::None);
        assert_eq!(
            choose(
                &[
                    line("SKALA 1:100", 100.0, 100.0),
                    line("SKALA 1:50", 120.0, 300.0)
                ],
                SIZE
            ),
            Choice::Ambiguous(vec![50, 100])
        );
        // Dua skala berlabel, hanya satu di title block.
        assert_eq!(
            choose(
                &[
                    line("SKALA 1:100", 700.0, 500.0),
                    line("SKALA 1:20", 100.0, 100.0)
                ],
                SIZE
            ),
            Choice::Ok(100)
        );
    }

    #[test]
    fn label_and_value_in_separate_cells_pair_up() {
        let lines = [
            line("SKALA", 700.0, 500.0),
            line("1:200", 740.0, 500.0),
            line("11:30", 100.0, 100.0),
        ];
        assert_eq!(choose(&lines, SIZE), Choice::Ok(200));
    }
}
