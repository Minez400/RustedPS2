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
