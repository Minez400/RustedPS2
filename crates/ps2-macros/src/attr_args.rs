//! Attribute-argument parser (`#[ps2::main(...)]`) and compile-time IRX/RPAK helpers.

use std::path::{Path, PathBuf};

use proc_macro::{TokenStream, TokenTree};

pub(crate) struct MainAttrConfig {
    pub resolution_expr: &'static str,
    pub depth_expr: &'static str,
    pub flicker_filter: bool,
    pub dither_expr: &'static str,
    pub boot_logo_expr: &'static str,
    pub audio: bool,
    pub clear_color_expr: String,
    pub debug_toggle_expr: &'static str,
}

impl Default for MainAttrConfig {
    fn default() -> Self {
        Self {
            resolution_expr: "::ps2::__rt::Resolution::Ntsc640x448",
            depth_expr: "::ps2::__rt::FramebufferDepth::Bit32",
            flicker_filter: false,
            dither_expr: "::core::option::Option::None",
            boot_logo_expr: "::core::option::Option::None",
            audio: false,
            clear_color_expr: "::core::option::Option::None".to_string(),
            debug_toggle_expr: "::core::option::Option::None",
        }
    }
}

pub(crate) fn map_resolution_expr(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "256x224" | "ntsc256x224" => Some("::ps2::__rt::Resolution::Ntsc256x224"),
        "320x224" | "ntsc320x224" => Some("::ps2::__rt::Resolution::Ntsc320x224"),
        "320x240" | "240p" | "ntsc320x240" => Some("::ps2::__rt::Resolution::Ntsc320x240"),
        "512x224" | "ntsc512x224" => Some("::ps2::__rt::Resolution::Ntsc512x224"),
        "512x448" | "ntsc512x448" => Some("::ps2::__rt::Resolution::Ntsc512x448"),
        "640x224" | "ntsc640x224" => Some("::ps2::__rt::Resolution::Ntsc640x224"),
        "640x448" | "480i" | "ntsc" | "ntsc640x448" => Some("::ps2::__rt::Resolution::Ntsc640x448"),
        "640x448p" | "480p" | "ntsc640x448progressive" => {
            Some("::ps2::__rt::Resolution::Ntsc640x448Progressive")
        }
        "640x480p" | "dtv480p640x480" => Some("::ps2::__rt::Resolution::Dtv480p640x480"),
        "720x480p" | "dtv480p720x480" => Some("::ps2::__rt::Resolution::Dtv480p720x480"),
        "320x256" | "pal320x256" => Some("::ps2::__rt::Resolution::Pal320x256"),
        "512x512" | "pal512x512" => Some("::ps2::__rt::Resolution::Pal512x512"),
        "640x256" | "pal640x256" => Some("::ps2::__rt::Resolution::Pal640x256"),
        "640x512" | "pal" | "pal640x512" => Some("::ps2::__rt::Resolution::Pal640x512"),
        "576p" | "640x576p" | "dtv576p" => Some("::ps2::__rt::Resolution::Dtv576p"),
        "720p" | "1280x720" | "640x360" | "640x720" | "dtv720p" => {
            Some("::ps2::__rt::Resolution::Dtv720p")
        }
        "1080i_640" | "640x540" | "dtv1080i640x540" => {
            Some("::ps2::__rt::Resolution::Dtv1080i640x540")
        }
        "1080i" | "1920x1080" | "960x540" | "dtv1080i" => {
            Some("::ps2::__rt::Resolution::Dtv1080i")
        }
        "vga" | "vga640" | "640x480" | "vga640x480" => {
            Some("::ps2::__rt::Resolution::Vga640x480")
        }
        "vga640_75" | "640x480@75" | "vga640x480_75" => {
            Some("::ps2::__rt::Resolution::Vga640x480_75")
        }
        "svga" | "800x600" | "vga800" | "vga800x600" => {
            Some("::ps2::__rt::Resolution::Vga800x600")
        }
        "xga" | "1024x768" | "640x768" | "vga640x768" => {
            Some("::ps2::__rt::Resolution::Vga640x768")
        }
        _ => None,
    }
}

pub(crate) fn unquote_lit(raw: &str) -> String {
    let t = raw.trim();
    // Raw string literal: `r"..."` or `r#"..."#`
    if let Some(after_r) = t.strip_prefix('r') {
        let hashes = after_r.bytes().take_while(|&b| b == b'#').count();
        let rest = &after_r[hashes..];
        if let Some(after_open) = rest.strip_prefix('"') {
            if after_open.len() > hashes {
                let tail_start = after_open.len() - 1 - hashes;
                let suffix = &after_open[tail_start..];
                if suffix.starts_with('"') && suffix[1..].bytes().all(|b| b == b'#') {
                    return after_open[..tail_start].to_string();
                }
            }
        }
    }
    // Regular Rust string literal `"..."` with escape handling.
    if let Some(inner) = t.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some('\'') => out.push('\''),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('0') => out.push('\0'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    } else {
        t.to_string()
    }
}

