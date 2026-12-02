//! Satu tempat untuk lama gerak, dan "kurangi gerak" (bawaan mengikuti Windows).

use eframe::egui;

/// Detik; menu, dialog, tab, dan ribbon (167 ms menurut PANDUAN-DESAIN). Panel 250 ms belum bisa
/// dibedakan: egui hanya punya satu `animation_time`.
const NORMAL: f32 = 0.167;

/// Pengaturan animasi Windows; `true` bila pengguna mematikannya.
#[cfg(windows)]
fn windows_reduces_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled: i32 = 1;
    // SAFETY: untuk SPI_GETCLIENTAREAANIMATION, Windows menulis satu BOOL (i32) ke penunjuk
    // yang diberikan; `enabled` hidup sepanjang panggilan.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    ok != 0 && enabled == 0
}

#[cfg(not(windows))]
fn windows_reduces_motion() -> bool {
    false
}

/// `None` = ikuti Windows.
pub fn apply(ctx: &egui::Context, reduce: Option<bool>) {
    let reduced = reduce.unwrap_or_else(windows_reduces_motion);
    let time = if reduced { 0.0 } else { NORMAL };
    ctx.all_styles_mut(|style| style.animation_time = time);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduce_motion_stops_animation() {
        let ctx = egui::Context::default();
        apply(&ctx, Some(true));
        assert_eq!(ctx.global_style().animation_time, 0.0);
        apply(&ctx, Some(false));
        assert_eq!(ctx.global_style().animation_time, NORMAL);
    }
}
