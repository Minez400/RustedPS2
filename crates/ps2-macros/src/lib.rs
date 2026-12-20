//! Zero-dependency procedural macros for ergonomic PlayStation 2 Rust authoring.

mod attr_args;

use std::path::PathBuf;

use proc_macro::{TokenStream, TokenTree};

use crate::attr_args::{
    aligned_include_bytes_expr, build_irx_bundle_tokens, clean_path_str, find_audio_irx,
    find_cooked_rpak, find_irx_in_dirs, parse_main_attr, parse_optional_dir_arg,
};

fn find_ident_after_keyword(tokens: &TokenStream, keyword: &str) -> Option<String> {
    let mut expect_ident = false;
    for tt in tokens.clone() {
        match tt {
            TokenTree::Ident(id) => {
                if expect_ident {
                    return Some(id.to_string());
                }
                if id.to_string() == keyword {
                    expect_ident = true;
                }
            }
            TokenTree::Group(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {
                expect_ident = false;
            }
        }
    }
    None
}

/// Marks the PlayStation 2 entry function, automatically wiring:
/// - `#![no_std]` bare-metal `#[panic_handler]` on PS2 MIPS builds
/// - Optional video boot settings via `#[ps2::main(resolution = "640x448p", depth = 16, flicker_filter = false)]`
/// - Zero-`build.rs` 16-byte aligned embedding of `target/cooked/data.rpak` when present
#[proc_macro_attribute]
pub fn main(attr: TokenStream, item: TokenStream) -> TokenStream {
    let fn_name = find_ident_after_keyword(&item, "fn").unwrap_or_else(|| "main".to_string());

    let cfg = match parse_main_attr(attr) {
        Ok(cfg) => cfg,
        Err(msg) => {
            return format!("::core::compile_error!({msg:?});")
                .parse()
                .expect("compile_error token stream");
        }
    };
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    let rpak_glue = match find_cooked_rpak(manifest_dir.as_deref()) {
        Some(path) => {
            let clean = clean_path_str(&path);
            format!(
                r#"
    #[repr(C, align(16))]
    struct __RustedPs2AlignedRpak<T: ?Sized>(T);
    static __RUSTEDPS2_RPAK_DATA: &__RustedPs2AlignedRpak<[u8]> =
        &__RustedPs2AlignedRpak(*include_bytes!({clean:?}));
    let __rustedps2_rpak: Option<&'static [u8]> = Some(&__RUSTEDPS2_RPAK_DATA.0);
"#
            )
        }
        None => "let __rustedps2_rpak: Option<&'static [u8]> = None;".to_string(),
    };

    let audio_glue = if cfg.audio {
        match find_audio_irx(manifest_dir.as_deref()) {
            Some(path) => {
                let clean = clean_path_str(&path);
                format!(
                    r#"
    #[repr(C, align(16))]
    struct __RustedPs2AlignedAudioIrx<T: ?Sized>(T);
    static __RUSTEDPS2_AUDIO_IRX: &__RustedPs2AlignedAudioIrx<[u8]> =
        &__RustedPs2AlignedAudioIrx(*include_bytes!({clean:?}));
    let __rustedps2_audio_irx: Option<&'static [u8]> = Some(&__RUSTEDPS2_AUDIO_IRX.0);
"#
                )
            }
            None => {
                let msg = "#[ps2::main(audio = true)] could not locate `rps2-audio.irx` in `<project>/irx/`, `$RUSTEDPS2_IRX_DIR`, or SDK `toolchains/irx/native/rps2-audio.irx`. Run `rps2 build-irx iop/rps2-audio` or place `irx/rps2-audio.irx` in your project.";
                return format!("::core::compile_error!({msg:?});")
                    .parse()
                    .expect("compile_error token stream");
            }
        }
    } else {
        "let __rustedps2_audio_irx: Option<&'static [u8]> = None;".to_string()
    };

    let res_expr = cfg.resolution_expr;
    let depth_expr = cfg.depth_expr;
    let flicker = cfg.flicker_filter;
    let dither_expr = cfg.dither_expr;
    let boot_logo_expr = cfg.boot_logo_expr;
    let clear_color_expr = cfg.clear_color_expr;
    let debug_toggle_expr = cfg.debug_toggle_expr;

    // Adapter accepts both `fn main()` and `fn main() -> !` while rejecting invalid return types.
    let glue = format!(
        r#"
const _: Option<&str> = ::core::option_env!("RUSTEDPS2_PROJECT_SIG");

#[allow(unreachable_code, clippy::diverging_sub_expression)]
fn __rustedps2_entry_{fn_name}() {{
    let _: () = {fn_name}();
}}

#[cfg(all(target_arch = "mips", not(test)))]
#[panic_handler]
fn __rustedps2_panic_handler(info: &::core::panic::PanicInfo<'_>) -> ! {{
    ::ps2::__rt::panic_handler(info)
}}

#[cfg(not(target_arch = "mips"))]
const _: fn() = __rustedps2_entry_{fn_name};

#[cfg(target_arch = "mips")]
#[unsafe(no_mangle)]
pub extern "C" fn ps2_main() -> ! {{
    {rpak_glue}
    {audio_glue}
    let __rustedps2_boot = ::ps2::__rt::ProjectBootConfig {{
        resolution: {res_expr},
        depth: {depth_expr},
        flicker_filter: {flicker},
        dither: {dither_expr},
        rpak: __rustedps2_rpak,
        boot_logo: {boot_logo_expr},
        audio_irx: __rustedps2_audio_irx,
        clear_color: {clear_color_expr},
        debug_toggle: {debug_toggle_expr},
    }};
    ::ps2::__rt::boot_and_run_with_config(__rustedps2_boot, __rustedps2_entry_{fn_name})
}}
"#
    );

    // Preserve original `item` spans so diagnostics inside `main()` point to exact user source lines.
    let mut out = item;
    let parsed_glue: TokenStream = glue.parse().expect("generated #[ps2::main] glue must parse");
    out.extend(parsed_glue);
    out
}

