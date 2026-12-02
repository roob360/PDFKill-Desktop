//! Pintasan huruf alat Engineering yang bisa diubah pemilik (disimpan di Pengaturan komputer ini).
//! Bawaannya sama dengan `SHORTCUTS` di `app_extra.rs`.

use eframe::egui::Key;

use crate::measure::Tool;
use crate::ribbon::Settings;
use crate::takeoff::DimKind;

/// (kunci simpanan, nama di dialog, huruf bawaan, alat)
pub const TOOLS: [(&str, &str, Key, Tool); 12] = [
    ("select", "Pilih", Key::V, Tool::Select),
    ("calibrate", "Kalibrasi", Key::S, Tool::Calibrate),
    ("count", "Hitung", Key::C, Tool::Count),
    ("linear", "Garis", Key::L, Tool::Linear),
    ("area", "Luas", Key::A, Tool::Area),
    ("segment", "Ruas", Key::G, Tool::Segment),
    ("circle", "Lingkaran", Key::O, Tool::Circle),
    ("arc", "Busur", Key::B, Tool::Arc),
    (
        "distance",
        "Jarak",
        Key::M,
        Tool::Dimension(DimKind::Distance),
    ),
    (
        "radius",
        "Jari-jari",
        Key::J,
        Tool::Dimension(DimKind::Radius),
    ),
    (
        "diameter",
        "Diameter",
        Key::I,
        Tool::Dimension(DimKind::Diameter),
    ),
    ("angle", "Sudut", Key::N, Tool::Dimension(DimKind::Angle)),
];

/// Huruf yang dipakai alat nomor `index`: pilihan pemilik, atau bawaan.
pub fn key_of(settings: &Settings, index: usize) -> Key {
    let (id, _, default, _) = TOOLS[index];
    settings
        .tool_keys
        .get(id)
        .and_then(|name| Key::from_name(name))
        .unwrap_or(default)
}

/// Pasangan (huruf, alat) yang berlaku sekarang.
pub fn bindings(settings: &Settings) -> Vec<(Key, Tool)> {
    (0..TOOLS.len())
        .map(|i| (key_of(settings, i), TOOLS[i].3))
        .collect()
}

/// Pasang `key` ke alat nomor `index`. Galat berbahasa awam bila huruf bukan A sampai Z atau
/// sudah dipakai alat lain.
pub fn assign(settings: &mut Settings, index: usize, key: Key) -> Result<(), String> {
    if !key.name().chars().all(|c| c.is_ascii_uppercase()) || key.name().len() != 1 {
        return Err("Pakai satu huruf A sampai Z".into());
    }
    if let Some(other) = (0..TOOLS.len()).find(|&i| i != index && key_of(settings, i) == key) {
        return Err(format!(
            "Huruf {} sudah dipakai alat {}",
            key.name(),
            TOOLS[other].1
        ));
    }
    settings
        .tool_keys
        .insert(TOOLS[index].0.into(), key.name().into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_unique_and_assign_rejects_clashes() {
        let mut settings = Settings::default();
        let keys: Vec<Key> = (0..TOOLS.len()).map(|i| key_of(&settings, i)).collect();
        for (i, k) in keys.iter().enumerate() {
            assert!(!keys[..i].contains(k), "huruf kembar {k:?}");
        }
        assert!(assign(&mut settings, 2, Key::L).is_err(), "L dipakai Garis");
        assert!(assign(&mut settings, 2, Key::Num1).is_err());
        assert!(assign(&mut settings, 2, Key::H).is_ok());
        assert_eq!(key_of(&settings, 2), Key::H);
        // Huruf lama Hitung bebas dipakai alat lain.
        assert!(assign(&mut settings, 0, Key::C).is_ok());
    }
}
