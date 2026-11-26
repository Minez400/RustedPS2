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
        parse_args(&["build", "crates/runtime/examples/hello-ps2/Cargo.toml"]),
        Ok(Command::Build {
            manifest: PathBuf::from("crates/runtime/examples/hello-ps2/Cargo.toml"),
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
    let raw = PathBuf::from(r"\\?\F:\Projetos\IA\RustedPS2\Cargo.toml");
    assert_eq!(
        normalize_host_path(raw),
        PathBuf::from(r"F:\Projetos\IA\RustedPS2\Cargo.toml")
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
            scaffold_project(&dir, tpl, Some(PathBuf::from("F:/Projetos/IA/RustedPS2").as_path()))
                .expect("scaffold succeeds");
        assert!(manifest.is_file());
        assert!(dir.join("build.rs").is_file());
        assert!(dir.join("rps2.toml").is_file());
        assert!(dir.join("src/main.rs").is_file());
        assert!(dir.join(".vscode/settings.json").is_file());
        let vscode = fs::read_to_string(dir.join(".vscode/settings.json")).unwrap();
        assert!(vscode.contains("mipsel-sony-ps2-llvm.json"));
        assert!(vscode.contains("build-std"));
        let rps2 = fs::read_to_string(dir.join("rps2.toml")).unwrap();
        assert!(rps2.contains("ee_ram_profile"));
        assert!(rps2.contains("initial_scene"));
        let build_rs = fs::read_to_string(dir.join("build.rs")).unwrap();
        assert!(build_rs.contains("rustedps2_scenes.rs"));
        let toml = fs::read_to_string(&manifest).unwrap();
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