/// Embeds optional USB Mass Storage `.irx` modules from `<manifest_dir>/<dir>` (default `"irx"`)
/// into a `ps2::fs::UsbIrxBundle<'static>` at compile time without requiring a `build.rs`.
#[proc_macro]
pub fn embed_usb_irx(input: TokenStream) -> TokenStream {
    let dir = parse_optional_dir_arg(input, "irx");
    let code = build_irx_bundle_tokens(
        &dir,
        "::ps2::fs::UsbIrxBundle",
        &[
            ("usbd", &["usbd.irx", "USBD.IRX"]),
            ("usbhdfsd", &["usbhdfsd.irx", "USBHDFSD.IRX"]),
            ("bdm", &["bdm.irx", "BDM.IRX"]),
            ("bdmfs_fatfs", &["bdmfs_fatfs.irx", "BDMFS_FATFS.IRX"]),
            ("usbmass_bd", &["usbmass_bd.irx", "USBMASS_BD.IRX"]),
        ],
    );
    code.parse().expect("embed_usb_irx tokens must parse")
}

/// Embeds optional Internal HDD / PFS / CDFS `.irx` modules from `<manifest_dir>/<dir>` (default `"irx"`)
/// into a `ps2::fs::HddIrxBundle<'static>` at compile time without requiring a `build.rs`.
#[proc_macro]
pub fn embed_hdd_irx(input: TokenStream) -> TokenStream {
    let dir = parse_optional_dir_arg(input, "irx");
    let code = build_irx_bundle_tokens(
        &dir,
        "::ps2::fs::HddIrxBundle",
        &[
            ("iomanx", &["iomanX.irx", "IOMANX.IRX"]),
            ("filexio", &["fileXio.irx", "FILEXIO.IRX"]),
            ("ps2dev9", &["ps2dev9.irx", "dev9.irx", "PS2DEV9.IRX"]),
            ("ps2atad", &["ps2atad.irx", "atad.irx", "PS2ATAD.IRX"]),
            ("ps2hdd", &["ps2hdd.irx", "ps2hdd-osd.irx", "PS2HDD.IRX"]),
            ("ps2fs", &["ps2fs.irx", "pfs.irx", "PS2FS.IRX"]),
            ("cdfs", &["cdfs.irx", "CDFS.IRX"]),
        ],
    );
    code.parse().expect("embed_hdd_irx tokens must parse")
}

