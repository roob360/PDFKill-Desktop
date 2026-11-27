//! Template tahapan pekerjaan menurut bidang, disalin dari `PDFKill/src/progress/presets.js`.
//! Urutan tahap = urutan kerja di lapangan.

/// (bidang, [(pekerjaan, [tahap])])
pub type Group = (
    &'static str,
    &'static [(&'static str, &'static [&'static str])],
);

pub const GROUPS: &[Group] = &[
    (
        "Arsitektur",
        &[
            (
                "Dinding bata",
                &["Pasangan bata", "Plaster", "Acian", "Cat"],
            ),
            (
                "Dinding bata ringan",
                &[
                    "Pasangan bata ringan",
                    "Skim coat",
                    "Cat dasar",
                    "Cat finishing",
                ],
            ),
            (
                "Dinding area basah (KM/WC)",
                &[
                    "Pasangan bata",
                    "Plaster",
                    "Waterproofing",
                    "Pasang keramik dinding",
                    "Nat",
                ],
            ),
            (
                "Partisi gypsum",
                &[
                    "Rangka partisi",
                    "Pasang gypsum sisi pertama",
                    "Isian insulasi",
                    "Pasang gypsum sisi kedua",
                    "Compound dan plamir",
                    "Cat",
                ],
            ),
            (
                "Lantai keramik/granit",
                &[
                    "Urugan pasir dan lantai kerja",
                    "Screed (adukan perata)",
                    "Pasang keramik/granit",
                    "Nat",
                    "Plint",
                ],
            ),
            (
                "Lantai area basah",
                &[
                    "Urugan dan lantai kerja",
                    "Screed berkemiringan",
                    "Waterproofing",
                    "Uji genang",
                    "Screed pelindung",
                    "Pasang keramik",
                    "Nat",
                ],
            ),
            (
                "Lantai parket/vinyl",
                &[
                    "Perataan lantai",
                    "Underlay",
                    "Pasang parket/vinyl",
                    "Plint",
                    "Finishing dan pembersihan",
                ],
            ),
            (
                "Lantai epoxy",
                &["Grinding permukaan", "Primer", "Lapisan epoxy", "Topcoat"],
            ),
            (
                "Plafon gypsum",
                &[
                    "Rangka hollow",
                    "Pasang gypsum",
                    "Compound dan plamir",
                    "Cat",
                ],
            ),
            (
                "Plafon PVC/kalsiboard",
                &["Rangka", "Pasang panel", "Lis plafon", "Cat"],
            ),
            (
                "Kusen dan pintu",
                &[
                    "Pasang kusen",
                    "Pasang daun pintu",
                    "Pasang hardware (engsel, kunci)",
                    "Finishing/cat",
                ],
            ),
            (
                "Jendela dan kaca",
                &["Pasang frame", "Pasang kaca", "Sealant", "Pasang aksesoris"],
            ),
            (
                "Atap",
                &[
                    "Rangka atap",
                    "Pasang penutup atap",
                    "Pasang nok/bubungan",
                    "Pasang talang",
                ],
            ),
            (
                "Dak beton (waterproofing)",
                &[
                    "Pembersihan permukaan",
                    "Primer",
                    "Lapisan waterproofing",
                    "Uji genang",
                    "Screed pelindung",
                ],
            ),
            (
                "Tangga (finishing)",
                &[
                    "Pasang keramik/granit anak tangga",
                    "Nat",
                    "Pasang handrail/railing",
                    "Finishing",
                ],
            ),
            (
                "Sanitair",
                &[
                    "Instalasi pipa",
                    "Pasang closet dan wastafel",
                    "Pasang aksesoris",
                    "Uji fungsi",
                ],
            ),
            (
                "Cat dinding",
                &[
                    "Pembersihan dan perbaikan permukaan",
                    "Plamir",
                    "Cat dasar",
                    "Cat finishing lapis 1",
                    "Cat finishing lapis 2",
                ],
            ),
            (
                "Fasad cladding/ACP",
                &["Rangka hollow", "Pasang panel", "Sealant", "Pembersihan"],
            ),
            (
                "Railing dan pagar",
                &["Fabrikasi", "Pemasangan", "Cat/finishing"],
            ),
            (
                "Furnitur built-in",
                &["Fabrikasi", "Pemasangan", "Finishing", "Pasang aksesoris"],
            ),
        ],
    ),
    (
        "Struktur",
        &[
            (
                "Pekerjaan tanah",
                &[
                    "Pembersihan lahan",
                    "Galian",
                    "Urugan dan pemadatan",
                    "Uji kepadatan",
                ],
            ),
            (
                "Pondasi tapak",
                &[
                    "Galian",
                    "Urugan pasir dan lantai kerja",
                    "Pembesian",
                    "Bekisting",
                    "Pengecoran",
                    "Urugan kembali",
                ],
            ),
            (
                "Pondasi bored pile",
                &[
                    "Pengeboran",
                    "Pembesian (sangkar)",
                    "Pengecoran",
                    "Uji integritas (PIT)",
                ],
            ),
            (
                "Pondasi tiang pancang",
                &[
                    "Pemancangan",
                    "Pemotongan kepala tiang",
                    "Pembesian pile cap",
                    "Pengecoran pile cap",
                ],
            ),
            (
                "Sloof",
                &[
                    "Galian dan lantai kerja",
                    "Pembesian",
                    "Bekisting",
                    "Pengecoran",
                    "Bongkar bekisting",
                ],
            ),
            (
                "Kolom",
                &["Pembesian", "Bekisting", "Pengecoran", "Bongkar bekisting"],
            ),
            (
                "Balok",
                &["Bekisting", "Pembesian", "Pengecoran", "Bongkar bekisting"],
            ),
            (
                "Pelat lantai",
                &[
                    "Bekisting dan perancah",
                    "Pembesian",
                    "Pasang sleeve dan instalasi tertanam",
                    "Pengecoran",
                    "Perawatan beton (curing)",
                    "Bongkar bekisting",
                ],
            ),
            (
                "Dinding beton/shear wall",
                &["Pembesian", "Bekisting", "Pengecoran", "Bongkar bekisting"],
            ),
            (
                "Tangga beton",
                &["Bekisting", "Pembesian", "Pengecoran", "Bongkar bekisting"],
            ),
            (
                "Kolom dan balok praktis",
                &["Pembesian", "Bekisting", "Pengecoran"],
            ),
            (
                "Baja struktur",
                &[
                    "Fabrikasi",
                    "Pengiriman",
                    "Ereksi",
                    "Baut dan las",
                    "Cat pelindung",
                ],
            ),
            (
                "Beton pracetak",
                &["Fabrikasi", "Pengiriman", "Ereksi", "Grouting sambungan"],
            ),
            (
                "Rangka atap baja ringan",
                &[
                    "Pemasangan kuda-kuda",
                    "Pasang gording dan reng",
                    "Bracing dan pengencangan",
                ],
            ),
        ],
    ),
    (
        "Mekanikal",
        &[
            (
                "Ducting AC dan ventilasi",
                &[
                    "Rangka dan hanger",
                    "Pasang ducting",
                    "Isolasi",
                    "Pasang diffuser dan grille",
                    "Uji TAB (testing, adjusting, balancing)",
                ],
            ),
            (
                "AC split/VRF",
                &[
                    "Pipa refrigeran",
                    "Pasang unit dalam",
                    "Pasang unit luar",
                    "Vakum dan isi refrigeran",
                    "Commissioning",
                ],
            ),
            (
                "Sprinkler",
                &[
                    "Pipa utama",
                    "Pipa cabang",
                    "Pasang kepala sprinkler",
                    "Uji hidrostatik",
                    "Cat dan penandaan",
                ],
            ),
            (
                "Hidran dan pemadam",
                &[
                    "Pipa hidran",
                    "Pasang kotak hidran",
                    "Pasang pompa",
                    "Uji tekan dan fungsi",
                ],
            ),
            (
                "Pompa dan tangki",
                &[
                    "Fondasi",
                    "Pasang unit",
                    "Perpipaan dan kelistrikan",
                    "Uji coba",
                ],
            ),
            (
                "Lift",
                &[
                    "Rel dan perlengkapan sumur",
                    "Mesin dan kontrol",
                    "Kabin dan pintu",
                    "Uji dan sertifikasi",
                ],
            ),
        ],
    ),
    (
        "Plumbing",
        &[
            (
                "Pipa air bersih",
                &[
                    "Pemasangan pipa",
                    "Pasang valve dan fitting",
                    "Uji tekan",
                    "Flushing",
                    "Isolasi",
                ],
            ),
            (
                "Pipa air kotor dan buangan",
                &[
                    "Pipa dalam tanah/pelat",
                    "Pipa tegak",
                    "Floor drain dan clean out",
                    "Uji air",
                ],
            ),
            (
                "Pipa air hujan",
                &[
                    "Talang dan corong",
                    "Pipa tegak",
                    "Sambungan ke drainase",
                    "Uji aliran",
                ],
            ),
            (
                "Septic tank dan STP",
                &[
                    "Galian",
                    "Struktur bak",
                    "Perpipaan dan peralatan",
                    "Uji kebocoran",
                ],
            ),
        ],
    ),
    (
        "Elektrikal",
        &[
            (
                "Kabel tray dan konduit",
                &[
                    "Pasang tray/ladder",
                    "Pasang konduit",
                    "Tarik kabel",
                    "Terminasi",
                    "Uji isolasi (megger)",
                ],
            ),
            (
                "Titik lampu dan stop kontak",
                &[
                    "Pipa konduit",
                    "Tarik kabel",
                    "Pasang saklar dan stop kontak",
                    "Pasang armatur",
                    "Uji fungsi",
                ],
            ),
            (
                "Panel listrik",
                &[
                    "Pasang panel",
                    "Terminasi kabel",
                    "Uji isolasi",
                    "Energize dan commissioning",
                ],
            ),
            (
                "Grounding dan penangkal petir",
                &[
                    "Elektroda grounding",
                    "Kabel BC",
                    "Down conductor",
                    "Air terminal",
                    "Ukur tahanan",
                ],
            ),
            (
                "Fire alarm",
                &[
                    "Konduit",
                    "Tarik kabel",
                    "Pasang detektor dan MCP",
                    "Pasang panel FACP",
                    "Uji fungsi",
                ],
            ),
            (
                "CCTV, data, dan tata suara",
                &[
                    "Konduit dan kabel",
                    "Pasang perangkat",
                    "Terminasi",
                    "Commissioning",
                ],
            ),
            (
                "Genset",
                &[
                    "Fondasi",
                    "Pasang unit",
                    "Instalasi BBM dan exhaust",
                    "Uji beban",
                ],
            ),
        ],
    ),
    (
        "Lansekap dan sipil",
        &[
            (
                "Paving block",
                &[
                    "Urugan dan pemadatan",
                    "Lapis pasir",
                    "Pasang paving",
                    "Pasir pengunci dan pemadatan akhir",
                ],
            ),
            (
                "Saluran drainase (U-ditch)",
                &[
                    "Galian",
                    "Lantai kerja",
                    "Pasang U-ditch",
                    "Penutup (cover)",
                    "Urugan kembali",
                ],
            ),
            (
                "Jalan beton",
                &[
                    "Subgrade",
                    "Lapis pondasi",
                    "Bekisting dan wiremesh",
                    "Pengecoran",
                    "Perawatan dan sambungan",
                ],
            ),
            (
                "Taman",
                &[
                    "Pembersihan dan olah tanah",
                    "Tanah subur",
                    "Penanaman pohon dan semak",
                    "Penanaman rumput",
                ],
            ),
            (
                "Pagar keliling",
                &[
                    "Pondasi",
                    "Pasang kolom",
                    "Pasang panel/dinding",
                    "Cat/finishing",
                ],
            ),
        ],
    ),
];
