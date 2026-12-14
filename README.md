# PDFKill

Aplikasi desktop Windows untuk membaca dan mengerjakan gambar kerja PDF di proyek konstruksi. Gratis, berjalan lokal, dan tidak butuh akun.

Ditulis dengan Rust (`egui` untuk tampilan, `hayro` untuk menggambar PDF, `lopdf` untuk membaca dan menulis isinya). Tanpa Tauri, Electron, atau WebView.

## Yang bisa dikerjakan

- **Takeoff.** Ukur panjang, luas, dan hitung jumlah langsung di gambar, setelah skala diatur. Hasilnya bisa dijadikan rekap volume dan RAB, lalu diekspor ke Excel.
- **Progres.** Warnai bagian gambar yang sudah dikerjakan, lalu lihat ringkasan persentasenya.
- **Markup.** Beri catatan, bentuk, dan teks di atas gambar.
- **Halaman dan dokumen.** Susun ulang, putar, hapus, ekstrak, dan gabung halaman. Teks yang sudah ada bisa disunting.
- **OCR.** Mengenali teks di PDF hasil pindai, dijalankan di komputer sendiri.
- **Berkas proyek `.pkp`.** Takeoff, progres, dan markup tersimpan dalam satu berkas yang bisa dibuka lagi.

Berkas PDF asli tidak ditimpa tanpa pilihan yang jelas dari pengguna.

## Unduh

Cara utama: pasang dari [**Microsoft Store**](https://apps.microsoft.com/detail/9NPT9L93R4K7) (gratis). Paket ditandatangani Microsoft dan pembaruan berjalan otomatis lewat Store. Situs: https://roob360.github.io/pdfkill-releases/

Pemasang `.exe` tetap ada di [pdfkill-releases](https://github.com/roob360/pdfkill-releases/releases), tetapi belum ditandatangani secara digital. Di Windows 11 dengan Smart App Control aktif, berkas itu bisa diblokir. Pakai versi Store bila terkena.

## Privasi

PDFKill berjalan di komputer sendiri. Berkas PDF dan data proyek tidak dikirim ke mana pun. Pada versi pemasang `.exe`, satu-satunya koneksi keluar adalah pemeriksaan pembaruan ke GitHub (`pdfkill-releases`), dan itu tidak membawa data pengguna.

## Membangun dari kode sumber

Butuh Rust (edisi 2024) di Windows.

```powershell
cd pdfkill
cargo build -j 4 --release   # hasil: target\release\pdfkill.exe
cargo test -j 4
```

Pemasang dibuat dari `pemasang/pdfkill.nsi` dengan NSIS. Model OCR tidak disertakan di repo ini.

## Kendali dari CLI dan MCP

Jendela yang sedang terbuka bisa diperintah dari luar. Bawaannya mati.

```powershell
pdfkill.exe --kendali 0 "C:\path\salinan.pkp"   # buka jendela yang menerima perintah
pdfkill.exe --perintah daftar                   # daftar perintah
pdfkill.exe --perintah progress.summary
pdfkill.exe --perintah view.page page=2
```

Untuk Claude Code: `claude mcp add pdfkill -- <path lengkap>\pdfkill.exe --mcp`

Hanya `127.0.0.1` yang diterima, dan setiap permintaan memakai token acak yang ditulis ke `%LOCALAPPDATA%\PDFKill-Rust\kendali.json`. Program lain di akun Windows yang sama bisa membaca berkas itu, jadi nyalakan hanya saat perlu. Selama aktif, bar judul menulis "Kendali luar". Data yang diminta lewat MCP, seperti nama item dan penanda, ikut terkirim ke model yang memakainya.

## Struktur

| Folder | Isi |
|---|---|
| `pdfkill/` | kode aplikasi |
| `desain/` | ikon, ikon berkas, dan token tampilan yang dipakai saat build |
| `pemasang/` | skrip pemasang NSIS |

## Lisensi

[MIT](LICENSE)