/// Embeds PS2 network `.irx` modules into a `ps2::net::NetIrxBundle<'static>` at compile time
/// without requiring a `build.rs`. Includes RustedPS2's native pure-Rust `rps2-dev9.irx` +
/// `rps2-smap.irx` (preferred at runtime) alongside fallback modules if present.
#[proc_macro]
pub fn embed_net_irx(input: TokenStream) -> TokenStream {
    let dir = parse_optional_dir_arg(input, "irx");
    let code = build_irx_bundle_tokens(
        &dir,
        "::ps2::net::NetIrxBundle",
        &[
            ("rps2_dev9", &["rps2-dev9.irx", "RPS2-DEV9.IRX"]),
            ("rps2_smap", &["rps2-smap.irx", "RPS2-SMAP.IRX"]),
            ("ps2dev9", &["ps2dev9.irx", "dev9.irx", "PS2DEV9.IRX"]),
            ("netman", &["netman.irx", "NETMAN.IRX"]),
            ("smap", &["smap.irx", "ps2smap.irx", "SMAP.IRX"]),
            ("ps2ip", &["ps2ip-nm.irx", "ps2ip.irx", "PS2IP-NM.IRX", "PS2IP.IRX"]),
            ("ps2ips", &["rps2-ips.irx", "RPS2-IPS.IRX", "ps2ips.irx", "PS2IPS.IRX"]),
        ],
    );
    code.parse().expect("embed_net_irx tokens must parse")
}

/// Embeds ONLY RustedPS2's native pure-Rust network IRXs (`rps2-dev9.irx` + `rps2-smap.irx`, ~11.6 KB total)
/// for zero external network IRX footprint.
#[proc_macro]
pub fn embed_native_net_irx(input: TokenStream) -> TokenStream {
    let dir = parse_optional_dir_arg(input, "irx");
    let code = build_irx_bundle_tokens(
        &dir,
        "::ps2::net::NetIrxBundle",
        &[
            ("rps2_dev9", &["rps2-dev9.irx", "RPS2-DEV9.IRX"]),
            ("rps2_smap", &["rps2-smap.irx", "RPS2-SMAP.IRX"]),
            ("ps2dev9", &[]),
            ("netman", &[]),
            ("smap", &[]),
            ("ps2ip", &[]),
            ("ps2ips", &[]),
        ],
    );
    code.parse().expect("embed_native_net_irx tokens must parse")
}

/// Embeds RustedPS2's native pure-Rust `rps2-audio.irx` SPU2 audio driver as a 16-byte aligned
/// `Option<&'static [u8]>` (resolving `<project>/irx/`, `$RUSTEDPS2_IRX_DIR`, or bundled SDK IRXs).
#[proc_macro]
pub fn embed_audio_irx(input: TokenStream) -> TokenStream {
    let dir = parse_optional_dir_arg(input, "irx");
    let code = match find_irx_in_dirs(&dir, &["rps2-audio.irx", "RPS2-AUDIO.IRX"]) {
        Some(path) => {
            let clean = clean_path_str(&path);
            let expr = aligned_include_bytes_expr(&clean);
            format!("::core::option::Option::Some({expr})")
        }
        None => "::core::option::Option::None".to_string(),
    };
    code.parse().expect("embed_audio_irx tokens must parse")
}

/// Embeds all 7 native pure-Rust RustedPS2 IOP drivers (`rps2-core`, `rps2-audio`,
/// `rps2-dev9`, `rps2-smap`, `rps2-ips`, `rps2-ata`, `rps2-usb`) into a 16-byte aligned
/// `ps2::system::CoreIrxBundle<'static>`.
#[proc_macro]
pub fn embed_core_irx(input: TokenStream) -> TokenStream {
    let dir = parse_optional_dir_arg(input, "irx");
    let code = build_irx_bundle_tokens(
        &dir,
        "::ps2::system::CoreIrxBundle",
        &[
            ("rps2_core", &["rps2-core.irx", "RPS2-CORE.IRX"]),
            ("rps2_audio", &["rps2-audio.irx", "RPS2-AUDIO.IRX"]),
            ("rps2_dev9", &["rps2-dev9.irx", "RPS2-DEV9.IRX"]),
            ("rps2_smap", &["rps2-smap.irx", "RPS2-SMAP.IRX"]),
            ("rps2_ips", &["rps2-ips.irx", "RPS2-IPS.IRX"]),
            ("rps2_ata", &["rps2-ata.irx", "RPS2-ATA.IRX"]),
            ("rps2_usb", &["rps2-usb.irx", "RPS2-USB.IRX"]),
        ],
    );
    code.parse().expect("embed_core_irx tokens must parse")
}

