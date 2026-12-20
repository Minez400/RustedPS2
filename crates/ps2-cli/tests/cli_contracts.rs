use std::fs;
use std::path::PathBuf;

use ps2_cli::args::{parse_args, CliError, Command};
use ps2_cli::builder::{normalize_host_path, parse_package_name_from_cargo_toml};
use ps2_cli::scaffold::{scaffold_project, ProjectTemplate};

#[test]
fn parses_doctor_build_check_elf_and_run_commands() {
    assert_eq!(parse_args(&["doctor"]), Ok(Command::Doctor));

    assert_eq!(
        parse_args(&["check-elf", "game.elf"]),
        Ok(Command::CheckElf {
            path: PathBuf::from("game.elf")
        })
    );

    assert_eq!(
        parse_args(&["build", "examples/hello-ps2/Cargo.toml"]),
        Ok(Command::Build {
            manifest: PathBuf::from("examples/hello-ps2/Cargo.toml"),
            release: true,
        })
    );

    assert_eq!(
        parse_args(&["build", "app/Cargo.toml", "--debug"]),
        Ok(Command::Build {
            manifest: PathBuf::from("app/Cargo.toml"),
            release: false,
        })
    );

    assert_eq!(
        parse_args(&[
            "run",
            "app/Cargo.toml",
            "--pcsx2",
            "C:\\PCSX2\\pcsx2-qt.exe"
        ]),
        Ok(Command::Run {
            manifest: PathBuf::from("app/Cargo.toml"),
            pcsx2: Some(PathBuf::from("C:\\PCSX2\\pcsx2-qt.exe")),
            release: true,
        })
    );

    assert_eq!(parse_args::<&str>(&[]), Err(CliError::MissingCommand));
    assert_eq!(
        parse_args(&["unknown"]),
        Err(CliError::UnknownCommand("unknown".into()))
    );
}

#[test]
fn extracts_package_name_from_cargo_toml_reliably() {
    let toml = r#"
[package]
name = "hello-ps2"
version = "0.1.0"

[dependencies]
name = "should-be-ignored"
"#;
    assert_eq!(
        parse_package_name_from_cargo_toml(toml).as_deref(),
        Some("hello-ps2")
    );
}

#[test]
fn strips_windows_verbatim_unc_prefix_for_mingw_linker() {
    let raw = PathBuf::from(r"\\?\C:\workspace\RustedPS2\Cargo.toml");
    assert_eq!(
        normalize_host_path(raw),
        PathBuf::from(r"C:\workspace\RustedPS2\Cargo.toml")
    );
}

#[test]
fn parses_phase2_cook_pack_and_iso_commands() {
    assert_eq!(
        parse_args(&["cook-tex", "hero.png", "hero.ps2tex", "--psm", "psmt4"]),
        Ok(Command::CookTex {
            input: PathBuf::from("hero.png"),
            output: PathBuf::from("hero.ps2tex"),
            psm: "psmt4".into(),
        })
    );

    assert_eq!(
        parse_args(&["cook-mesh", "hero.glb", "hero.ps2mesh"]),
        Ok(Command::CookMesh {
            input: PathBuf::from("hero.glb"),
            output: PathBuf::from("hero.ps2mesh"),
        })
    );

    assert_eq!(
        parse_args(&["cook-audio", "jump.wav", "jump.vag", "--loop"]),
        Ok(Command::CookAudio {
            input: PathBuf::from("jump.wav"),
            output: PathBuf::from("jump.vag"),
            looping: true,
        })
    );

    assert_eq!(
        parse_args(&["cook-font", "ui.ttf", "ui.ps2font", "--size", "24"]),
        Ok(Command::CookFont {
            input: PathBuf::from("ui.ttf"),
            output: PathBuf::from("ui.ps2font"),
            size: 24,
        })
    );

    assert_eq!(
        parse_args(&["pack", "level1.rpak", "hero.ps2mesh", "hero.ps2tex"]),
        Ok(Command::Pack {
            output: PathBuf::from("level1.rpak"),
            inputs: vec![PathBuf::from("hero.ps2mesh"), PathBuf::from("hero.ps2tex")],
        })
    );

    assert_eq!(
        parse_args(&[
            "iso",
            "cube-3d.elf",
            "cube-3d.iso",
            "--vmode",
            "pal",
            "--pack",
            "assets.rpak"
        ]),
        Ok(Command::Iso {
            boot_elf: PathBuf::from("cube-3d.elf"),
            output: PathBuf::from("cube-3d.iso"),
            vmode: "pal".into(),
            extra_files: vec![PathBuf::from("assets.rpak")],
        })
    );
}

