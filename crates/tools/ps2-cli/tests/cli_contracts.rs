use std::path::PathBuf;

use ps2_cli::args::{parse_args, CliError, Command};
use ps2_cli::builder::{normalize_host_path, parse_package_name_from_cargo_toml};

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
