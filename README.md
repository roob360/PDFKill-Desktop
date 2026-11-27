# PDFKill-Rust

PDFKill versi **Rust murni** (tanpa Tauri, tanpa Electron, tanpa WebView). Status: **Tahap 1 dan 2 (uji teknis) dikerjakan; belum dinilai.** Target: lebih baik dari aplikasi lama. Prototipe di `pdfkill/`, angka di [hasil-uji.md](hasil-uji.md).

## Mulai dari sini

1. [CATATAN-SESI.md](CATATAN-SESI.md): apa yang sudah dilakukan dan diputuskan.
2. [RENCANA.md](RENCANA.md): langkah selanjutnya dan syarat lanjut atau berhenti.
3. [desain/README.md](desain/README.md): spesifikasi desain (ukuran, komponen, perilaku).
4. [ROADMAP.md](ROADMAP.md): urutan pengerjaan fitur dan UI/UX.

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

## Kendali dari CLI dan MCP

Jendela yang sedang terbuka bisa disuruh dari luar. Bawaannya mati.

```powershell
.\pdfkill\target\release\pdfkill.exe --kendali 0 "C:\path\salinan.pkp"   # buka jendela yang menerima perintah
.\pdfkill\target\release\pdfkill.exe --perintah daftar | Out-Host          # daftar perintah
.\pdfkill\target\release\pdfkill.exe --perintah progress.summary | Out-Host
.\pdfkill\target\release\pdfkill.exe --perintah view.page page=2 | Out-Host
```

MCP (untuk Claude Code): `claude mcp add pdfkill -- <path lengkap>\pdfkill.exe --mcp`

Keamanan: hanya `127.0.0.1`; setiap permintaan wajib memakai token acak yang ditulis ke
`%LOCALAPPDATA%\PDFKill-Rust\kendali.json`. Program lain di akun Windows yang sama bisa membaca berkas
itu, jadi nyalakan hanya saat diperlukan. Selama aktif, bar judul menulis "Kendali luar". Data yang diminta
lewat MCP (nama item, penanda) ikut terkirim ke model yang memakainya.