#[test]
fn parses_and_scaffolds_all_three_project_templates() {
    assert_eq!(
        parse_args(&["new", "my-ps2-game", "--template", "homebrew-app"]),
        Ok(Command::New {
            dir: PathBuf::from("my-ps2-game"),
            template: "homebrew-app".into(),
        })
    );

    let temp_root = std::env::temp_dir().join("rustedps2_scaffold_test");
    let _ = fs::remove_dir_all(&temp_root);

    for (name, tpl) in [
        ("game3d_test", ProjectTemplate::Game3d),
        ("game2d_test", ProjectTemplate::Game2d),
        ("app_test", ProjectTemplate::HomebrewApp),
    ] {
        let dir = temp_root.join(name);
        let manifest =
            scaffold_project(&dir, tpl, Some(PathBuf::from("C:/workspace/RustedPS2").as_path()))
                .expect("scaffold succeeds");
        assert!(manifest.is_file());
        assert!(!dir.join("build.rs").exists());
        assert!(!dir.join("rps2.toml").exists());
        assert!(!dir.join("scenes").exists());
        assert!(dir.join("src/main.rs").is_file());
        assert!(dir.join("assets").is_dir());
        assert!(dir.join(".vscode/settings.json").is_file());
        let vscode = fs::read_to_string(dir.join(".vscode/settings.json")).unwrap();
        assert!(vscode.contains("mipsel-sony-ps2-llvm.json"));
        assert!(vscode.contains("build-std"));
        let toml = fs::read_to_string(&manifest).unwrap();
        assert!(toml.contains("[package.metadata.ps2]"));
        assert_eq!(parse_package_name_from_cargo_toml(&toml).as_deref(), Some(name));
    }

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
fn finds_pcsx2_across_windows_install_roots_and_nested_release_folders() {
    use ps2_cli::doctor::find_pcsx2_in_roots;

    let temp_root = std::env::temp_dir().join("rustedps2_pcsx2_discovery_test");
    let _ = fs::remove_dir_all(&temp_root);

    let downloads = temp_root.join("Downloads");
    let nested_avx2 = downloads.join("pcsx2-v2.2.0-windows-x64-Qt");
    let prog_files = temp_root.join("Program Files").join("PCSX2");
    fs::create_dir_all(&nested_avx2).unwrap();
    fs::create_dir_all(&prog_files).unwrap();

    let avx2_exe = nested_avx2.join("pcsx2-qtx64-avx2.exe");
    let qt_exe = prog_files.join("pcsx2-qt.exe");
    fs::write(&avx2_exe, b"MZ").unwrap();
    fs::write(&qt_exe, b"MZ").unwrap();

    // Discovers exact `pcsx2-qt.exe` inside root candidate directory
    assert_eq!(
        find_pcsx2_in_roots(None, None, std::slice::from_ref(&prog_files)),
        Some(qt_exe.clone())
    );

    // Discovers extracted GitHub release folder `Downloads/pcsx2-v2.2.0-windows-x64-Qt/pcsx2-qtx64-avx2.exe`
    assert_eq!(
        find_pcsx2_in_roots(None, None, std::slice::from_ref(&downloads)),
        Some(avx2_exe.clone())
    );

    // Explicit path wins over roots and env override
    assert_eq!(
        find_pcsx2_in_roots(
            Some(&avx2_exe),
            Some(&qt_exe),
            std::slice::from_ref(&prog_files),
        ),
        Some(avx2_exe)
    );

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
fn spawn_in_emulator_validates_manifest_and_exposes_pid_api() {
    use ps2_cli::runner::spawn_in_emulator;

    let res: Result<u32, String> = spawn_in_emulator(
        std::path::Path::new("nonexistent/Cargo.toml"),
        None,
        true,
    );
    assert!(res.is_err());
}

#[test]
fn parses_and_runs_dev_and_inspect_commands() {
    use ps2_cli::inspect::inspect_bytes;
    use ps2_formats::{RpakEntry, RpakHeader};

    assert_eq!(
        parse_args(&[
            "dev",
            "game/Cargo.toml",
            "--watch",
            "--debug",
            "--pcsx2",
            "pcsx2.exe"
        ]),
        Ok(Command::Dev {
            manifest: PathBuf::from("game/Cargo.toml"),
            pcsx2: Some(PathBuf::from("pcsx2.exe")),
            release: false,
            watch: true,
        })
    );
    assert_eq!(
        parse_args(&["inspect", "assets/data.rpak"]),
        Ok(Command::Inspect {
            path: PathBuf::from("assets/data.rpak")
        })
    );

    let mut rpak = vec![0u8; RpakHeader::SIZE + RpakEntry::SIZE + 8];
    let hdr = RpakHeader::new(1, 2048);
    let ent = RpakEntry::new(0x1234_5678_9ABC_DEF0, (RpakHeader::SIZE + RpakEntry::SIZE) as u32, 8, ps2_formats::AssetKind::Raw);
    rpak[..RpakHeader::SIZE].copy_from_slice(&hdr.to_le_bytes());
    rpak[RpakHeader::SIZE..RpakHeader::SIZE + RpakEntry::SIZE].copy_from_slice(&ent.to_le_bytes());

    let summary = inspect_bytes(std::path::Path::new("data.rpak"), &rpak).expect("inspect rpak");
    assert!(summary.contains("RPAK") && summary.contains("1 entries"));
}

#[test]
fn parses_short_flags_optional_manifests_help_version_and_auto_cook() {
    assert_eq!(parse_args(&["--help"]), Ok(Command::Help));
    assert_eq!(parse_args(&["-h"]), Ok(Command::Help));
    assert_eq!(parse_args(&["help"]), Ok(Command::Help));
    assert_eq!(parse_args(&["build", "--help"]), Ok(Command::Help));
    assert_eq!(parse_args(&["--version"]), Ok(Command::Version));
    assert_eq!(parse_args(&["-V"]), Ok(Command::Version));
    assert_eq!(parse_args(&["version"]), Ok(Command::Version));

    // Optional manifest defaults to Cargo.toml in current directory
    assert_eq!(
        parse_args(&["build"]),
        Ok(Command::Build {
            manifest: PathBuf::from("Cargo.toml"),
            release: true,
        })
    );
    assert_eq!(
        parse_args(&["build", "-d"]),
        Ok(Command::Build {
            manifest: PathBuf::from("Cargo.toml"),
            release: false,
        })
    );
    assert_eq!(
        parse_args(&["run"]),
        Ok(Command::Run {
            manifest: PathBuf::from("Cargo.toml"),
            pcsx2: None,
            release: true,
        })
    );
    assert_eq!(
        parse_args(&["dev", "-w", "-d"]),
        Ok(Command::Dev {
            manifest: PathBuf::from("Cargo.toml"),
            pcsx2: None,
            release: false,
            watch: true,
        })
    );
    assert_eq!(
        parse_args(&["new", "my-2d", "-t", "2d"]),
        Ok(Command::New {
            dir: PathBuf::from("my-2d"),
            template: "2d".into(),
        })
    );

    // Smart auto-cook and inferred ISO output
    assert_eq!(
        parse_args(&["cook"]),
        Ok(Command::Cook {
            input: PathBuf::from("."),
            output: None,
            psm: None,
            looping: false,
            size: 20,
        })
    );
    assert_eq!(
        parse_args(&["cook", "hero.png", "--psm", "psmt4"]),
        Ok(Command::Cook {
            input: PathBuf::from("hero.png"),
            output: None,
            psm: Some("psmt4".into()),
            looping: false,
            size: 20,
        })
    );
    assert_eq!(
        parse_args(&["cook-tex", "-x", "a.png", "a.ps2tex"]),
        Err(CliError::UnknownFlag("-x".into()))
    );
    assert_eq!(
        parse_args(&["cook-audio", "-x", "a.wav", "a.vag"]),
        Err(CliError::UnknownFlag("-x".into()))
    );
    assert_eq!(
        parse_args(&["cook-font", "-x", "a.ttf", "a.ps2font"]),
        Err(CliError::UnknownFlag("-x".into()))
    );
    assert_eq!(
        parse_args(&["iso", "-x", "game.elf"]),
        Err(CliError::UnknownFlag("-x".into()))
    );
    assert_eq!(
        parse_args(&["iso", "game.elf"]),
        Ok(Command::Iso {
            boot_elf: PathBuf::from("game.elf"),
            output: PathBuf::from("game.iso"),
            vmode: "ntsc".into(),
            extra_files: Vec::new(),
        })
    );
}

#[test]
fn resolves_manifest_from_file_dir_or_sdk_example_name() {
    use ps2_cli::builder::resolve_manifest_path;

    let temp_dir = std::env::temp_dir().join("rustedps2_resolve_manifest_test");
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();
    let manifest = temp_dir.join("Cargo.toml");
    fs::write(&manifest, "[package]\nname = \"demo\"\n").unwrap();

    assert_eq!(resolve_manifest_path(&manifest), manifest);
    assert_eq!(resolve_manifest_path(&temp_dir), manifest);

    // Inside the SDK repo, passing just "hello-ps2" resolves to examples/hello-ps2/Cargo.toml
    let ex = resolve_manifest_path(std::path::Path::new("hello-ps2"));
    assert!(
        ex.is_file() && ex.ends_with("examples/hello-ps2/Cargo.toml"),
        "expected SDK example manifest, got {}",
        ex.display()
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn auto_cook_detects_image_and_project_dir_and_project_sig_tracks_changes() {
    use ps2_cli::builder::compute_project_sig;
    use ps2_cli::cook_cmd::run_cook_auto;

    let temp_dir = std::env::temp_dir().join("rustedps2_autocook_sig_test");
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(temp_dir.join("assets")).unwrap();
    fs::create_dir_all(temp_dir.join("irx")).unwrap();
    fs::write(temp_dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();

    // Valid uncompressed 2x2 32-bit TGA
    let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 32, 0x20];
    tga.extend_from_slice(&[200u8; 16]);
    let single_tga = temp_dir.join("icon.tga");
    fs::write(&single_tga, &tga).unwrap();
    fs::write(temp_dir.join("assets/tile.tga"), &tga).unwrap();

    // 1. Single-file auto-cook infers .ps2tex output next to input
    let msg_single =
        run_cook_auto(&single_tga, None, Some("psmct32"), false, 20).expect("cook tga");
    assert!(msg_single.contains("Cooked texture"));
    assert!(temp_dir.join("icon.ps2tex").is_file());

    // 2. Directory auto-cook with no --psm matches PipelineOptions::default() cache
    let sig_before = compute_project_sig(&temp_dir);
    let msg_proj = run_cook_auto(&temp_dir, None, None, false, 20).expect("cook project");
    assert!(msg_proj.contains("Cooked project assets"));
    assert!(temp_dir.join("target/cooked/data.rpak").is_file());
    let sig_after_rpak = compute_project_sig(&temp_dir);
    assert_ne!(sig_before, sig_after_rpak);

    // Second pass with PipelineOptions::default() (as rps2 build runs) must be 100% cache hit
    let rep_build = ps2_cooker::pipeline::cook_project_assets(
        &temp_dir,
        ps2_cooker::pipeline::PipelineOptions::default(),
    )
    .expect("build reuse cache");
    assert_eq!(rep_build.cooked_count, 0);
    assert_eq!(rep_build.reused_count, 1);

    // Explicit --psm psmct32 on directory cook must honor Psmct32 in the cooked texture header
    let msg_32 = run_cook_auto(&temp_dir, None, Some("psmct32"), false, 20).expect("cook psmct32");
    assert!(msg_32.contains("1 cooked"));
    let rpak_bytes = fs::read(temp_dir.join("target/cooked/data.rpak")).unwrap();
    let (_, tex_bytes) =
        ps2_cooker::rpak::read_rpak_entry(&rpak_bytes, ps2_formats::fnv1a_64("tile.tga")).unwrap();
    let tex_hdr = ps2_formats::Ps2TexHeader::from_le_bytes(tex_bytes).unwrap();
    assert_eq!(tex_hdr.psm, ps2_formats::PixelStorageMode::Psmct32);

    // 3. Adding an .irx file updates project signature
    fs::write(temp_dir.join("irx/usbd.irx"), b"FAKE_IRX").unwrap();
    let sig_after_irx = compute_project_sig(&temp_dir);
    assert_ne!(sig_after_rpak, sig_after_irx);

    // 4. Unsupported extension returns clear error
    let bad = temp_dir.join("notes.xyz");
    fs::write(&bad, b"hello").unwrap();
    assert!(run_cook_auto(&bad, None, Some("psmt8"), false, 20).is_err());

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn inspect_recognizes_canonical_ps2_asset_magics_and_normalizes_unc_paths() {
    use ps2_cli::inspect::inspect_bytes;
    use ps2_formats::{
        PixelStorageMode, Ps2FontHeader, Ps2MeshHeader, Ps2TexHeader, MAGIC_PS2FONT,
        MAGIC_PS2MESH, MAGIC_PS2TEX,
    };

    // Verbatim network UNC path must convert to \\server\share, not UNC\server\share
    assert_eq!(
        normalize_host_path(PathBuf::from(r"\\?\UNC\server\share\proj")),
        PathBuf::from(r"\\server\share\proj")
    );

    let tex_hdr = Ps2TexHeader::new(64, 32, PixelStorageMode::Psmt8, true, 1);
    let mut tex_bytes = vec![0u8; Ps2TexHeader::SIZE + 256 * 4 + 64 * 32];
    tex_bytes[..Ps2TexHeader::SIZE].copy_from_slice(&tex_hdr.to_le_bytes());
    assert_eq!(&tex_bytes[..4], &MAGIC_PS2TEX);
    let tex_msg = inspect_bytes(std::path::Path::new("hero.ps2tex"), &tex_bytes).expect("inspect tex");
    assert!(tex_msg.contains("PS2TEX") && tex_msg.contains("64x32"));

    let mesh_hdr = Ps2MeshHeader::new(12, 1, 0);
    let mesh_bytes = mesh_hdr.to_le_bytes();
    assert_eq!(&mesh_bytes[..4], &MAGIC_PS2MESH);
    let mesh_msg =
        inspect_bytes(std::path::Path::new("cube.ps2mesh"), &mesh_bytes).expect("inspect mesh");
    assert!(mesh_msg.contains("PS2MESH") && mesh_msg.contains("verts=12"));

    let font_hdr = Ps2FontHeader::new(96, 24, 28, 18);
    let font_bytes = font_hdr.to_le_bytes();
    assert_eq!(&font_bytes[..4], &MAGIC_PS2FONT);
    let font_msg =
        inspect_bytes(std::path::Path::new("ui.ps2font"), &font_bytes).expect("inspect font");
    assert!(font_msg.contains("PS2FONT") && font_msg.contains("glyphs=96"));
}

#[test]
fn parses_build_irx_and_check_irx_commands() {
    assert_eq!(
        parse_args(&["build-irx", "iop/rps2-core", "--out", "out/core.irx", "-d"]),
        Ok(Command::BuildIrx {
            manifest: PathBuf::from("iop/rps2-core"),
            output: Some(PathBuf::from("out/core.irx")),
            release: false,
        })
    );
    assert_eq!(
        parse_args(&["build-irx"]),
        Ok(Command::BuildIrx {
            manifest: PathBuf::from("Cargo.toml"),
            output: None,
            release: true,
        })
    );
    assert_eq!(
        parse_args(&["check-irx", "rps2-core.irx"]),
        Ok(Command::CheckIrx {
            path: PathBuf::from("rps2-core.irx"),
        })
    );
}

#[test]
fn parses_proxy_command_and_validates_ssrf_html_strip_and_jpeg_transcode() {
    use ps2_cli::proxy::{
        is_safe_public_url, parse_proxy_query_url, strip_heavy_html_blocks,
        transcode_image_to_baseline_jpeg,
    };

    assert_eq!(
        parse_args(&["proxy", "--port", "9090", "--readability"]),
        Ok(Command::Proxy {
            port: 9090,
            readability: true,
        })
    );
    assert_eq!(
        parse_args(&["proxy"]),
        Ok(Command::Proxy {
            port: 8080,
            readability: false,
        })
    );

    assert_eq!(
        parse_proxy_query_url("/?url=https%3A%2F%2Fpt.wikipedia.org%2Fwiki%2FPS2").as_deref(),
        Some("https://pt.wikipedia.org/wiki/PS2")
    );
    assert!(is_safe_public_url("https://pt.wikipedia.org/wiki/PlayStation_2"));
    assert!(!is_safe_public_url("http://127.0.0.1:8080/secret"));
    assert!(!is_safe_public_url("http://localhost/admin"));
    assert!(!is_safe_public_url("file:///etc/passwd"));

    let stripped = strip_heavy_html_blocks(
        b"<html><style>body{}</style><script>alert(1)</script><!--x--><p>OK</p><svg><path/></svg></html>",
    );
    assert_eq!(stripped, b"<html><p>OK</p></html>");

    // 16x16 PNG -> resized/transcoded Baseline JPEG
    let img = image::RgbaImage::from_fn(16, 16, |x, y| image::Rgba([(x * 16) as u8, (y * 16) as u8, 100, 255]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode png");
    let jpeg = transcode_image_to_baseline_jpeg(&png, 8).expect("transcode to jpeg");
    assert!(jpeg.len() > 20 && jpeg[0] == 0xFF && jpeg[1] == 0xD8 && jpeg[2] == 0xFF);
}

#[test]
fn youtube_proxy_parses_ids_initial_data_and_r2vs_frames() {
    use ps2_cli::proxy_yt::{encode_r2vs_header, encode_r2vs_packet_header, R2VS_PKT_VIDEO_JPEG};
    use ps2_cli::proxy_yt_search::{
        extract_youtube_id, parse_youtube_initial_data, render_youtube_results_html,
    };

    assert_eq!(extract_youtube_id("demo").as_deref(), Some("demo"));
    assert_eq!(
        extract_youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=12s").as_deref(),
        Some("dQw4w9WgXcQ")
    );
    assert_eq!(
        extract_youtube_id("https://youtu.be/dQw4w9WgXcQ").as_deref(),
        Some("dQw4w9WgXcQ")
    );
    assert_eq!(extract_youtube_id("bad;rm -rf /"), None);

    let fake_html = r#"{"videoRenderer":{"videoId":"abcDEF12345","title":{"runs":[{"text":"PlayStation 2 em Rust"}]},"ownerText":{"runs":[{"text":"RustedPS2"}]},"lengthText":{"simpleText":"10:42"}}}"#;
    let items = parse_youtube_initial_data(fake_html, 5);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "abcDEF12345");
    assert_eq!(items[0].title, "PlayStation 2 em Rust");
    assert_eq!(items[0].channel, "RustedPS2");
    assert_eq!(items[0].duration, "10:42");

    let page = render_youtube_results_html("ps2", &items, true, true);
    assert!(page.contains("/yt-stream?v=abcDEF12345"));
    assert!(page.contains("https://i.ytimg.com/vi/abcDEF12345/mqdefault.jpg"));

    let hdr = encode_r2vs_header(256, 144, 15, 0, 0, 1);
    assert_eq!(&hdr[0..4], b"R2VS");
    assert_eq!(u16::from_le_bytes([hdr[4], hdr[5]]), 256);
    assert_eq!(u16::from_le_bytes([hdr[6], hdr[7]]), 144);
    let pkt = encode_r2vs_packet_header(R2VS_PKT_VIDEO_JPEG, 66, 8192);
    assert_eq!(pkt[0], R2VS_PKT_VIDEO_JPEG);
    assert_eq!(u32::from_le_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]), 8192);
}

#[test]
fn parses_verify_subcommand_flags_cleanly() {
    assert_eq!(
        parse_args(&["verify"]),
        Ok(Command::Verify {
            workspace_only: false,
            example: None,
        })
    );
    assert_eq!(
        parse_args(&["verify", "--workspace"]),
        Ok(Command::Verify {
            workspace_only: true,
            example: None,
        })
    );
    assert_eq!(
        parse_args(&["verify", "--example", "cube-clicker"]),
        Ok(Command::Verify {
            workspace_only: false,
            example: Some("cube-clicker".into()),
        })
    );
    assert!(matches!(
        parse_args(&["verify", "--workspace", "--example", "cube-3d"]),
        Err(CliError::InvalidValue("--workspace", _))
    ));
    assert!(matches!(
        parse_args(&["doctor", "--bogus"]),
        Err(CliError::UnexpectedArgument(_))
    ));
    assert!(matches!(
        parse_args(&["proxy", "--port", "not_a_port"]),
        Err(CliError::InvalidValue("--port", _))
    ));
    assert!(ps2_cli::verify_cmd::validate_example_name("cube-3d").is_ok());
    assert!(ps2_cli::verify_cmd::validate_example_name("../crates/ps2-cli").is_err());
    assert!(ps2_cli::verify_cmd::validate_example_name("a/b").is_err());
}