#[cfg(test)]
mod tests {
    use crate::attr_args::{map_resolution_expr, parse_main_attr_str};

    #[test]
    fn map_resolution_expr_recognizes_sdtv_edtv_hdtv_and_vga_aliases() {
        let cases = [
            ("240p", "::ps2::__rt::Resolution::Ntsc320x240"),
            ("320x224", "::ps2::__rt::Resolution::Ntsc320x224"),
            ("512x448", "::ps2::__rt::Resolution::Ntsc512x448"),
            ("480i", "::ps2::__rt::Resolution::Ntsc640x448"),
            ("640x448", "::ps2::__rt::Resolution::Ntsc640x448"),
            ("480p", "::ps2::__rt::Resolution::Ntsc640x448Progressive"),
            ("640x480p", "::ps2::__rt::Resolution::Dtv480p640x480"),
            ("720x480p", "::ps2::__rt::Resolution::Dtv480p720x480"),
            ("pal", "::ps2::__rt::Resolution::Pal640x512"),
            ("576p", "::ps2::__rt::Resolution::Dtv576p"),
            ("720p", "::ps2::__rt::Resolution::Dtv720p"),
            ("1080i", "::ps2::__rt::Resolution::Dtv1080i"),
            ("vga", "::ps2::__rt::Resolution::Vga640x480"),
            ("800x600", "::ps2::__rt::Resolution::Vga800x600"),
        ];
        for (alias, expected) in cases {
            assert_eq!(map_resolution_expr(alias), Some(expected), "alias `{alias}`");
        }
        assert_eq!(map_resolution_expr("4k_invalid"), None);
    }

    #[test]
    fn parse_main_attr_handles_defaults_and_overrides() {
        let def = parse_main_attr_str("").expect("empty attr uses defaults");
        assert_eq!(def.resolution_expr, "::ps2::__rt::Resolution::Ntsc640x448");
        assert_eq!(def.depth_expr, "::ps2::__rt::FramebufferDepth::Bit32");
        assert!(!def.flicker_filter);
        assert!(!def.audio);

        let custom = parse_main_attr_str(
            r#"resolution = "720p", depth = 16, flicker_filter = true, dither = false, audio = true, clear_color = 0x0A1024, debug_toggle = "Btn::Triangle""#,
        )
        .expect("valid overrides parse");
        assert_eq!(custom.resolution_expr, "::ps2::__rt::Resolution::Dtv720p");
        assert_eq!(custom.depth_expr, "::ps2::__rt::FramebufferDepth::Bit16");
        assert!(custom.flicker_filter);
        assert_eq!(custom.dither_expr, "::core::option::Option::Some(false)");
        assert!(custom.audio);
        assert_eq!(
            custom.clear_color_expr,
            "::core::option::Option::Some(::ps2::__rt::Rgba32::new(10, 16, 36, 0x80))"
        );
        assert_eq!(
            custom.debug_toggle_expr,
            "::core::option::Option::Some(::ps2::__rt::Btn::Triangle)"
        );
        assert!(crate::attr_args::find_audio_irx(None).is_some());

        // Typos / invalid values fail fast with diagnostic error messages instead of silent fallback.
        assert!(parse_main_attr_str(r#"unknown = "foo""#).is_err());
        assert!(parse_main_attr_str(r#"resolution = "nope""#).is_err());
        assert!(parse_main_attr_str(r#"depth = 99"#).is_err());
        assert!(parse_main_attr_str(r#"dither = maybe"#).is_err());
        assert!(parse_main_attr_str(r#"audio = maybe"#).is_err());
        assert!(parse_main_attr_str(r#"clear_color = 0x123"#).is_err());
        assert!(parse_main_attr_str(r#"debug_toggle = "banana""#).is_err());
    }
}
