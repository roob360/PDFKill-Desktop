//! Perintah bernama untuk menyuruh aplikasi yang sedang terbuka dari CLI atau MCP.
//! Perubahan data memakai fungsi model yang sama dengan tombol, jadi satu urungkan.
//!
//! Halaman dihitung mulai 1. Koordinat dalam satuan PDF, asal kiri atas halaman.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::pages::{PageForm, PageOp};
use crate::progress::{self, Shape, StageInput, Stamp};
use crate::report::Report;
use crate::report_tools::Output;
use crate::takeoff::{Kind, M_PER_PAPER_PT, Point};
use crate::viewer::{Mode, PanelTab, Viewer};

pub struct Command {
    pub id: &'static str,
    pub help: &'static str,
    /// (nama, tipe JSON Schema, wajib, keterangan)
    pub params: &'static [(&'static str, &'static str, bool, &'static str)],
}

const PAGE: (&str, &str, bool, &str) = ("page", "integer", true, "Nomor halaman, mulai 1");
const IDS: (&str, &str, bool, &str) = ("ids", "array", true, "Daftar id penanda");
const POINTS: (&str, &str, bool, &str) = ("points", "array", true, "Daftar [x, y] satuan PDF");

pub const COMMANDS: &[Command] = &[
    Command {
        id: "app.state",
        help: "Keadaan aplikasi: berkas, halaman, mode, perubahan belum disimpan",
        params: &[],
    },
    Command {
        id: "file.open",
        help: "Buka PDF atau proyek .pkp; ditolak bila ada perubahan belum disimpan",
        params: &[("path", "string", true, "Path lengkap berkas")],
    },
    Command {
        id: "tab.open",
        help: "Buka PDF atau proyek .pkp di tab baru dan pindah ke tab itu",
        params: &[("path", "string", true, "Path lengkap berkas")],
    },
    Command {
        id: "tab.close",
        help: "Tutup dokumen di tab aktif; tab ikut hilang bila ada tab lain. Bertanya dulu bila ada perubahan belum disimpan",
        params: &[],
    },
    Command {
        id: "file.save",
        help: "Simpan proyek .pkp",
        params: &[
            (
                "path",
                "string",
                false,
                "Kosong = berkas proyek yang sedang dibuka",
            ),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas lain yang sudah ada",
            ),
        ],
    },
    Command {
        id: "report.excel",
        help: "Ekspor rekap takeoff atau progres ke .xlsx",
        params: &[
            ("kind", "string", true, "takeoff atau progress"),
            ("path", "string", true, "Path lengkap berkas .xlsx"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "report.pdf",
        help: "Salinan PDF dengan penanda progres bertanggal",
        params: &[
            ("path", "string", true, "Path lengkap berkas .pdf baru"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "page.edit",
        help: "Buat berkas baru dari operasi halaman; path .pkp membawa takeoff dan progres",
        params: &[
            (
                "op",
                "string",
                true,
                "rotate, delete, extract, duplicate, reorder, blank, insert, mirror_x, mirror_y, crop, number, header, watermark, replace",
            ),
            (
                "pages",
                "string",
                true,
                "Nomor halaman; urutan baru (reorder); posisi (insert)",
            ),
            ("path", "string", true, "Berkas hasil .pdf atau .pkp"),
            ("files", "array", false, "Untuk insert: PDF yang disisipkan"),
            (
                "margins",
                "string",
                false,
                "Untuk crop: kiri, atas, kanan, bawah (mm)",
            ),
            (
                "text",
                "string",
                false,
                "Header, pola nomor ({n}, {N}), atau watermark",
            ),
            ("footer", "string", false, "Untuk header: tulisan bawah"),
            (
                "degrees",
                "integer",
                false,
                "Untuk rotate: 90 (bawaan), -90, atau 180",
            ),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "doc.flatten",
        help: "Ratakan anotasi dan isian formulir ke isi halaman; tulis PDF baru",
        params: &[
            ("path", "string", true, "Berkas .pdf hasil"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "doc.images",
        help: "Simpan setiap halaman sebagai gambar PNG atau JPG di sebuah folder; berkas yang sudah ada tidak ditimpa",
        params: &[
            ("folder", "string", true, "Folder tujuan, harus sudah ada"),
            ("format", "string", false, "png (bawaan) atau jpg"),
            ("dpi", "integer", false, "36 sampai 1200, bawaan 150"),
            (
                "marks",
                "boolean",
                false,
                "Sertakan takeoff, progres bertanggal, markup, dan titik uji",
            ),
        ],
    },
    Command {
        id: "page.merge",
        help: "Buat PDF baru: dokumen terbuka digabung dengan berkas lain",
        params: &[
            (
                "files",
                "array",
                true,
                "Path PDF yang ditambahkan, berurutan",
            ),
            ("path", "string", true, "Berkas .pdf hasil"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "view.page",
        help: "Tampilkan halaman",
        params: &[PAGE],
    },
    Command {
        id: "edit.undo",
        help: "Urungkan satu langkah (Takeoff atau Progres)",
        params: &[],
    },
    Command {
        id: "edit.redo",
        help: "Ulangi satu langkah",
        params: &[],
    },
    Command {
        id: "takeoff.summary",
        help: "Skala per halaman dan total tiap item takeoff",
        params: &[],
    },
    Command {
        id: "takeoff.set_scale",
        help: "Atur skala cetak 1:n",
        params: &[PAGE, ("ratio", "number", true, "n pada 1:n, mis. 100")],
    },
    Command {
        id: "takeoff.add",
        help: "Tambah ukuran ke item aktif jenis itu (dibuat bila belum ada)",
        params: &[
            PAGE,
            (
                "kind",
                "string",
                true,
                "count, linear, area, segment, circle, atau arc",
            ),
            POINTS,
            ("deduct", "boolean", false, "Ukuran pengurang"),
        ],
    },
    Command {
        id: "takeoff.add_group",
        help: "Buat kelompok item takeoff",
        params: &[("name", "string", false, "Nama kelompok")],
    },
    Command {
        id: "takeoff.set_item",
        help: "Ubah kelompok, lokasi, sembunyi, atau kunci satu item",
        params: &[
            ("id", "integer", true, "Id item"),
            ("group", "integer", false, "Id kelompok; 0 = tanpa kelompok"),
            (
                "location",
                "string",
                false,
                "Lokasi atau fase; kosong = hapus",
            ),
            ("hidden", "boolean", false, "Sembunyikan di gambar"),
            ("locked", "boolean", false, "Kunci ukuran"),
            ("price", "number", false, "Harga satuan (Rp) untuk RAB"),
        ],
    },
    Command {
        id: "takeoff.copy_pages",
        help: "Salin semua ukuran satu halaman ke halaman lain",
        params: &[PAGE, ("to", "string", true, "Halaman tujuan, mis. 2-4,7")],
    },
    Command {
        id: "takeoff.measures",
        help: "Daftar ukuran satu per satu beserta id",
        params: &[("page", "integer", false, "Hanya halaman ini")],
    },
    Command {
        id: "takeoff.set_measure",
        help: "Ubah tinggi, kedalaman, lokasi, atau tag satu ukuran",
        params: &[
            ("id", "integer", true, "Id ukuran"),
            ("height", "number", false, "Meter; 0 = ikut item"),
            ("depth", "number", false, "Meter; 0 = ikut item"),
            ("location", "string", false, "Kosong = hapus"),
            ("tag", "string", false, "Kosong = hapus"),
        ],
    },
    Command {
        id: "app.check_update",
        help: "Periksa versi baru di server pembaruan (hanya memeriksa, tidak mengunduh atau memasang)",
        params: &[],
    },
    Command {
        id: "ocr.rewrite_line",
        help: "Ganti tulisan satu baris pindaian: kotaknya ditutup warna kertas, teks baru warna tinta",
        params: &[
            PAGE,
            (
                "box",
                "array",
                true,
                "[x0, y0, x1, y1] satuan PDF menurut tampilan, asal kiri atas",
            ),
            ("text", "string", true, "Teks baru (huruf Latin)"),
        ],
    },
    Command {
        id: "takeoff.insert_point",
        help: "Sisipkan satu titik pada ukuran Garis atau Luas",
        params: &[
            ("id", "integer", true, "Id ukuran"),
            (
                "index",
                "integer",
                true,
                "Urutan titik baru, mulai 0 (jumlah titik = di akhir)",
            ),
            ("point", "array", true, "[x, y] satuan PDF"),
        ],
    },
    Command {
        id: "takeoff.remove_point",
        help: "Hapus satu titik pada ukuran Garis atau Luas (Garis min. 2, Luas min. 3)",
        params: &[
            ("id", "integer", true, "Id ukuran"),
            ("index", "integer", true, "Urutan titik, mulai 0"),
        ],
    },
    Command {
        id: "takeoff.add_region",
        help: "Tambah kotak berskala sendiri",
        params: &[
            PAGE,
            POINTS,
            ("ratio", "number", true, "n pada 1:n"),
            ("name", "string", false, "Nama region"),
        ],
    },
    Command {
        id: "report.takeoff",
        help: "RAB (.xlsx), laporan PDF, PDF bermarkup, atau anotasi ukuran",
        params: &[
            (
                "kind",
                "string",
                true,
                "rab, report, markup, atau annotations",
            ),
            ("path", "string", true, "Path lengkap berkas hasil"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "report.csv",
        help: "Ekspor rekap takeoff ke .csv",
        params: &[
            ("path", "string", true, "Path lengkap berkas .csv"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "coords.add",
        help: "Tambah titik acuan koordinat di satu halaman",
        params: &[
            PAGE,
            ("points", "array", true, "Satu [x, y] satuan PDF"),
            ("n", "number", true, "Northing (m)"),
            ("e", "number", true, "Easting (m)"),
            ("z", "number", false, "Elevasi (m)"),
        ],
    },
    Command {
        id: "coords.csv",
        help: "Ekspor titik Hitung berkoordinat ke .csv",
        params: &[
            ("path", "string", true, "Path lengkap berkas .csv"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "test.list",
        help: "Daftar titik mapping uji",
        params: &[],
    },
    Command {
        id: "test.add",
        help: "Tandai uji: point (1 titik), line (2+), area (3+)",
        params: &[
            PAGE,
            ("form", "string", true, "point, line, atau area"),
            POINTS,
            ("kind", "string", false, "Jenis uji"),
            ("field", "string", false, "Bidang"),
        ],
    },
    Command {
        id: "test.set",
        help: "Ubah kode, jenis, bidang, status, atau tanggal satu titik uji",
        params: &[
            ("id", "integer", true, "Id titik uji"),
            ("code", "string", false, "Kode"),
            ("kind", "string", false, "Jenis uji"),
            ("field", "string", false, "Bidang"),
            ("status", "string", false, "Nama status"),
            ("date", "string", false, "YYYY-MM-DD atau hh-bb-tttt"),
        ],
    },
    Command {
        id: "test.remove",
        help: "Hapus satu titik uji",
        params: &[("id", "integer", true, "Id titik uji")],
    },
    Command {
        id: "test.excel",
        help: "Ekspor mapping uji ke .xlsx",
        params: &[
            ("path", "string", true, "Path lengkap berkas .xlsx"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "text.list",
        help: "Daftar potongan teks asli satu halaman beserta id, kotak, fon, dan ukurannya",
        params: &[PAGE],
    },
    Command {
        id: "text.replace",
        help: "Ganti isi satu potongan teks asli dengan fon yang sama; bisa diurungkan",
        params: &[
            PAGE,
            ("id", "integer", true, "Id dari text.list"),
            ("text", "string", true, "Isi baru"),
            ("size", "number", false, "Ukuran huruf dalam poin"),
            (
                "paragraph",
                "boolean",
                false,
                "Ganti seluruh paragraf yang memuat potongan ini, dibungkus ulang",
            ),
            ("bold", "boolean", false, "Tebal semu"),
            ("italic", "boolean", false, "Miring semu"),
            (
                "font",
                "string",
                false,
                "Font sistem: Arial, Times New Roman, Calibri, Courier New, Segoe UI, Verdana, Tahoma",
            ),
            ("color", "string", false, "Warna #RRGGBB"),
        ],
    },
    Command {
        id: "text.find_replace",
        help: "Ganti satu istilah di seluruh dokumen dengan fon yang sama; bisa diurungkan",
        params: &[
            (
                "find",
                "string",
                true,
                "Kata yang dicari (huruf besar kecil dibedakan)",
            ),
            ("replace", "string", true, "Penggantinya; kosong menghapus"),
        ],
    },
    Command {
        id: "text.delete",
        help: "Hapus satu potongan teks asli; bisa diurungkan",
        params: &[PAGE, ("id", "integer", true, "Id dari text.list")],
    },
    Command {
        id: "markup.list",
        help: "Daftar markup",
        params: &[],
    },
    Command {
        id: "markup.add",
        help: "Tambah markup: pen (2+ titik), cloud, rect, oval, line, arrow, check, cross (2 titik), stamp, atau note (1 titik)",
        params: &[
            PAGE,
            (
                "kind",
                "string",
                true,
                "pen, cloud, rect, oval, line, arrow, check, cross, stamp, atau note",
            ),
            POINTS,
            ("text", "string", false, "Tulisan stempel atau isi catatan"),
            ("color", "string", false, "#rrggbb"),
            (
                "fill",
                "string",
                false,
                "Isian rect dan oval: none (bawaan), soft, atau solid",
            ),
        ],
    },
    Command {
        id: "markup.update",
        help: "Ubah warna, tebal, isian, atau ukuran markup yang sudah ada; bisa diurungkan",
        params: &[
            ("id", "integer", true, "Id dari markup.list"),
            ("color", "string", false, "#rrggbb"),
            (
                "width",
                "number",
                false,
                "Tebal garis dalam poin, 0.5 sampai 40",
            ),
            (
                "fill",
                "string",
                false,
                "none, soft, atau solid (kotak dan oval)",
            ),
            (
                "points",
                "array",
                false,
                "Dua titik [[x,y],[x,y]]: sudut berseberangan, atau ujung garis dan panah",
            ),
        ],
    },
    Command {
        id: "markup.clear",
        help: "Hapus semua markup, atau hanya satu halaman, sebagai satu langkah urungkan",
        params: &[("page", "integer", false, "Hanya halaman ini")],
    },
    Command {
        id: "markup.flatten",
        help: "Tulis PDF baru dengan markup tampil menyatu ke isi halaman",
        params: &[
            ("path", "string", true, "Path lengkap berkas .pdf"),
            (
                "overwrite",
                "boolean",
                false,
                "Izinkan menimpa berkas yang sudah ada",
            ),
        ],
    },
    Command {
        id: "markup.remove",
        help: "Hapus satu markup",
        params: &[("id", "integer", true, "Id markup")],
    },
    Command {
        id: "progress.summary",
        help: "Persen selesai dan jumlah per tahap tiap halaman",
        params: &[],
    },
    Command {
        id: "progress.list",
        help: "Daftar penanda progres",
        params: &[("page", "integer", false, "Hanya halaman ini")],
    },
    Command {
        id: "progress.set_sheet",
        help: "Atur nama pekerjaan dan tahap satu halaman; tanpa work = hapus pengaturan",
        params: &[
            PAGE,
            ("work", "string", false, "Nama pekerjaan"),
            ("stages", "array", false, "Nama tahap berurutan"),
            (
                "weights",
                "array",
                false,
                "Bobot relatif tiap tahap (sebanyak stages); kosong = rata",
            ),
        ],
    },
    Command {
        id: "progress.add",
        help: "Tambah penanda: point (1 titik), line (2+), poly (3+)",
        params: &[
            PAGE,
            ("shape", "string", true, "point, line, atau poly"),
            POINTS,
            ("stage", "string", false, "Id tahap, bersama date"),
            ("date", "string", false, "YYYY-MM-DD atau hh-bb-tttt"),
        ],
    },
    Command {
        id: "progress.set_date",
        help: "Beri tanggal (tanpa date = hapus) pada penanda di satu halaman",
        params: &[
            IDS,
            ("date", "string", false, "YYYY-MM-DD atau hh-bb-tttt"),
            (
                "stage",
                "string",
                false,
                "Id tahap; wajib untuk memberi tanggal di lembar bertahap",
            ),
        ],
    },
    Command {
        id: "progress.rename",
        help: "Ganti nama penanda; nama kosong = otomatis. Banyak id diberi nomor berurutan",
        params: &[
            IDS,
            (
                "name",
                "string",
                true,
                "Nama, atau awalan bila lebih dari satu",
            ),
            ("start", "integer", false, "Nomor pertama (bawaan 1)"),
        ],
    },
    Command {
        id: "progress.move_point",
        help: "Pindahkan satu titik penanda",
        params: &[
            ("id", "integer", true, "Id penanda"),
            ("index", "integer", true, "Urutan titik, mulai 0"),
            ("point", "array", true, "[x, y] satuan PDF"),
        ],
    },
    Command {
        id: "progress.from_count",
        help: "Buat elemen titik dari titik Hitung Takeoff di satu halaman",
        params: &[PAGE],
    },
    Command {
        id: "doc.image",
        help: "Pindah atau ubah ukuran gambar di halaman (to), atau hapus (tanpa to). Bisa diurungkan",
        params: &[
            PAGE,
            (
                "rect",
                "array",
                true,
                "Kotak gambar sekarang [x0, y0, x1, y1]",
            ),
            ("to", "array", false, "Kotak baru; kosong = hapus"),
        ],
    },
    Command {
        id: "progress.copy",
        help: "Salin elemen ke halaman lain tanpa tanggal",
        params: &[
            IDS,
            ("pages", "string", true, "Halaman tujuan, mis. 2-4, 7"),
        ],
    },
    Command {
        id: "progress.insert_point",
        help: "Sisipkan satu titik pada penanda garis atau area",
        params: &[
            ("id", "integer", true, "Id penanda"),
            (
                "index",
                "integer",
                true,
                "Urutan titik baru, mulai 0 (jumlah titik = di akhir)",
            ),
            ("point", "array", true, "[x, y] satuan PDF"),
        ],
    },
    Command {
        id: "progress.remove_point",
        help: "Hapus satu titik pada penanda garis atau area (garis min. 2, area min. 3)",
        params: &[
            ("id", "integer", true, "Id penanda"),
            ("index", "integer", true, "Urutan titik, mulai 0"),
        ],
    },
    Command {
        id: "progress.group",
        help: "Kelompokkan penanda satu lembar agar terpilih bersama",
        params: &[IDS],
    },
    Command {
        id: "progress.ungroup",
        help: "Bongkar kelompok yang memuat salah satu penanda itu",
        params: &[IDS],
    },
    Command {
        id: "progress.cut",
        help: "Potong penanda garis di titik terdekat menjadi dua elemen bertahap sama",
        params: &[
            ("id", "integer", true, "Id penanda garis"),
            ("point", "array", true, "[x, y] satuan PDF"),
        ],
    },
    Command {
        id: "progress.join",
        help: "Gabung garis yang ujungnya bertemu dan tahapnya sama menjadi satu elemen",
        params: &[IDS],
    },
    Command {
        id: "progress.split",
        help: "Pecah penanda garis menjadi dua sisi sejajar",
        params: &[IDS, ("distance", "number", true, "Jarak antar sisi, meter")],
    },
    Command {
        id: "ocr.page",
        help: "Baca teks satu halaman dengan OCR (model PP-OCR, offline); kotak dalam satuan PDF",
        params: &[
            PAGE,
            (
                "max_side",
                "integer",
                false,
                "Sisi terpanjang gambar yang dibaca, piksel (bawaan 1600)",
            ),
        ],
    },
    Command {
        id: "ocr.tags",
        help: "Baca tag elemen (K1, KT1-1A, ...) pada satu halaman dengan OCR lalu kaitkan ke pengukuran terdekat; hanya membaca, tidak mengubah data",
        params: &[
            PAGE,
            (
                "pattern",
                "string",
                false,
                "Ekspresi reguler tag; kosong = pola bawaan",
            ),
            (
                "max_dist",
                "number",
                false,
                "Jarak terjauh tag ke pengukuran, satuan PDF (bawaan 60)",
            ),
        ],
    },
    Command {
        id: "grid.detect",
        help: "Deteksi grid struktur satu halaman: as berlabel, skala dari angka dimensi, titik acuan lokal. Pindaian dibaca lewat OCR (lambat). Usulan; tidak mengubah data",
        params: &[PAGE],
    },
    Command {
        id: "print.list",
        help: "Daftar printer terpasang dan printer bawaan",
        params: &[],
    },
    Command {
        id: "print.send",
        help: "Cetak dokumen ke printer (atau ke berkas bila output diisi, untuk printer Print to PDF). Menunggu sampai selesai",
        params: &[
            ("printer", "string", false, "Nama printer; kosong = bawaan"),
            ("pages", "string", false, "Mis. 1-3, 5; kosong = semua"),
            (
                "paper",
                "string",
                false,
                "default, a4, a3, a2, letter, legal",
            ),
            ("orient", "string", false, "auto, portrait, landscape"),
            ("color", "string", false, "color, gray, bw"),
            ("dpi", "integer", false, "150, 300, atau 600"),
            ("duplex", "string", false, "off, long, short"),
            ("scale", "string", false, "fit, actual, atau persen 10-400"),
            ("margin_mm", "number", false, "Margin tambahan 0-50 mm"),
            (
                "center",
                "boolean",
                false,
                "Tengahkan halaman (bawaan true)",
            ),
            ("per_sheet", "integer", false, "Halaman per lembar: 1, 2, 4"),
            ("copies", "integer", false, "Salinan 1-99"),
            ("collate", "boolean", false, "Susun per set (bawaan true)"),
            (
                "content",
                "array",
                false,
                "Ikut tercetak: markup, takeoff, progress, test, legend, stamp",
            ),
            (
                "output",
                "string",
                false,
                "Path berkas keluaran (printer Print to PDF)",
            ),
        ],
    },
    Command {
        id: "scale.detect",
        help: "Baca skala cetak (SKALA 1:100) dari teks PDF semua halaman. apply=true menyetel skala halaman yang pasti (bisa diurungkan); tanpa itu hanya usulan",
        params: &[("apply", "boolean", false, "Terapkan hasil yang pasti")],
    },
    Command {
        id: "takeoff.split_by_tag",
        help: "Pecah item menjadi satu item per tag (ukuran bertag; yang tanpa tag tetap di item asal). Bisa diurungkan",
        params: &[("item", "integer", true, "Id item")],
    },
    Command {
        id: "takeoff.slope",
        help: "Simpan kemiringan di gambar: dua titik dan elevasinya (m). Hasil: persen, derajat, panjang miring",
        params: &[
            PAGE,
            POINTS,
            ("z", "array", true, "[elevasi titik 1, elevasi titik 2]"),
        ],
    },
    Command {
        id: "earthwork.get",
        help: "Tabel galian dan timbunan (stasiun, jarak, luas penampang) beserta volumenya",
        params: &[],
    },
    Command {
        id: "earthwork.set",
        help: "Ganti tabel galian dan timbunan. rows = [{name, dist, cut, fill}]; volume = rata-rata dua luas × jarak",
        params: &[("rows", "array", true, "Daftar stasiun")],
    },
    Command {
        id: "progress.stage_dates",
        help: "Isi atau hapus tanggal tahap banyak penanda sekaligus (satu langkah urungkan). edits = [{id, stage, date}]; date kosong atau null menghapus",
        params: &[("edits", "array", true, "Daftar {id, stage, date}")],
    },
    Command {
        id: "progress.table",
        help: "Tabel progres halaman: tahap lembar dan, per penanda, tanggal tiap tahap (kosong = belum). Sama dengan dialog Tabel tahap",
        params: &[PAGE],
    },
    Command {
        id: "markup.sign",
        help: "Tempel tanda tangan di halaman dari berkas gambar (PNG atau JPG; putih jadi bening) atau nama di pustaka. at = titik tengah, width = lebar di halaman (bawaan 120)",
        params: &[
            PAGE,
            ("at", "array", true, "[x, y] titik tengah"),
            ("file", "string", false, "Jalur berkas gambar"),
            ("name", "string", false, "Nama di pustaka tanda tangan"),
            ("width", "number", false, "Lebar di halaman"),
        ],
    },
    Command {
        id: "revision.carry",
        help: "Bawa ukuran takeoff dari halaman revisi lama (berkas .pkp) ke halaman ini. shift = [dx, dy], atau pairs = [[lama1, baru1], [lama2, baru2]] untuk geser, skala, dan putar",
        params: &[
            PAGE,
            ("file", "string", true, "Berkas .pkp revisi lama"),
            (
                "from_page",
                "integer",
                true,
                "Halaman di revisi lama (mulai 1)",
            ),
            ("shift", "array", false, "[dx, dy]"),
            ("pairs", "array", false, "Dua pasang titik acuan"),
        ],
    },
    Command {
        id: "sheets.list",
        help: "Daftar lembar: nomor dan judul per halaman yang sudah diberi nama",
        params: &[],
    },
    Command {
        id: "progress.remove",
        help: "Hapus penanda",
        params: &[IDS],
    },
];

/// Perintah yang mengubah data; ditolak selama ada dialog yang menunggu jawaban.
fn changes(id: &str) -> bool {
    !matches!(
        id,
        "app.state"
            | "print.list"
            | "print.send"
            | "takeoff.summary"
            | "takeoff.measures"
            | "markup.list"
            | "sheets.list"
            | "earthwork.get"
            | "test.list"
            | "test.excel"
            | "coords.csv"
            | "progress.summary"
            | "progress.table"
            | "progress.list"
            | "view.page"
            | "report.excel"
            | "report.csv"
            | "report.takeoff"
            | "report.pdf"
            | "ocr.page"
            | "ocr.tags"
            | "grid.detect"
            | "page.edit"
            | "page.merge"
    )
}

struct Params<'a>(&'a Map<String, Value>);

impl Params<'_> {
    fn text(&self, key: &str) -> Option<String> {
        match self.0.get(key)? {
            Value::String(text) => Some(text.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    fn need_text(&self, key: &str) -> Result<String, String> {
        self.text(key)
            .ok_or_else(|| format!("Parameter {key} wajib"))
    }

    fn flag(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    fn list<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<T, String> {
        let value = self
            .0
            .get(key)
            .ok_or_else(|| format!("Parameter {key} wajib"))?;
        serde_json::from_value(value.clone()).map_err(|e| format!("Parameter {key}: {e}"))
    }

    fn points(&self) -> Result<Vec<Point>, String> {
        let points: Vec<Point> = self.list("points")?;
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("Parameter points: angka tidak sah".into());
        }
        Ok(points)
    }

    fn date(&self) -> Result<Option<String>, String> {
        self.text("date")
            .map(|text| {
                progress::parse_date(&text).ok_or_else(|| format!("Tanggal tidak dikenali: {text}"))
            })
            .transpose()
    }
}

impl Viewer {
    /// Deteksi grid dari garis vektor; `None` bila halamannya pindaian.
    pub(crate) fn detect_grid(&self, page: usize) -> Result<Option<crate::grid::Grid>, String> {
        let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
        let pdf =
            hayro::hayro_syntax::Pdf::new(project.pdf.clone()).map_err(|e| format!("{e:?}"))?;
        let pages = pdf.pages();
        let sheet = pages.get(page).ok_or("Halaman tidak ada")?;
        let content = crate::extract::page_content(
            sheet,
            &hayro::hayro_interpret::InterpreterCache::new(),
            &hayro::hayro_interpret::InterpreterSettings::default(),
        );
        if content.segs.is_empty() {
            return Ok(None);
        }
        let segs: Vec<[[f64; 2]; 2]> = content
            .segs
            .iter()
            .map(|[a, b]| [[a.x, a.y], [b.x, b.y]])
            .collect();
        let (w, h) = sheet.render_dimensions();
        let lines = crate::grid::words(&content.chars);
        Ok(Some(crate::grid::detect(
            &segs,
            &lines,
            (f64::from(w), f64::from(h)),
        )))
    }

    /// Indeks halaman (mulai 0) dari parameter `page`.
    fn page_param(&self, params: &Params) -> Result<usize, String> {
        let page = params.0.get("page").and_then(Value::as_u64);
        let count = self.sizes.len();
        match page {
            Some(page) if page >= 1 && page as usize <= count => Ok(page as usize - 1),
            _ => Err(format!("Parameter page harus 1 sampai {count}")),
        }
    }

    pub(crate) fn execute(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        if !COMMANDS.iter().any(|c| c.id == id) {
            return Err(format!("Perintah tidak dikenal: {id}"));
        }
        let empty = Map::new();
        let params = Params(params.as_object().unwrap_or(&empty));
        if changes(id) && (self.dialogs.any_open() || self.recoverable.is_some()) {
            return Err("Aplikasi sedang menunggu jawaban dialog".into());
        }
        if id == "app.state" {
            return Ok(self.state_value());
        }
        if id == "app.check_update" {
            let current = crate::pdfkill_updater::current();
            if crate::pdfkill_updater::managed_by_store() {
                return Err("Versi Microsoft Store diperbarui lewat Store".into());
            }
            return Ok(match crate::pdfkill_updater::check()? {
                Some(info) => {
                    json!({ "current": current, "available": info.version, "notes": info.notes })
                }
                None => json!({ "current": current, "available": null }),
            });
        }
        if id == "tab.open" {
            let path = PathBuf::from(params.need_text("path")?);
            if !path.is_file() {
                return Err(format!("Berkas tidak ada: {}", path.display()));
            }
            self.new_tab_request = Some(path);
            return Ok(json!({ "opening": true }));
        }
        if id == "tab.close" {
            if self.project.is_none() {
                return Err("Tidak ada dokumen untuk ditutup".into());
            }
            self.request_close();
            return Ok(json!({ "closing": true }));
        }
        if id == "file.open" {
            return self.command_open(PathBuf::from(params.need_text("path")?));
        }
        if self.project.is_none() || self.sizes.is_empty() {
            return Err("Belum ada dokumen yang siap".into());
        }
        let count = self.sizes.len();
        match id {
            "ocr.page" => {
                let page = self.page_param(&params)?;
                let side = params.0.get("max_side").and_then(Value::as_u64);
                let side = u32::try_from(side.unwrap_or(1600)).map_err(|e| e.to_string())?;
                let started = std::time::Instant::now();
                let pdf = &self.project.as_ref().ok_or("Belum ada dokumen")?.pdf;
                let side = side.clamp(500, 6000);
                let read = crate::ocr::read_pages(pdf, &[page], side, |_| true)?;
                let lines = read.into_iter().next().map(|(_, l)| l).unwrap_or_default();
                let lines: Vec<Value> = lines
                    .iter()
                    .map(|l| {
                        json!({ "text": l.text, "conf": l.conf, "box": [l.x0, l.y0, l.x1, l.y1] })
                    })
                    .collect();
                Ok(json!({ "page": page + 1, "ms": started.elapsed().as_millis(), "lines": lines }))
            }
            "ocr.tags" => {
                let page = self.page_param(&params)?;
                let re = crate::tags::compile(&params.text("pattern").unwrap_or_default())?;
                let max = params
                    .0
                    .get("max_dist")
                    .and_then(Value::as_f64)
                    .unwrap_or(60.0);
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let read = crate::ocr::read_pages(&project.pdf, &[page], 1600, |_| true)?;
                let lines = read.into_iter().next().map(|(_, l)| l).unwrap_or_default();
                let found = crate::tags::find(&lines, &re);
                let takeoff = &project.takeoff;
                let measures: Vec<_> = takeoff
                    .data
                    .measures
                    .iter()
                    .filter(|m| m.page == page && !m.deduct)
                    .collect();
                let shapes: Vec<_> = measures
                    .iter()
                    .map(|m| crate::tags::Shape {
                        id: m.id,
                        pts: &m.pts,
                        closed: takeoff
                            .item(m.item_id)
                            .is_some_and(|i| i.kind == Kind::Area),
                    })
                    .collect();
                let (assigned, unused) = crate::tags::assign(&shapes, &found, max);
                let unmatched: Vec<u64> = measures
                    .iter()
                    .map(|m| m.id)
                    .filter(|id| !assigned.iter().any(|a| a.id == *id))
                    .collect();
                Ok(json!({
                    "page": page + 1,
                    "tags": found.iter().map(|t| json!({ "text": t.text, "at": [t.cx, t.cy] })).collect::<Vec<_>>(),
                    "assigned": assigned.iter().map(|a| json!({ "measure": a.id, "tag": a.tag, "distance": a.distance })).collect::<Vec<_>>(),
                    "counts": crate::tags::count(&assigned).into_iter().map(|(tag, n)| json!({ "tag": tag, "count": n })).collect::<Vec<_>>(),
                    "unmatched_measures": unmatched,
                    "unused_tags": unused,
                }))
            }
            "print.list" => {
                let (printers, default) = crate::print::printers();
                Ok(json!({ "printers": printers, "default": default }))
            }
            "print.send" => self.command_print(params.0),
            "scale.detect" => {
                let pdf = self
                    .project
                    .as_ref()
                    .ok_or("Belum ada dokumen")?
                    .pdf
                    .clone();
                let found = crate::scales::scan(&pdf, count, |_| true)?;
                let mut list = Vec::new();
                let pages: Vec<Value> = found
                    .iter()
                    .enumerate()
                    .map(|(page, choice)| match choice {
                        crate::scales::Choice::Ok(r) => {
                            list.push((page, f64::from(*r) * crate::takeoff::M_PER_PAPER_PT));
                            json!({ "page": page + 1, "status": "ok", "ratio": r })
                        }
                        crate::scales::Choice::Ambiguous(options) => {
                            json!({ "page": page + 1, "status": "ambiguous", "options": options })
                        }
                        crate::scales::Choice::None => {
                            json!({ "page": page + 1, "status": "none" })
                        }
                    })
                    .collect();
                let applied = params.flag("apply");
                if applied && let Some(project) = &mut self.project {
                    project.takeoff.set_scales(&list);
                }
                Ok(json!({ "pages": pages, "applied": applied, "count": list.len() }))
            }
            "takeoff.split_by_tag" => {
                let item = params
                    .0
                    .get("item")
                    .and_then(Value::as_u64)
                    .ok_or("Parameter item harus id item")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if project.takeoff.item(item).is_none() {
                    return Err("Item tidak ada".into());
                }
                Ok(json!({ "created": project.takeoff.split_by_tag(item) }))
            }
            "takeoff.slope" => {
                let page = self.page_param(&params)?;
                let pts = params.points()?;
                let z: [f64; 2] = params.list("z")?;
                let [a, b] = pts[..] else {
                    return Err("Parameter points harus berisi tepat dua titik".into());
                };
                if !z.iter().all(|n| n.is_finite()) {
                    return Err("Parameter z harus dua angka".into());
                }
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let run = project
                    .takeoff
                    .run_between(page, a, b)
                    .ok_or("Skala halaman belum diatur")?;
                project.takeoff.add_slope(page, a, b, z);
                let s = crate::slope::slope(run, z[1] - z[0]);
                Ok(
                    json!({ "run_m": run, "percent": s.percent.is_finite().then_some(s.percent), "degrees": s.degrees, "slant_m": s.slant }),
                )
            }
            "progress.stage_dates" => {
                #[derive(serde::Deserialize)]
                struct Edit {
                    id: u64,
                    stage: String,
                    date: Option<String>,
                }
                let edits: Vec<Edit> = params.list("edits")?;
                let mut parsed = Vec::new();
                for e in edits {
                    let date = match e.date.as_deref().map(str::trim) {
                        None | Some("") => None,
                        Some(text) => Some(
                            progress::parse_date(text)
                                .ok_or_else(|| format!("Tanggal tidak dikenali: {text}"))?,
                        ),
                    };
                    parsed.push((e.id, e.stage, date));
                }
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let changed = project.progress.set_stage_dates(&parsed);
                Ok(json!({ "changed": changed }))
            }
            "progress.table" => {
                let page = self.page_param(&params)?;
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let sheet = project
                    .progress
                    .sheet(page)
                    .ok_or("Lembar ini belum punya tahap (Atur lembar)")?;
                let stages: Vec<Value> = sheet
                    .stages
                    .iter()
                    .map(|st| json!({ "id": st.id, "name": st.name }))
                    .collect();
                let rows: Vec<Value> = project
                    .progress
                    .data
                    .items
                    .iter()
                    .filter(|m| m.page == page)
                    .map(|m| {
                        let dates: Vec<Value> = sheet
                            .stages
                            .iter()
                            .map(|st| json!(m.st.get(&st.id)))
                            .collect();
                        json!({ "id": m.id, "name": m.name(), "dates": dates })
                    })
                    .collect();
                Ok(json!({ "page": page, "stages": stages, "rows": rows }))
            }
            "markup.sign" => {
                let page = self.page_param(&params)?;
                let at: [f64; 2] = params.list("at")?;
                if !at.iter().all(|n| n.is_finite()) {
                    return Err("Parameter at harus dua angka".into());
                }
                let width = params
                    .0
                    .get("width")
                    .and_then(Value::as_f64)
                    .unwrap_or(120.0);
                let sig = match (params.text("file"), params.text("name")) {
                    (Some(file), _) => crate::signature::from_file(std::path::Path::new(&file))?,
                    (None, Some(name)) => crate::signature::load_library()
                        .into_iter()
                        .find(|s| s.name.eq_ignore_ascii_case(&name))
                        .ok_or_else(|| format!("Tidak ada \"{name}\" di pustaka"))?,
                    _ => return Err("Isi file atau name".into()),
                };
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let height = width * sig.h / sig.w;
                let id = project
                    .markup
                    .add_sign(
                        page,
                        [at[0] - width / 2.0, at[1] - height / 2.0],
                        &sig.png,
                        width,
                        height,
                    )
                    .ok_or("Ukuran tanda tangan tidak sah")?;
                project.markup.set_show(true);
                Ok(json!({ "id": id }))
            }
            "revision.carry" => {
                let page = self.page_param(&params)?;
                let from = params
                    .0
                    .get("from_page")
                    .and_then(Value::as_u64)
                    .filter(|p| *p >= 1)
                    .ok_or("Parameter from_page harus 1 atau lebih")?
                    as usize
                    - 1;
                let file = params.need_text("file")?;
                let old = crate::project::Opened::load(std::path::Path::new(&file))?;
                let sim = match params.0.get("pairs") {
                    Some(_) => {
                        let pairs: [[Point; 2]; 2] = params.list("pairs")?;
                        Some(
                            crate::revision::similarity(
                                [pairs[0][0], pairs[1][0]],
                                [pairs[0][1], pairs[1][1]],
                            )
                            .ok_or("Kedua titik acuan terlalu dekat")?,
                        )
                    }
                    None => None,
                };
                let shift: [f64; 2] = if sim.is_some() || !params.0.contains_key("shift") {
                    [0.0, 0.0]
                } else {
                    params.list("shift")?
                };
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let ids = match sim {
                    Some(s) => crate::revision::carry_with(
                        &mut project.takeoff,
                        &old.takeoff.data,
                        from,
                        page,
                        |p| s.map(p),
                        s.scale(),
                    ),
                    None => crate::revision::carry_with(
                        &mut project.takeoff,
                        &old.takeoff.data,
                        from,
                        page,
                        |p| [p[0] + shift[0], p[1] + shift[1]],
                        1.0,
                    ),
                };
                Ok(json!({ "carried": ids.len(), "ids": ids }))
            }
            "earthwork.get" | "earthwork.set" => {
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if id == "earthwork.set" {
                    let rows: Vec<crate::earthwork::Station> = params.list("rows")?;
                    if rows.iter().any(|s| {
                        ![s.dist, s.cut, s.fill]
                            .iter()
                            .all(|n| n.is_finite() && *n >= 0.0)
                    }) {
                        return Err("Jarak dan luas harus angka tidak negatif".into());
                    }
                    project.takeoff.set_earthwork(&rows);
                }
                let rows = project.takeoff.earthwork();
                let (cut, fill) = crate::earthwork::volumes(&rows);
                Ok(json!({ "rows": rows, "cut_m3": cut, "fill_m3": fill }))
            }
            "sheets.list" => {
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let list: Vec<Value> = project
                    .sheets
                    .sheets
                    .iter()
                    .map(|(page, s)| {
                        let index = page.parse::<usize>().unwrap_or(0);
                        json!({ "page": index + 1, "label": crate::sheets::label(index, Some(s)), "sheet": s })
                    })
                    .collect();
                Ok(json!({ "sheets": list }))
            }
            "grid.detect" => {
                let page = self.page_param(&params)?;
                let grid = match self.detect_grid(page)? {
                    Some(grid) => grid,
                    None => {
                        let pdf = self
                            .project
                            .as_ref()
                            .ok_or("Belum ada dokumen")?
                            .pdf
                            .clone();
                        crate::grid_view::scan_grid(&pdf, page, None, || true)?
                    }
                };
                let axis = |a: &crate::grid::Axis| json!({ "pos": a.pos, "from": a.from, "to": a.to, "label": a.label });
                let scale = grid.scale.as_ref().map(|s| json!({
                    "mm_per_pt": s.mm_per_pt, "votes": s.votes, "total": s.total, "spread_percent": s.spread,
                }));
                let refs: Vec<Value> = grid
                    .scale
                    .as_ref()
                    .map(|s| crate::grid::local_refs(&grid, s.mm_per_pt))
                    .unwrap_or_default()
                    .iter()
                    .map(|r| json!({ "label": r.label, "pt": r.pt, "east_m": r.east, "north_m": r.north }))
                    .collect();
                Ok(json!({
                    "page": page + 1,
                    "vertical": grid.axes.vertical.iter().map(axis).collect::<Vec<_>>(),
                    "horizontal": grid.axes.horizontal.iter().map(axis).collect::<Vec<_>>(),
                    "scale": scale,
                    "references": refs,
                }))
            }
            "file.save" => self.command_save(params.text("path"), params.flag("overwrite")),
            "report.excel" => {
                let report = match params.need_text("kind")?.as_str() {
                    "takeoff" => Report::Takeoff,
                    "progress" => Report::Progress,
                    _ => return Err("kind harus takeoff atau progress".into()),
                };
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
                {
                    return Err("Nama berkas harus berakhiran .xlsx".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                self.export_report(report, &path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "report.csv" => {
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
                {
                    return Err("Nama berkas harus berakhiran .csv".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                self.export_csv(&path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "report.takeoff" => {
                let kind = match params.need_text("kind")?.as_str() {
                    "rab" => Output::Rab,
                    "report" => Output::Report,
                    "markup" => Output::Markup,
                    "annotations" => Output::Annotations,
                    _ => return Err("kind harus rab, report, markup, atau annotations".into()),
                };
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(kind.extension()))
                {
                    return Err(format!(
                        "Nama berkas harus berakhiran .{}",
                        kind.extension()
                    ));
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                let message = self.write_output(kind, &path)?;
                Ok(json!({ "saved": path.display().to_string(), "message": message }))
            }
            "coords.add" => {
                let page = self.page_param(&params)?;
                let &[pt] = params.points()?.as_slice() else {
                    return Err("Parameter points harus satu titik".into());
                };
                let number = |key: &str| {
                    params
                        .0
                        .get(key)
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                };
                let n = number("n").ok_or("Parameter n wajib")?;
                let e = number("e").ok_or("Parameter e wajib")?;
                let z = number("z");
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                project.takeoff.add_coord_ref(page, pt, n, e, z);
                Ok(json!({ "refs": project.takeoff.coord_refs(page).len() }))
            }
            "coords.csv" => {
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
                {
                    return Err("Nama berkas harus berakhiran .csv".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                self.export_points(&path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "test.list" => {
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let list =
                    serde_json::to_value(&project.mapping.data.items).map_err(|e| e.to_string())?;
                // Halaman di data mulai 0; dicatat ulang mulai 1.
                let mut list = list;
                for spot in list.as_array_mut().into_iter().flatten() {
                    let page = spot["page"].as_u64().unwrap_or(0) + 1;
                    spot["page"] = json!(page);
                }
                Ok(json!({ "spots": list }))
            }
            "test.add" => {
                let page = self.page_param(&params)?;
                let form: crate::mapping::Form = params.list("form")?;
                let points = params.points()?;
                let kind = params.text("kind").unwrap_or_default();
                let field = params.text("field").unwrap_or_default();
                let today = crate::project::iso_time(std::time::SystemTime::now());
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let id = project
                    .mapping
                    .add(page, form, points, &kind, &field, &today[..10])
                    .ok_or("Jumlah titik tidak sesuai bentuk")?;
                project.mapping.set_show(true);
                Ok(json!({ "id": id }))
            }
            "test.set" => {
                let id = params
                    .0
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("Parameter id wajib")?;
                let date = params.date()?;
                let (code, kind) = (params.text("code"), params.text("kind"));
                let (field, status) = (params.text("field"), params.text("status"));
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if project.mapping.spot(id).is_none() {
                    return Err(format!("Titik uji {id} tidak ada"));
                }
                if let Some(status) = &status
                    && !project
                        .mapping
                        .data
                        .settings
                        .statuses
                        .iter()
                        .any(|s| s.name == *status)
                {
                    return Err(format!("Status \"{status}\" tidak ada"));
                }
                let changed = project.mapping.update(id, |s| {
                    for (slot, value) in [
                        (&mut s.code, code),
                        (&mut s.kind, kind),
                        (&mut s.field, field),
                        (&mut s.status, status),
                        (&mut s.date, date),
                    ] {
                        if let Some(value) = value {
                            *slot = value;
                        }
                    }
                });
                Ok(json!({ "changed": changed }))
            }
            "test.remove" => {
                let id = params
                    .0
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("Parameter id wajib")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if !project.mapping.remove(id) {
                    return Err(format!("Titik uji {id} tidak ada"));
                }
                Ok(json!({ "removed": id }))
            }
            "test.excel" => {
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
                {
                    return Err("Nama berkas harus berakhiran .xlsx".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                self.export_mapping(&path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "text.list" => {
                let page = self.page_param(&params)?;
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let text = crate::text_edit::PageText::open(&project.pdf, page)?;
                let runs: Vec<Value> = text
                    .runs
                    .iter()
                    .map(|r| {
                        json!({
                            "id": r.id, "text": r.text, "font": r.font, "size": r.size,
                            "rect": r.rect,
                        })
                    })
                    .collect();
                Ok(json!({ "text": runs }))
            }
            "text.replace" | "text.delete" => {
                let page = self.page_param(&params)?;
                let run = params
                    .0
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("Parameter id wajib")? as usize;
                let new = match id {
                    "text.replace" => Some(params.need_text("text")?),
                    _ => None,
                };
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let color = match params.0.get("color").and_then(Value::as_str) {
                    Some(c) => {
                        let hex = c.trim_start_matches('#');
                        let v = u32::from_str_radix(hex, 16)
                            .ok()
                            .filter(|_| hex.len() == 6)
                            .ok_or("Warna harus #RRGGBB")?;
                        let [_, r, g, b] = v.to_be_bytes();
                        Some([r, g, b])
                    }
                    None => None,
                };
                let size = params.0.get("size").and_then(Value::as_f64);
                let format = crate::text_edit::Format {
                    size: size.filter(|v| *v > 0.0),
                    color,
                    bold: params
                        .0
                        .get("bold")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    italic: params
                        .0
                        .get("italic")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    font: match params.0.get("font").and_then(Value::as_str) {
                        None => None,
                        Some(name) => Some(
                            crate::sysfont::available()
                                .into_iter()
                                .find(|(_, n)| n.eq_ignore_ascii_case(name))
                                .map(|(i, _)| i)
                                .ok_or("Font sistem itu tidak ada")?,
                        ),
                    },
                };
                let text = crate::text_edit::PageText::open(&project.pdf, page)?;
                let flow = params
                    .0
                    .get("paragraph")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let bytes = if flow {
                    let ids = text.paragraph(run);
                    text.write_paragraph(&ids, new.as_deref().unwrap_or(""), format)?
                } else {
                    text.write(run, new.as_deref(), format)?
                };
                self.apply_in_view(bytes)?;
                Ok(json!({ "id": run }))
            }
            "text.find_replace" => {
                let find = params.need_text("find")?;
                let with = params
                    .0
                    .get("replace")
                    .and_then(Value::as_str)
                    .ok_or("Parameter replace wajib")?
                    .to_owned();
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let done =
                    crate::text_edit::replace_all(&project.pdf, &find, &with, &Default::default())?;
                if done.replaced > 0 {
                    self.apply_in_view(done.bytes)?;
                }
                Ok(json!({
                    "replaced": done.replaced, "skipped": done.skipped,
                    "pages": done.pages, "unread": done.unread,
                }))
            }
            "markup.list" => {
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let list: Vec<Value> = project
                    .markup
                    .data
                    .items
                    .iter()
                    .map(|a| {
                        json!({
                            "id": a.id, "kind": a.kind, "page": a.page + 1,
                            "points": a.pts, "text": a.text, "color": a.color, "hidden": a.hidden,
                            "shape": a.shape().map(|s| s.key()), "fill": a.fill().key(),
                        })
                    })
                    .collect();
                Ok(json!({ "markup": list }))
            }
            "markup.add" => {
                let page = self.page_param(&params)?;
                let kind = params.need_text("kind")?;
                let points = params.points()?;
                let color = params
                    .text("color")
                    .unwrap_or_else(|| crate::markup::DEFAULT_COLOR.to_owned());
                let text = params.text("text");
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let id = match crate::markup::ShapeKind::parse(&kind) {
                    Some(shape) => {
                        let fill = params.text("fill").unwrap_or_else(|| "none".to_owned());
                        let fill = crate::markup::Fill::parse(&fill)
                            .ok_or("fill harus none, soft, atau solid")?;
                        <[_; 2]>::try_from(points).ok().and_then(|ends| {
                            project
                                .markup
                                .add_shape(shape, page, ends, &color, None, fill)
                        })
                    }
                    None => project.markup.add(&kind, page, points, &color, text),
                };
                let id =
                    id.ok_or("Markup tidak sah: periksa kind, jumlah titik, teks, dan color")?;
                project.markup.set_show(true);
                Ok(json!({ "id": id }))
            }
            "markup.update" => {
                let id = params
                    .0
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("Parameter id wajib")?;
                let to = match params.0.contains_key("points") {
                    true => Some(
                        <[_; 2]>::try_from(params.points()?)
                            .map_err(|_| "points harus dua titik")?,
                    ),
                    false => None,
                };
                let color = params.text("color");
                let width = params.0.get("width").and_then(Value::as_f64);
                let fill = match params.text("fill") {
                    Some(f) => Some(
                        crate::markup::Fill::parse(&f)
                            .ok_or("fill harus none, soft, atau solid")?,
                    ),
                    None => None,
                };
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let a = project
                    .markup
                    .item(id)
                    .ok_or("Markup tidak ditemukan")?
                    .clone();
                if color.is_some() || width.is_some() || fill.is_some() {
                    let color = color.as_deref().unwrap_or(a.color());
                    let width = width.unwrap_or(a.line_width());
                    let valid = color.len() == 7 && (0.5..=40.0).contains(&width);
                    if !valid {
                        return Err("color harus #rrggbb dan width 0.5 sampai 40".into());
                    }
                    project
                        .markup
                        .restyle(id, color, width, fill.unwrap_or(a.fill()));
                }
                if let Some([p, q]) = to {
                    if !matches!(a.kind.as_str(), "pen" | "cloud") {
                        return Err(
                            "Hanya pena, bentuk, dan awan yang bisa diubah ukurannya".into()
                        );
                    }
                    let rect = match a.ends() {
                        Some(_) => [p[0], p[1], q[0], q[1]],
                        None => [
                            p[0].min(q[0]),
                            p[1].min(q[1]),
                            p[0].max(q[0]),
                            p[1].max(q[1]),
                        ],
                    };
                    project.markup.reshape(id, rect);
                }
                Ok(json!({ "id": id }))
            }
            "markup.clear" => {
                let page = match params.0.contains_key("page") {
                    true => Some(self.page_param(&params)?),
                    false => None,
                };
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let ids: Vec<u64> = project
                    .markup
                    .data
                    .items
                    .iter()
                    .filter(|a| page.is_none_or(|p| p == a.page))
                    .map(|a| a.id)
                    .collect();
                project.markup.remove_many(&ids);
                Ok(json!({ "removed": ids.len() }))
            }
            "markup.flatten" => {
                let path = std::path::PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                {
                    return Err("Nama berkas harus berakhiran .pdf".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                self.write_flat_markup(&path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "markup.remove" => {
                let id = params
                    .0
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("Parameter id wajib")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if !project.markup.remove(id) {
                    return Err(format!("Markup {id} tidak ada"));
                }
                Ok(json!({ "removed": id }))
            }
            "takeoff.measures" => {
                let page = match params.0.contains_key("page") {
                    true => Some(self.page_param(&params)?),
                    false => None,
                };
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let takeoff = &project.takeoff;
                let list: Vec<Value> = takeoff
                    .data
                    .measures
                    .iter()
                    .filter(|m| page.is_none_or(|p| p == m.page))
                    .map(|m| {
                        json!({
                            "id": m.id, "item": m.item_id, "page": m.page + 1,
                            "deduct": m.deduct, "value": takeoff.quantity(m),
                            "height": m.height, "depth": m.depth,
                            "location": m.extra.get("location"), "tag": m.extra.get("tag"),
                        })
                    })
                    .collect();
                Ok(json!({ "measures": list }))
            }
            "takeoff.set_measure" => {
                let id = params
                    .0
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("Parameter id wajib")?;
                let number = |key: &str| {
                    params
                        .0
                        .get(key)
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite() && *v >= 0.0)
                };
                let (height, depth) = (number("height"), number("depth"));
                let texts = [
                    ("location", params.text("location")),
                    ("tag", params.text("tag")),
                ];
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if !project.takeoff.data.measures.iter().any(|m| m.id == id) {
                    return Err(format!("Ukuran {id} tidak ada"));
                }
                let changed = project.takeoff.edit_measure(id, |m| {
                    if let Some(h) = height {
                        m.height = (h > 0.0).then_some(h);
                    }
                    if let Some(d) = depth {
                        m.depth = (d > 0.0).then_some(d);
                    }
                    for (key, text) in &texts {
                        match text.as_deref().map(str::trim) {
                            Some("") => {
                                m.extra.remove(*key);
                            }
                            Some(text) => {
                                let text: String = text.chars().take(60).collect();
                                m.extra.insert((*key).into(), text.into());
                            }
                            None => {}
                        }
                    }
                });
                Ok(json!({ "changed": changed }))
            }
            "ocr.rewrite_line" => {
                let page = self.page_param(&params)?;
                let rect: [f64; 4] = params.list("box")?;
                let text: String = params.list("text")?;
                if rect.iter().any(|v| !v.is_finite()) {
                    return Err("Parameter box: angka tidak sah".into());
                }
                self.rewrite_scan_line(page, rect, &text)?;
                Ok(json!({ "changed": true }))
            }
            "takeoff.insert_point" | "takeoff.remove_point" => {
                let mid: u64 = params.list("id")?;
                let index: usize = params.list("index")?;
                let insert = id == "takeoff.insert_point";
                let point: Option<Point> = match insert {
                    true => Some(params.list("point")?),
                    false => None,
                };
                if point.is_some_and(|p| p.iter().any(|v| !v.is_finite())) {
                    return Err("Parameter point: angka tidak sah".into());
                }
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if !project.takeoff.data.measures.iter().any(|m| m.id == mid) {
                    return Err(format!("Ukuran {mid} tidak ada"));
                }
                let changed = match point {
                    Some(p) => project.takeoff.insert_point(mid, index, p),
                    None => project.takeoff.remove_point(mid, index),
                };
                if !changed {
                    return Err("Tidak berubah: hanya Garis dan Luas yang tidak dikunci, indeks harus sah, dan titik tidak boleh kurang dari syarat jenisnya".into());
                }
                Ok(json!({ "changed": true }))
            }
            "takeoff.add_region" => {
                let page = self.page_param(&params)?;
                let &[a, b] = params.points()?.as_slice() else {
                    return Err("Parameter points harus dua sudut".into());
                };
                let ratio = params
                    .0
                    .get("ratio")
                    .and_then(Value::as_f64)
                    .filter(|r| r.is_finite() && *r > 0.0)
                    .ok_or("Parameter ratio harus angka lebih dari 0")?;
                let name = params.text("name").unwrap_or_default();
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if !project
                    .takeoff
                    .add_region(page, [a, b], &name, ratio * M_PER_PAPER_PT)
                {
                    return Err("Kotak region terlalu kecil".into());
                }
                Ok(self.takeoff_value())
            }
            "takeoff.add_group" => {
                let name = params.text("name").unwrap_or_default();
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                Ok(json!({ "id": project.takeoff.add_group(&name) }))
            }
            "takeoff.set_item" => {
                let number = |key: &str| params.0.get(key).and_then(Value::as_u64);
                let flag = |key: &str| params.0.get(key).and_then(Value::as_bool);
                let id = number("id").ok_or("Parameter id wajib")?;
                let (group, location) = (number("group"), params.text("location"));
                let (hidden, locked) = (flag("hidden"), flag("locked"));
                let price = params
                    .0
                    .get("price")
                    .and_then(Value::as_f64)
                    .filter(|p| p.is_finite() && *p >= 0.0);
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if project.takeoff.item(id).is_none() {
                    return Err(format!("Item {id} tidak ada"));
                }
                if let Some(g) = group.filter(|&g| g != 0)
                    && !project.takeoff.data.groups.iter().any(|x| x.id == g)
                {
                    return Err(format!("Kelompok {g} tidak ada"));
                }
                project.takeoff.update_item(id, |item| {
                    if let Some(g) = group {
                        item.group_id = (g != 0).then_some(g);
                    }
                    match location.as_deref().map(str::trim) {
                        Some("") => {
                            item.extra.remove("location");
                        }
                        Some(text) => {
                            item.extra.insert("location".into(), text.into());
                        }
                        None => {}
                    }
                    if let Some(price) = price {
                        item.extra.insert("price".into(), price.into());
                    }
                    item.hidden = hidden.unwrap_or(item.hidden);
                    item.locked = locked.unwrap_or(item.locked);
                });
                Ok(json!({ "id": id }))
            }
            "takeoff.copy_pages" => {
                let from = self.page_param(&params)?;
                let copied = self.copy_measures(from, &params.need_text("to")?)?;
                Ok(json!({ "copied": copied }))
            }
            "progress.from_count" => {
                let page = self.page_param(&params)?;
                Ok(json!({ "added": self.marks_from_count(page) }))
            }
            "progress.copy" => {
                let ids: Vec<u64> = params.list("ids")?;
                let pages = params.need_text("pages")?;
                Ok(json!({ "created": self.copy_marks_to(&ids, &pages)? }))
            }
            "progress.insert_point" | "progress.remove_point" => {
                let mid: u64 = params.list("id")?;
                let index: usize = params.list("index")?;
                let point: Option<Point> = match id == "progress.insert_point" {
                    true => Some(params.list("point")?),
                    false => None,
                };
                if point.is_some_and(|p| p.iter().any(|v| !v.is_finite())) {
                    return Err("Parameter point: angka tidak sah".into());
                }
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let changed = match point {
                    Some(p) => project.progress.insert_point(mid, index, p),
                    None => project.progress.remove_point(mid, index),
                };
                if !changed {
                    return Err("Tidak berubah: hanya garis dan area, indeks harus sah, dan titik tidak boleh kurang dari syarat bentuknya".into());
                }
                Ok(json!({ "changed": true }))
            }
            "progress.group" => {
                let ids: Vec<u64> = params.list("ids")?;
                Ok(json!({ "grouped": self.group_marks(&ids)? }))
            }
            "progress.ungroup" => {
                let ids: Vec<u64> = params.list("ids")?;
                self.ungroup_marks(&ids)?;
                Ok(json!({ "changed": true }))
            }
            "progress.cut" => {
                let id: u64 = params.list("id")?;
                let point: Point = params.list("point")?;
                Ok(json!({ "created": self.cut_mark(id, point)? }))
            }
            "progress.join" => {
                let ids: Vec<u64> = params.list("ids")?;
                Ok(json!({ "id": self.join_marks(&ids)? }))
            }
            "progress.split" => {
                let ids: Vec<u64> = params.list("ids")?;
                let metres = params
                    .0
                    .get("distance")
                    .and_then(Value::as_f64)
                    .filter(|d| d.is_finite() && *d > 0.0)
                    .ok_or("Parameter distance harus angka lebih dari 0")?;
                Ok(json!({ "created": self.split_marks(&ids, metres)? }))
            }
            "report.pdf" => {
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                {
                    return Err("Nama berkas harus berakhiran .pdf".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                let pages = self.export_progress_pdf(&path)?;
                Ok(json!({ "saved": path.display().to_string(), "pages": pages }))
            }
            "doc.image" => {
                let page = self.page_param(&params)?;
                let rect: [f64; 4] = params.list("rect")?;
                let to: Option<[f64; 4]> = match params.0.get("to") {
                    Some(_) => Some(params.list("to")?),
                    None => None,
                };
                let bytes = self.edited_image(page, rect, to)?;
                self.apply_bytes(bytes)?;
                Ok(json!({ "ok": true }))
            }
            "doc.images" => {
                let folder = PathBuf::from(params.need_text("folder")?);
                if !folder.is_dir() {
                    return Err("Folder tidak ditemukan".into());
                }
                let jpg = match params.text("format").as_deref() {
                    None | Some("png") => false,
                    Some("jpg" | "jpeg") => true,
                    Some(_) => return Err("format harus png atau jpg".into()),
                };
                let dpi = match params.0.get("dpi") {
                    None | Some(Value::Null) => 150,
                    Some(v) => v
                        .as_u64()
                        .and_then(|d| u32::try_from(d).ok())
                        .ok_or("Parameter dpi harus bilangan bulat")?,
                };
                let count = self.export_images(&folder, dpi, jpg, params.flag("marks"))?;
                Ok(json!({ "images": count, "folder": folder }))
            }
            "doc.flatten" => {
                let path = PathBuf::from(params.need_text("path")?);
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let (bytes, count) = crate::doc_ops::flatten(&project.pdf)?;
                self.write_copy(&path, &bytes)?;
                Ok(json!({ "flattened": count, "path": path }))
            }
            "page.edit" | "page.merge" => {
                let path = PathBuf::from(params.need_text("path")?);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf") || e.eq_ignore_ascii_case("pkp"))
                {
                    return Err("Nama berkas harus berakhiran .pdf atau .pkp".into());
                }
                if path.exists() && !params.flag("overwrite") {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                let op = if id == "page.merge" {
                    PageOp::Merge
                } else {
                    let name = params.need_text("op")?;
                    PageOp::ALL
                        .iter()
                        .find(|(n, op)| *n == name && *op != PageOp::Merge)
                        .map(|&(_, op)| op)
                        .ok_or("op tidak dikenal; lihat keterangan parameter")?
                };
                let mut form = PageForm::new(op);
                if op != PageOp::Merge {
                    form.pages = params.need_text("pages")?;
                }
                if params.0.contains_key("files") {
                    form.others = params.list("files")?;
                }
                if let Some(text) = params.text("text") {
                    form.text = text;
                }
                if let Some(footer) = params.text("footer") {
                    form.footer = footer;
                }
                if let Some(margins) = params.text("margins") {
                    form.margins = margins;
                }
                if let Some(degrees) = params.0.get("degrees").and_then(Value::as_i64) {
                    form.degrees = degrees;
                }
                self.write_pages(&form, &path)?;
                Ok(json!({ "saved": path.display().to_string() }))
            }
            "view.page" => {
                let page = self.page_param(&params)?;
                self.go_to(page);
                Ok(json!({ "page": page + 1 }))
            }
            "edit.undo" | "edit.redo" => {
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let label = if id == "edit.undo" {
                    project.undo()
                } else {
                    project.redo()
                };
                self.drawing.cancel();
                self.drawing.selected = None;
                self.forget_missing_marks();
                Ok(json!({ "step": label }))
            }
            "takeoff.summary" => Ok(self.takeoff_value()),
            "takeoff.set_scale" => {
                let page = self.page_param(&params)?;
                let ratio = params
                    .0
                    .get("ratio")
                    .and_then(Value::as_f64)
                    .filter(|r| r.is_finite() && *r > 0.0)
                    .ok_or("Parameter ratio harus angka lebih dari 0")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                project
                    .takeoff
                    .set_scale(page, ratio * M_PER_PAPER_PT, count);
                Ok(self.takeoff_value())
            }
            "takeoff.add" => {
                let page = self.page_param(&params)?;
                let kind: Kind = params.list("kind")?;
                let points = params.points()?;
                let enough = match kind {
                    Kind::Count => points.len() == 1,
                    Kind::Segment | Kind::Circle => points.len() == 2,
                    Kind::Arc => points.len() == 3,
                    Kind::Linear | Kind::Area => points.len() >= kind.min_points(),
                };
                if !enough {
                    return Err("Jumlah titik tidak sesuai jenis ukuran".into());
                }
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let item = project.takeoff.ensure_item(kind);
                let before = project.takeoff.data.measures.len();
                project
                    .takeoff
                    .add_measure(item, page, points, params.flag("deduct"));
                let added = project.takeoff.data.measures.get(before);
                let added = added.ok_or("Ukuran ditolak (item terkunci atau titik tidak sah)")?;
                Ok(json!({ "id": added.id, "item": item }))
            }
            "progress.summary" => Ok(self.progress_value()),
            "progress.list" => {
                let only = match params.0.get("page") {
                    Some(_) => Some(self.page_param(&params)?),
                    None => None,
                };
                let project = self.project.as_ref().ok_or("Belum ada dokumen")?;
                let items: Vec<Value> = project
                    .progress
                    .data
                    .items
                    .iter()
                    .filter(|m| only.is_none_or(|page| m.page == page))
                    .map(|m| {
                        json!({
                            "id": m.id, "page": m.page + 1, "shape": m.shape, "name": m.name(),
                            "date": m.date, "stages": m.st, "points": m.pts,
                        })
                    })
                    .collect();
                Ok(json!({ "items": items }))
            }
            "progress.set_sheet" => {
                let page = self.page_param(&params)?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let sheet = match params.text("work") {
                    Some(work) => {
                        let names: Vec<String> = params.list("stages")?;
                        let weights: Vec<f64> = if params.0.contains_key("weights") {
                            params.list("weights")?
                        } else {
                            Vec::new()
                        };
                        if !weights.is_empty() && weights.len() != names.len() {
                            return Err("Parameter weights harus sebanyak stages".into());
                        }
                        let old = project.progress.sheet(page).cloned();
                        let rows: Vec<StageInput> = names
                            .iter()
                            .enumerate()
                            .map(|(i, name)| {
                                // Nama yang sama mempertahankan tanggal dan warnanya.
                                let kept = old.as_ref().and_then(|s| {
                                    s.stages
                                        .iter()
                                        .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
                                });
                                StageInput {
                                    id: kept.map(|s| s.id.clone()),
                                    weight: weights
                                        .get(i)
                                        .copied()
                                        .or_else(|| kept.map(|s| s.weight()))
                                        .unwrap_or(1.0),
                                    name: name.clone(),
                                    color: kept.map_or_else(
                                        || progress::PALETTE[i % progress::PALETTE.len()].into(),
                                        |s| s.color.clone(),
                                    ),
                                }
                            })
                            .collect();
                        Some(progress::build_sheet(&work, &rows)?)
                    }
                    None => None,
                };
                project.progress.set_sheet(page, sheet);
                self.stop_brush();
                let sheet = self.project.as_ref().and_then(|p| p.progress.sheet(page));
                Ok(json!({ "sheet": sheet }))
            }
            "progress.add" => {
                let page = self.page_param(&params)?;
                let shape: Shape = params.list("shape")?;
                let points = params.points()?;
                let size = self.sizes[page];
                let date = params.date()?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let stamp = match (params.text("stage"), date) {
                    (Some(stage), Some(date)) => {
                        let known = project
                            .progress
                            .sheet(page)
                            .is_some_and(|s| s.stages.iter().any(|s| s.id == stage));
                        if !known {
                            return Err("Tahap tidak ada di halaman ini".into());
                        }
                        Some(Stamp { stage, date })
                    }
                    (None, None) => None,
                    _ => return Err("stage dan date diisi bersama, atau tidak keduanya".into()),
                };
                let extra = if shape == Shape::Point {
                    let size = (size.0 as f64, size.1 as f64);
                    progress::point_extra(project.progress.auto_radius(page, size))
                } else {
                    Map::new()
                };
                let added = project
                    .progress
                    .add(page, shape, points, extra, stamp.as_ref())
                    .ok_or("Jumlah titik tidak sesuai bentuk")?;
                project.progress.set_shown(true);
                Ok(json!({ "id": added }))
            }
            "progress.set_date" => {
                let ids: BTreeSet<u64> = params.list("ids")?;
                let date = params.date()?;
                let stage = params.text("stage");
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if let Some(missing) = ids
                    .iter()
                    .find(|&&id| project.progress.marker(id).is_none())
                {
                    return Err(format!("Penanda {missing} tidak ada"));
                }
                let changed = project
                    .progress
                    .set_date(&ids, date.as_deref(), stage.as_deref())?;
                Ok(json!({ "changed": changed }))
            }
            "progress.rename" => {
                let ids: BTreeSet<u64> = params.list("ids")?;
                let name = params.need_text("name")?;
                let start = params.0.get("start").and_then(Value::as_u64).unwrap_or(1);
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                if let Some(missing) = ids
                    .iter()
                    .find(|&&id| project.progress.marker(id).is_none())
                {
                    return Err(format!("Penanda {missing} tidak ada"));
                }
                let changed = match ids.first() {
                    Some(&id) if ids.len() == 1 => project.progress.rename(&[(id, name)])?,
                    _ => project.progress.name_in_order(&ids, &name, start)?,
                };
                Ok(json!({ "changed": changed }))
            }
            "progress.move_point" => {
                let id: u64 = params.list("id")?;
                let index: usize = params.list("index")?;
                let point: Point = params.list("point")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let known = project
                    .progress
                    .marker(id)
                    .is_some_and(|m| index < m.pts.len());
                if !known {
                    return Err("Penanda atau titik itu tidak ada".into());
                }
                let changed = project.progress.move_vertex(id, index, point);
                Ok(json!({ "changed": changed }))
            }
            "progress.remove" => {
                let ids: BTreeSet<u64> = params.list("ids")?;
                let project = self.project.as_mut().ok_or("Belum ada dokumen")?;
                let changed = project.progress.remove(&ids);
                self.forget_missing_marks();
                Ok(json!({ "changed": changed }))
            }
            _ => Err(format!("Perintah belum dibuat: {id}")),
        }
    }

    fn state_value(&self) -> Value {
        let project = self.project.as_ref();
        json!({
            "file": project.map(|p| p.path.as_ref().unwrap_or(&p.source_path).display().to_string()),
            "ready": project.is_some() && !self.sizes.is_empty(),
            "error": self.error,
            "dirty": project.is_some_and(|p| p.dirty()),
            "pages": self.sizes.len(),
            "page": (!self.sizes.is_empty()).then(|| self.page_at(self.center.1) + 1),
            "mode": match self.mode {
                Mode::Engineering => "engineering",
                Mode::Edit => "edit",
                Mode::Read => "read",
            },
            "tab": match self.tab {
                PanelTab::Takeoff => "takeoff",
                PanelTab::Progress => "progress",
                PanelTab::Test => "test",
            },
            "canUndo": project.is_some_and(|p| p.can_undo()),
            "canRedo": project.is_some_and(|p| p.can_redo()),
            "dialog": self.dialogs.any_open() || self.recoverable.is_some(),
        })
    }

    fn takeoff_value(&self) -> Value {
        let Some(project) = &self.project else {
            return Value::Null;
        };
        let takeoff = &project.takeoff;
        let items: Vec<Value> = takeoff
            .data
            .items
            .iter()
            .map(|item| {
                let t = takeoff.totals(item.id);
                json!({
                    "id": item.id, "name": item.name, "kind": item.kind, "count": t.count,
                    "unscaled": t.unscaled, "value": t.value, "final": t.amount,
                    "unit": t.unit.map(|u| u.label()),
                    "group": item.group_id, "location": item.extra.get("location"),
                    "hidden": item.hidden, "locked": item.locked,
                    "duplicates": takeoff.duplicate_points(item.id),
                })
            })
            .collect();
        let scales: Map<String, Value> = (0..self.sizes.len())
            .filter_map(|page| {
                let ratio = takeoff.scale_of(page)? / M_PER_PAPER_PT;
                Some(((page + 1).to_string(), json!(ratio)))
            })
            .collect();
        json!({ "scaleRatio": scales, "items": items, "groups": takeoff.data.groups })
    }

    fn progress_value(&self) -> Value {
        let Some(project) = &self.project else {
            return Value::Null;
        };
        let marks = &project.progress;
        let pages: BTreeSet<usize> = marks
            .data
            .items
            .iter()
            .map(|m| m.page)
            .chain(marks.data.sheets.keys().filter_map(|k| k.parse().ok()))
            .collect();
        let rows: Vec<Value> = pages
            .into_iter()
            .map(|page| {
                let s = marks.summary(page);
                let sheet = marks.sheet(page);
                let stages: Vec<Value> = sheet
                    .iter()
                    .flat_map(|sheet| &sheet.stages)
                    .zip(&s.stage_counts)
                    .map(|(stage, count)| {
                        json!({ "id": stage.id, "name": stage.name, "count": count })
                    })
                    .collect();
                json!({
                    "page": page + 1, "work": sheet.map(|s| &s.work), "total": s.total,
                    "dated": s.dated, "percent": s.overall, "stages": stages,
                })
            })
            .collect();
        json!({ "pages": rows })
    }

    fn command_open(&mut self, path: PathBuf) -> Result<Value, String> {
        if self.project.as_ref().is_some_and(|p| p.dirty()) {
            return Err("Ada perubahan belum disimpan; simpan atau urungkan dulu".into());
        }
        if !path.is_file() {
            return Err(format!("Berkas tidak ada: {}", path.display()));
        }
        self.open(path);
        match &self.error {
            Some(error) => Err(error.clone()),
            None => Ok(json!({ "opening": true })),
        }
    }

    fn command_save(&mut self, path: Option<String>, overwrite: bool) -> Result<Value, String> {
        let current = self.project.as_ref().and_then(|p| p.path.clone());
        let path = match path {
            Some(path) => {
                let path = PathBuf::from(path);
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pkp"))
                {
                    return Err("Nama berkas harus berakhiran .pkp".into());
                }
                if path.exists() && current.as_ref() != Some(&path) && !overwrite {
                    return Err("Berkas sudah ada; pakai overwrite=true untuk menimpa".into());
                }
                path
            }
            None => current.ok_or("Dokumen belum punya berkas proyek; isi path")?,
        };
        self.write_project(&path)?;
        Ok(json!({ "saved": path.display().to_string() }))
    }
}