fn parse_bool_val(key: &str, raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        other => Err(format!(
            "#[ps2::main]: invalid boolean `{other}` for `{key}` (expected true/false)"
        )),
    }
}

fn split_attr_args(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut in_quotes = false;
    let mut escape = false;
    for (idx, ch) in raw.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escape = true,
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(&raw[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&raw[start..]);
    parts
}

fn parse_rgb_hex(raw: &str) -> Result<(u8, u8, u8), String> {
    let clean = raw.trim().replace('_', "");
    let hex = clean
        .strip_prefix("0x")
        .or_else(|| clean.strip_prefix("0X"))
        .or_else(|| clean.strip_prefix('#'))
        .unwrap_or(&clean);
    if hex.len() != 6 {
        return Err(format!(
            "#[ps2::main]: invalid clear_color `{raw}` (expected 6-digit hex like 0x0A1024)"
        ));
    }
    let v = u32::from_str_radix(hex, 16).map_err(|_| {
        format!("#[ps2::main]: invalid clear_color `{raw}` (expected 6-digit hex like 0x0A1024)")
    })?;
    Ok((((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8))
}

fn map_debug_toggle_expr(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let stripped = lower
        .strip_prefix("btn::")
        .or_else(|| lower.strip_prefix("padbuttons::"))
        .unwrap_or(&lower)
        .trim();
    match stripped {
        "none" | "off" | "false" => Some("::core::option::Option::None"),
        "cross" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Cross)"),
        "circle" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Circle)"),
        "square" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Square)"),
        "triangle" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Triangle)"),
        "up" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Up)"),
        "down" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Down)"),
        "left" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Left)"),
        "right" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Right)"),
        "select" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Select)"),
        "l3" => Some("::core::option::Option::Some(::ps2::__rt::Btn::L3)"),
        "r3" => Some("::core::option::Option::Some(::ps2::__rt::Btn::R3)"),
        "start" => Some("::core::option::Option::Some(::ps2::__rt::Btn::Start)"),
        "l1" => Some("::core::option::Option::Some(::ps2::__rt::Btn::L1)"),
        "r1" => Some("::core::option::Option::Some(::ps2::__rt::Btn::R1)"),
        "l2" => Some("::core::option::Option::Some(::ps2::__rt::Btn::L2)"),
        "r2" => Some("::core::option::Option::Some(::ps2::__rt::Btn::R2)"),
        _ => None,
    }
}

pub(crate) fn parse_main_attr_str(raw: &str) -> Result<MainAttrConfig, String> {
    let mut cfg = MainAttrConfig::default();
    for part in split_attr_args(raw) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            return Err(format!(
                "#[ps2::main]: expected `key = value`, found `{trimmed}`"
            ));
        };
        let key = k.trim();
        let val = unquote_lit(v);
        match key {
            "resolution" | "res" => {
                cfg.resolution_expr = map_resolution_expr(&val).ok_or_else(|| {
                    format!("#[ps2::main]: unknown resolution `{val}`")
                })?;
            }
            "depth" | "bpp" => {
                cfg.depth_expr = match val.trim().to_ascii_lowercase().as_str() {
                    "16" | "bit16" | "16bit" => "::ps2::__rt::FramebufferDepth::Bit16",
                    "32" | "bit32" | "32bit" => "::ps2::__rt::FramebufferDepth::Bit32",
                    other => {
                        return Err(format!(
                            "#[ps2::main]: invalid depth `{other}` (expected 16 or 32)"
                        ));
                    }
                };
            }
            "flicker_filter" | "flicker" => {
                cfg.flicker_filter = parse_bool_val(key, &val)?;
            }
            "dither" => {
                cfg.dither_expr = if parse_bool_val(key, &val)? {
                    "::core::option::Option::Some(true)"
                } else {
                    "::core::option::Option::Some(false)"
                };
            }
            "boot_logo" | "logo" | "show_logo" => {
                cfg.boot_logo_expr = if parse_bool_val(key, &val)? {
                    "::core::option::Option::Some(true)"
                } else {
                    "::core::option::Option::Some(false)"
                };
            }
            "audio" | "synth" => {
                cfg.audio = parse_bool_val(key, &val)?;
            }
            "clear_color" | "bg" => {
                let (r, g, b) = parse_rgb_hex(&val)?;
                cfg.clear_color_expr = format!(
                    "::core::option::Option::Some(::ps2::__rt::Rgba32::new({r}, {g}, {b}, 0x80))"
                );
            }
            "debug_toggle" | "debug" => {
                cfg.debug_toggle_expr = map_debug_toggle_expr(&val).ok_or_else(|| {
                    format!(
                        "#[ps2::main]: invalid debug_toggle `{val}` (expected any Btn variant like select, l3, r3, start, triangle, cross, up, ..., or none)"
                    )
                })?;
            }
            other => {
                return Err(format!(
                    "#[ps2::main]: unknown option `{other}` (supported: resolution, depth, flicker_filter, dither, boot_logo, audio, clear_color, debug_toggle)"
                ));
            }
        }
    }
    Ok(cfg)
}

