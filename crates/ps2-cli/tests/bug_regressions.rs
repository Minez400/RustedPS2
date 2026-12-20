use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ps2_cli::builder::{parse_package_name_from_cargo_toml, parse_ps2_metadata_from_cargo_toml};
use ps2_cli::cook_cmd::run_cook_tex;
use ps2_cli::scaffold::{scaffold_project, ProjectTemplate};

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rustedps2_cli_bugs_{tag}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn scaffold_writes_standalone_workspace_without_build_rs_or_rps2_toml() {
    let dir = temp_test_dir("ws");
    let proj_dir = dir.join("nested_game");
    let manifest =
        scaffold_project(&proj_dir, ProjectTemplate::Game3d, None).expect("scaffold game");
    let cargo_toml = fs::read_to_string(&manifest).expect("read Cargo.toml");
    assert!(
        cargo_toml.contains("[workspace]"),
        "scaffolded Cargo.toml must declare standalone [workspace] so parent workspaces never hijack it:\n{cargo_toml}"
    );
    assert!(
        cargo_toml.contains("[package.metadata.ps2]"),
        "scaffolded Cargo.toml must declare [package.metadata.ps2]:\n{cargo_toml}"
    );
    assert!(
        !proj_dir.join("build.rs").exists(),
        "scaffolded projects must not require boilerplate build.rs"
    );
    assert!(
        !proj_dir.join("rps2.toml").exists(),
        "scaffolded projects must not generate legacy rps2.toml"
    );
    assert!(
        !proj_dir.join("scenes").exists(),
        "scaffolded projects must not generate legacy scenes/ directory"
    );
    let ini = fs::read_to_string(proj_dir.join("rustedps2.ini")).expect("scaffold rustedps2.ini");
    assert!(
        ini.contains("show_logo=true"),
        "scaffolded project must include rustedps2.ini with show_logo=true:\n{ini}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scaffold_sanitizes_leading_dash_digits_and_rust_keywords() {
    let root = temp_test_dir("names");
    for raw in ["-type", "match", "123-game", "--"] {
        let proj_dir = root.join(raw);
        let manifest = scaffold_project(&proj_dir, ProjectTemplate::HomebrewApp, None)
            .expect("scaffold odd dir name");
        let cargo_toml = fs::read_to_string(&manifest).expect("read Cargo.toml");
        let pkg = parse_package_name_from_cargo_toml(&cargo_toml)
            .expect("valid package name parsed from Cargo.toml");
        assert!(
            !pkg.is_empty()
                && !pkg.starts_with('-')
                && !pkg.starts_with(|c: char| c.is_ascii_digit())
                && !matches!(pkg.as_str(), "type" | "match" | "loop" | "mod" | "fn" | "use"),
            "invalid sanitized crate name `{pkg}` for `{raw}`"
        );
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cook_tex_creates_missing_output_parent_directory() {
    let dir = temp_test_dir("cook_dir");
    let tga_path = dir.join("tiny.tga");
    // Uncompressed 2x2 32-bit TGA (18-byte header + 16 bytes BGRA)
    let mut tga = vec![
        0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 32, 0x20,
    ];
    tga.extend_from_slice(&[255u8; 16]);
    fs::write(&tga_path, &tga).expect("write tiny.tga");

    let out = dir.join("missing/nested/tex.ps2tex");
    let msg = run_cook_tex(&tga_path, &out, "psmct32").expect("cook_tex creates parent dir");
    assert!(out.is_file(), "cooked output must exist: {msg}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parse_package_name_ignores_inline_toml_comment() {
    let tricky = "[package]\nname = \"my_app\" # note = \"wrong\"\nversion = \"0.1.0\"\n";
    assert_eq!(
        parse_package_name_from_cargo_toml(tricky).as_deref(),
        Some("my_app")
    );
    let hash_inside = "[package]\nname = \"foo#bar\" # trailing\n";
    assert_eq!(
        parse_package_name_from_cargo_toml(hash_inside).as_deref(),
        Some("foo#bar")
    );
}

#[test]
fn scaffold_templates_configure_boot_via_ps2_main_and_parse_cargo_metadata() {
    let dir = temp_test_dir("clean_templates");
    let g3d = dir.join("my_3d_game");
    scaffold_project(&g3d, ProjectTemplate::Game3d, None).expect("scaffold game3d");
    let main3d = fs::read_to_string(g3d.join("src/main.rs")).unwrap();
    assert!(
        main3d.contains("#[ps2::main")
            && main3d.contains("draw_scene()")
            && main3d.contains("Entity::cube(")
            && main3d.contains(".update(")
            && !main3d.contains("rotate_entity("),
        "Game3d template must boot via #[ps2::main] and use fluent Entity/update APIs:\n{main3d}"
    );
    let vscode3d = fs::read_to_string(g3d.join(".vscode/settings.json")).unwrap();
    assert!(
        vscode3d.contains("json-target-spec") && vscode3d.contains("compiler-builtins-mem"),
        ".vscode/settings.json must include nightly PS2 rust-analyzer flags:\n{vscode3d}"
    );
    assert!(!g3d.join("build.rs").exists() && !g3d.join("rps2.toml").exists());

    let g2d = dir.join("my_2d_game");
    scaffold_project(&g2d, ProjectTemplate::Game2d, None).expect("scaffold game2d");
    let main2d = fs::read_to_string(g2d.join("src/main.rs")).unwrap();
    assert!(
        main2d.contains("#[ps2::main(resolution = \"320x224\", depth = 16,")
            && main2d.contains("Draw::batch("),
        "Game2d template must declare 320x224 16-bit boot in #[ps2::main(...)] and use Draw::batch:\n{main2d}"
    );

    let meta_toml = r#"
[package]
name = "file-manager"
version = "0.1.0"

[package.metadata.ps2]
title_id = "SLUS_999.05"
host_files = "test_files" # copied next to ELF
"#;
    let meta = parse_ps2_metadata_from_cargo_toml(meta_toml);
    assert_eq!(meta.title_id.as_deref(), Some("SLUS_999.05"));
    assert_eq!(meta.host_files.as_deref(), Some("test_files"));

    let _ = fs::remove_dir_all(&dir);
}

fn minimal_valid_r5900_elf() -> Vec<u8> {
    let ehdr_size: usize = 52;
    let phdr_size: usize = 32;
    let code_offset: u32 = (ehdr_size + phdr_size) as u32;
    let words: [u32; 2] = [0x03E0_0008, 0x0000_0000]; // jr $ra; nop
    let code_size: u32 = (words.len() * 4) as u32;
    let vaddr: u32 = 0x0010_0000;
    let mut buf = Vec::with_capacity(code_offset as usize + code_size as usize);
    buf.extend_from_slice(&[0x7F, b'E', b'L', b'F', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    buf.extend_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    buf.extend_from_slice(&8u16.to_le_bytes()); // EM_MIPS
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(&vaddr.to_le_bytes());
    buf.extend_from_slice(&(ehdr_size as u32).to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(ehdr_size as u16).to_le_bytes());
    buf.extend_from_slice(&(phdr_size as u16).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    buf.extend_from_slice(&code_offset.to_le_bytes());
    buf.extend_from_slice(&vaddr.to_le_bytes());
    buf.extend_from_slice(&vaddr.to_le_bytes());
    buf.extend_from_slice(&code_size.to_le_bytes());
    buf.extend_from_slice(&code_size.to_le_bytes());
    buf.extend_from_slice(&5u32.to_le_bytes()); // PF_R | PF_X
    buf.extend_from_slice(&16u32.to_le_bytes());
    for w in words {
        buf.extend_from_slice(&w.to_le_bytes());
    }
    buf
}

#[test]
fn run_iso_with_options_honors_title_id_volume_id_pal_and_data_rpak() {
    use ps2_cli::cook_cmd::{run_iso_with_options, IsoExportOptions};
    use ps2_cooker::iso::extract_iso_root_file;

    let dir = temp_test_dir("iso_opts");
    let elf_path = dir.join("target/my_game.elf");
    let bad_elf_path = dir.join("target/bad.elf");
    let rpak_path = dir.join("target/cooked/data.rpak");
    let iso_path = dir.join("target/my_game.iso");
    fs::create_dir_all(elf_path.parent().unwrap()).unwrap();
    fs::create_dir_all(rpak_path.parent().unwrap()).unwrap();

    let valid_elf = minimal_valid_r5900_elf();
    let fake_rpak = vec![b'R', b'P', b'A', b'K', 1, 2, 3, 4];
    fs::write(&elf_path, &valid_elf).unwrap();
    fs::write(&bad_elf_path, b"not an elf").unwrap();
    fs::write(&rpak_path, &fake_rpak).unwrap();

    // Corrupt ELFs must be rejected before generating an unbootable ISO.
    assert!(run_iso_with_options(&bad_elf_path, &iso_path, "ntsc", &[], IsoExportOptions::default()).is_err());

    let msg = run_iso_with_options(
        &elf_path,
        &iso_path,
        "pal",
        std::slice::from_ref(&rpak_path),
        IsoExportOptions {
            boot_elf_name: Some("SLUS_999.00"),
            volume_id: Some("My Studio Game"),
        },
    )
    .expect("export iso");
    assert!(msg.contains("SLUS_999.00") && msg.contains("PAL"));

    let iso = fs::read(&iso_path).unwrap();
    // Includes 150-sector ECMA-119 post-gap.
    assert!(iso.len() >= (21 + 3 + 150) * 2048);
    let pvd = &iso[16 * 2048..17 * 2048];
    assert!(
        pvd[40..72].starts_with(b"MY_STUDIO_GAME"),
        "PVD volume ID must come from Studio project name: {:?}",
        String::from_utf8_lossy(&pvd[40..72])
    );
    let cnf = String::from_utf8_lossy(extract_iso_root_file(&iso, "SYSTEM.CNF;1").unwrap());
    assert!(cnf.contains("BOOT2 = cdrom0:\\SLUS_999.00;1"));
    assert!(cnf.contains("VMODE = PAL"));
    assert_eq!(
        extract_iso_root_file(&iso, "SLUS_999.00;1").unwrap(),
        valid_elf.as_slice()
    );
    assert_eq!(
        extract_iso_root_file(&iso, "DATA.RPAK;1").unwrap(),
        fake_rpak.as_slice()
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn proxy_ssrf_blocks_ipv6_private_and_yt_search_handles_multibyte_utf8() {
    use ps2_cli::args::parse_args;
    use ps2_cli::proxy_http::is_safe_public_url;
    use ps2_cli::proxy_yt_search::parse_youtube_initial_data;

    assert!(is_safe_public_url("https://example.com/page"));
    assert!(is_safe_public_url("http://93.184.216.34:80/test"));
    assert!(!is_safe_public_url("http://[::1]:8080/admin"));
    assert!(!is_safe_public_url("http://[::ffff:127.0.0.1]/"));
    assert!(!is_safe_public_url("http://[fe80::1]/"));
    assert!(!is_safe_public_url("http://[fc00::1]/"));
    assert!(!is_safe_public_url("http://10.0.0.1/"));
    assert!(!is_safe_public_url("http://192.168.1.1/"));
    assert!(!is_safe_public_url("http://172.16.0.1/"));
    assert!(!is_safe_public_url("http://100.64.0.1/"));
    assert!(!is_safe_public_url("http://2130706433/"));
    assert!(!is_safe_public_url("http://0x7f000001/"));
    assert!(!is_safe_public_url("http://localhost./"));
    assert!(!is_safe_public_url("http://printer.local/"));

    // Place a 4-byte emoji straddling the 6000-byte slice window to verify no UTF-8 panic.
    let mut html = String::from("\"videoRenderer\":{\"videoId\":\"dQw4w9WgXcQ\",\"title\":{\"runs\":[{\"text\":\"Olá\"}]},");
    html.push_str(&"a".repeat(5950));
    html.push_str("🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮🎮");
    let items = parse_youtube_initial_data(&html, 5);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Olá");

    // CLI rejects unknown flags and extra positional args cleanly.
    assert!(parse_args(&["pack", "--badflag", "out.rpak", "a.bin"]).is_err());
    assert!(parse_args(&["cook-mesh", "--bad", "a.glb", "b.ps2mesh"]).is_err());
    assert!(parse_args(&["iso", "a.elf", "b.iso", "extra.iso"]).is_err());
    assert!(parse_args(&["inspect", "--unknown"]).is_err());
}
