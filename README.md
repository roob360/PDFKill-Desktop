# PDFKill-Rust

PDFKill versi **Rust murni** (tanpa Tauri, tanpa Electron, tanpa WebView). Status: **Tahap 1 dan 2 (uji teknis) dikerjakan; belum dinilai.** Target: lebih baik dari aplikasi lama. Prototipe di `pdfkill/`, angka di [hasil-uji.md](hasil-uji.md).

## Mulai dari sini

1. [CATATAN-SESI.md](CATATAN-SESI.md): apa yang sudah dilakukan dan diputuskan.
2. [RENCANA.md](RENCANA.md): langkah selanjutnya dan syarat lanjut atau berhenti.
3. [desain/README.md](desain/README.md): spesifikasi desain (ukuran, komponen, perilaku).

## Isi

| Berkas | Isi |
|---|---|
| `desain/PDFKill-Rust-UI.figcraft` | salinan file desain per 27-11-2026 |
| `desain/tokens.rs` | warna, jarak, radius, ukuran huruf |
| `desain/icons/` | 116 ikon SVG |
| `desain/cursors/` | 10 kursor SVG |
| `pdfkill/` | prototipe `egui` + `hayro` |
| `alat-uji/` | skrip ukur dan banding render |
| `uji/` | PDF uji, tidak di-commit |

File desain yang diedit: `C:\Users\robig\Documents\FigCraft\PDFKill-Rust-UI.figcraft`. Folder `desain/` di sini adalah salinan; bila beda, yang di `Documents\FigCraft` lebih baru.

Buka desain secara live: jalankan `C:\Users\robig\Documents\FigCraft\FigCraft-Live.bat`, lalu buka file tersebut.

Aplikasi lama ada di `..\PDFKill` dan **tidak diubah** oleh pekerjaan ini.

## Untuk melanjutkan di sesi baru

Cukup tulis, misalnya:

> Baca `Documents\Build\Aplikasi-Desktop\PDFKill-Rust\README.md` lalu lanjutkan sesuai catatan sesi terakhir.