pub(crate) fn parse_main_attr(attr: TokenStream) -> Result<MainAttrConfig, String> {
    let raw = attr.to_string();
    if raw.trim().is_empty() {
        return Ok(MainAttrConfig::default());
    }
    parse_main_attr_str(&raw)
}

pub(crate) fn parse_optional_dir_arg(input: TokenStream, default_dir: &str) -> String {
    for tt in input {
        if let TokenTree::Literal(lit) = tt {
            let s = unquote_lit(&lit.to_string());
            if !s.is_empty() {
                return s;
            }
        }
    }
    default_dir.to_string()
}

pub(crate) fn find_cooked_rpak(manifest_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = manifest_dir {
        let local = dir.join("target/cooked/data.rpak");
        if std::fs::metadata(&local)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
        {
            return Some(local);
        }
    }
    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from) {
        let candidate = target_dir.join("cooked/data.rpak");
        if std::fs::metadata(&candidate)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
        {
            return Some(candidate);
        }
    }
    None
}

pub(crate) fn find_audio_irx(manifest_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = manifest_dir {
        for rel in ["irx/rps2-audio.irx", "irx/RPS2-AUDIO.IRX"] {
            let p = dir.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(env_dir) = std::env::var_os("RUSTEDPS2_IRX_DIR").map(PathBuf::from) {
        for rel in ["rps2-audio.irx", "native/rps2-audio.irx", "RPS2-AUDIO.IRX"] {
            let p = env_dir.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../toolchains/irx/native/rps2-audio.irx");
    sdk.is_file().then_some(sdk)
}

pub(crate) fn clean_path_str(path: &Path) -> String {
    let clean = path.to_string_lossy();
    if let Some(unc) = clean.strip_prefix(r"\\?\UNC\") {
        format!("//{}", unc.replace('\\', "/"))
    } else {
        clean.strip_prefix(r"\\?\").unwrap_or(&clean).replace('\\', "/")
    }
}

pub(crate) fn aligned_include_bytes_expr(clean_path: &str) -> String {
    format!(
        "{{ #[repr(C, align(16))] struct __Rps2AlignedIrx<T: ?Sized>(T); const __DATA: &__Rps2AlignedIrx<[u8]> = &__Rps2AlignedIrx(*include_bytes!({clean_path:?})); &__DATA.0 }}"
    )
}

pub(crate) fn find_irx_in_dirs(dir_rel: &str, names: &[&str]) -> Option<PathBuf> {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let project_irx_dir = manifest_dir.join(dir_rel);
    let env_irx_dir = std::env::var_os("RUSTEDPS2_IRX_DIR").map(PathBuf::from);
    let sdk_irx_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../toolchains/irx");
    let sdk_native_dir = sdk_irx_dir.join("native");

    names
        .iter()
        .map(|n| project_irx_dir.join(n))
        .find(|p| p.is_file())
        .or_else(|| {
            env_irx_dir.as_ref().and_then(|d| {
                names
                    .iter()
                    .flat_map(|n| [d.join(n), d.join("native").join(n)])
                    .find(|p| p.is_file())
            })
        })
        .or_else(|| names.iter().map(|n| sdk_native_dir.join(n)).find(|p| p.is_file()))
        .or_else(|| names.iter().map(|n| sdk_irx_dir.join(n)).find(|p| p.is_file()))
}

pub(crate) fn build_irx_bundle_tokens(
    dir_rel: &str,
    struct_path: &str,
    slots: &[(&str, &[&str])],
) -> String {
    let mut code = format!("{struct_path} {{\n");
    for &(field, names) in slots {
        if let Some(path) = find_irx_in_dirs(dir_rel, names) {
            let clean = clean_path_str(&path);
            let expr = aligned_include_bytes_expr(&clean);
            code.push_str(&format!(
                "    {field}: ::core::option::Option::Some({expr}),\n"
            ));
        } else {
            code.push_str(&format!("    {field}: ::core::option::Option::None,\n"));
        }
    }
    code.push('}');
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_main_attr_supports_audio_and_resolution() {
        let cfg = parse_main_attr_str("resolution = \"640x448\", audio = true, boot_logo = false")
            .expect("valid attrs");
        assert!(cfg.audio);
        assert_eq!(cfg.resolution_expr, "::ps2::__rt::Resolution::Ntsc640x448");
        assert_eq!(cfg.boot_logo_expr, "::core::option::Option::Some(false)");

        let def = parse_main_attr_str("").expect("default attrs");
        assert!(!def.audio);
    }
}
