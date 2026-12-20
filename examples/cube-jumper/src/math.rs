//! Auxiliares leves especificos de gameplay sobre `ps2::prelude` (`abs`, `sqrt`, `StackStr`, `fmt_time_*`).

use ps2::prelude::*;

/// Curva suave para entrada analogica: preserva controle fino perto do centro usando COP1 `sqrt`.
#[inline]
pub fn shape_stick(v: f32) -> f32 {
    let a = abs(v);
    let curved = a * sqrt(sqrt(a));
    if v < 0.0 { -curved } else { curved }
}

/// Formata tempo de recorde (`"--:--.-"` quando ainda nao ha tempo registrado).
pub fn fmt_record_tenths(secs: f32) -> StackStr<16> {
    if secs <= 0.0 {
        let mut out = StackStr::<16>::new();
        out.set("--:--.-");
        out
    } else {
        fmt_time_tenths(secs)
    }
}
