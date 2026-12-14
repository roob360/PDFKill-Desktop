# Bahan Store listing PDFKill

Tangkapan layar: `tangkapan/` (1440×900, dari tes `foto*`; halaman PDF uji kosong, ganti dengan gambar nyata bila ada).
Ikon 300×300: `ikon-300.png` (logo digambar ulang vektor pada 300 px, bukan hasil perbesaran).

## Indonesia

**Judul:** PDFKill

**Deskripsi singkat:** Baca dan kerjakan gambar kerja PDF proyek konstruksi: takeoff, progres, dan markup. Gratis, offline, tanpa akun.

**Deskripsi:**
PDFKill adalah aplikasi Windows untuk membaca dan mengerjakan gambar kerja PDF di proyek konstruksi. Semua berjalan di komputer sendiri; berkas dan data proyek tidak dikirim ke mana pun.

- Takeoff: ukur panjang, luas, dan hitung jumlah langsung di gambar setelah skala diatur. Hasilnya menjadi rekap volume dan RAB, lalu diekspor ke Excel.
- Progres: warnai bagian gambar yang sudah dikerjakan dan lihat ringkasan persentasenya.
- Markup: beri catatan, bentuk, awan revisi, stempel, dan teks di atas gambar.
- Halaman dan dokumen: susun ulang, putar, hapus, ekstrak, dan gabung halaman; sunting teks yang sudah ada.
- OCR: kenali teks di PDF hasil pindai tanpa internet.
- Berkas proyek .pkp: takeoff, progres, dan markup tersimpan dalam satu berkas.

Berkas PDF asli tidak ditimpa tanpa pilihan yang jelas dari pengguna.

**Fitur (maks. 20 butir):** Takeoff panjang, luas, jumlah · Rekap volume dan RAB ke Excel · Progres per elemen · Markup dan awan revisi · Susun, gabung, ekstrak halaman · OCR offline · Tanpa akun, tanpa iklan

## English

**Title:** PDFKill

**Short description:** Read and work on construction drawing PDFs: takeoff, progress tracking, and markup. Free, offline, no account.

**Description:**
PDFKill is a Windows app for reading and working on construction drawing PDFs. Everything runs on your own computer; your files and project data are never sent anywhere.

- Takeoff: measure length and area and count items directly on the drawing once the scale is set. Results become a quantity and cost summary, exportable to Excel.
- Progress: colour in the completed parts of a drawing and see the percentage summary.
- Markup: add notes, shapes, revision clouds, stamps, and text over the drawing.
- Pages and documents: reorder, rotate, delete, extract, and merge pages; edit existing text.
- OCR: recognise text in scanned PDFs, offline.
- .pkp project files: takeoff, progress, and markup saved in a single file.

Your original PDF is never overwritten without an explicit choice.

## Notes for certification (isi dalam bahasa Inggris)

PDFKill is a Win32 desktop app (Rust) packaged as MSIX with the runFullTrust capability, needed to open and save PDF/.pkp files chosen by the user anywhere on disk and to run local OCR. The app is fully offline in this package: no sign-in, no account, no network calls, no telemetry. The in-app updater is disabled when running as a Store package; updates come through the Store. It registers .pdf and .pkp file associations as "Open with" options only and does not set itself as default. No test account is needed: open any PDF to try it.

## Privasi

Tautan kebijakan privasi: bagian "Privasi" di README repo (https://github.com/roob360/PDFKill-Desktop#privasi). Kalau repo privat, buat halaman Pages.
