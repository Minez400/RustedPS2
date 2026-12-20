//! Core CLI argument dispatch for `rps2`.

use std::path::PathBuf;

use crate::args_assets::{
    parse_cook_audio, parse_cook_auto, parse_cook_font, parse_cook_mesh, parse_cook_tex, parse_iso,
    parse_pack,
};
pub use crate::cli_types::{usage, CliError, Command};

pub fn parse_args<S: AsRef<str>>(raw: &[S]) -> Result<Command, CliError> {
    let args: Vec<&str> = raw.iter().map(AsRef::as_ref).collect();
    let Some((&cmd, rest)) = args.split_first() else {
        return Err(CliError::MissingCommand);
    };

    if matches!(cmd, "help" | "-h" | "--help") {
        return Ok(Command::Help);
    }
    if matches!(cmd, "version" | "-V" | "--version") {
        return Ok(Command::Version);
    }
    if rest.iter().any(|&a| a == "-h" || a == "--help") {
        return Ok(Command::Help);
    }

    match cmd {
        "doctor" => {
            if let Some(&extra) = rest.first() {
                return Err(CliError::UnexpectedArgument(extra.to_string()));
            }
            Ok(Command::Doctor)
        }
        "new" => parse_new(rest),
        "check-elf" => {
            let Some(&path) = rest.first() else {
                return Err(CliError::MissingArgument("<binary.elf>"));
            };
            if let Some(&extra) = rest.get(1) {
                return Err(CliError::UnexpectedArgument(extra.to_string()));
            }
            Ok(Command::CheckElf {
                path: PathBuf::from(path),
            })
        }
        "check-irx" => {
            let Some(&path) = rest.first() else {
                return Err(CliError::MissingArgument("<module.irx>"));
            };
            if let Some(&extra) = rest.get(1) {
                return Err(CliError::UnexpectedArgument(extra.to_string()));
            }
            Ok(Command::CheckIrx {
                path: PathBuf::from(path),
            })
        }
        "build-irx" => parse_build_irx(rest),
        "build" => {
            let (manifest, release, _, _) = parse_build_or_run_args(rest, false, false)?;
            Ok(Command::Build { manifest, release })
        }
        "run" => {
            let (manifest, release, pcsx2, _) = parse_build_or_run_args(rest, true, false)?;
            Ok(Command::Run {
                manifest,
                pcsx2,
                release,
            })
        }
        "dev" => {
            let (manifest, release, pcsx2, watch) = parse_build_or_run_args(rest, true, true)?;
            Ok(Command::Dev {
                manifest,
                pcsx2,
                release,
                watch,
            })
        }
        "inspect" => {
            let Some(&path) = rest.first() else {
                return Err(CliError::MissingArgument("<artifact>"));
            };
            if path.starts_with('-') {
                return Err(CliError::UnknownFlag(path.to_string()));
            }
            if let Some(&extra) = rest.get(1) {
                return Err(CliError::UnexpectedArgument(extra.to_string()));
            }
            Ok(Command::Inspect {
                path: PathBuf::from(path),
            })
        }
        "cook" => parse_cook_auto(rest),
        "cook-tex" => parse_cook_tex(rest),
        "cook-mesh" => parse_cook_mesh(rest),
        "cook-audio" => parse_cook_audio(rest),
        "cook-font" => parse_cook_font(rest),
        "cook-video" => parse_cook_video(rest),
        "pack" => parse_pack(rest),
        "iso" => parse_iso(rest),
        "proxy" => parse_proxy(rest),
        "verify" => parse_verify(rest),
        other => Err(CliError::UnknownCommand(other.to_string())),
    }
}

fn parse_cook_video(rest: &[&str]) -> Result<Command, CliError> {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut fps: u32 = 24;
    let mut size = String::from("320x240");
    let mut codec = String::from("mjpeg");
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "-o" | "--out" => {
                i += 1;
                let Some(&val) = rest.get(i) else {
                    return Err(CliError::MissingArgument("<out.ps2vid>"));
                };
                output = Some(PathBuf::from(val));
            }
            "--fps" => {
                i += 1;
                let Some(&val) = rest.get(i) else {
                    return Err(CliError::MissingArgument("<fps>"));
                };
                fps = val
                    .parse::<u32>()
                    .map_err(|_| CliError::InvalidValue("--fps", val.to_string()))?;
            }
            "--size" => {
                i += 1;
                let Some(&val) = rest.get(i) else {
                    return Err(CliError::MissingArgument("<WxH>"));
                };
                size = val.to_string();
            }
            "--codec" => {
                i += 1;
                let Some(&val) = rest.get(i) else {
                    return Err(CliError::MissingArgument("mjpeg|mpeg2"));
                };
                codec = val.to_string();
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            pos => {
                if input.is_none() {
                    input = Some(PathBuf::from(pos));
                } else if output.is_none() {
                    output = Some(PathBuf::from(pos));
                } else {
                    return Err(CliError::UnexpectedArgument(pos.to_string()));
                }
            }
        }
        i += 1;
    }
    let Some(inp) = input else {
        return Err(CliError::MissingArgument("<input.(mp4|mkv|avi)>"));
    };
    let out = output.unwrap_or_else(|| inp.with_extension("ps2vid"));
    Ok(Command::CookVideo {
        input: inp,
        output: out,
        fps,
        size,
        codec,
    })
}

fn parse_verify(args: &[&str]) -> Result<Command, CliError> {
    let mut workspace_only = false;
    let mut example = None;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--workspace" | "--workspace-only" => workspace_only = true,
            "--example" | "-e" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<example-name>"));
                };
                example = Some(val.to_string());
            }
            other => return Err(CliError::UnknownFlag(other.to_string())),
        }
        i += 1;
    }
    if workspace_only && example.is_some() {
        return Err(CliError::InvalidValue(
            "--workspace",
            "cannot be combined with --example".to_string(),
        ));
    }
    Ok(Command::Verify {
        workspace_only,
        example,
    })
}

fn parse_proxy(args: &[&str]) -> Result<Command, CliError> {
    let mut port = 8080u16;
    let mut readability = false;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--port" | "-p" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<port>"));
                };
                port = val
                    .parse::<u16>()
                    .map_err(|_| CliError::InvalidValue("--port", val.to_string()))?;
            }
            "--readability" | "-r" => readability = true,
            other => return Err(CliError::UnknownFlag(other.to_string())),
        }
        i += 1;
    }
    Ok(Command::Proxy { port, readability })
}

fn parse_new(args: &[&str]) -> Result<Command, CliError> {
    let mut dir: Option<PathBuf> = None;
    let mut template = String::from("game-3d");
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--template" | "-t" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<game-3d|game-2d|homebrew-app>"));
                };
                template = val.to_string();
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            positional if dir.is_none() => dir = Some(PathBuf::from(positional)),
            unexpected => return Err(CliError::UnknownFlag(unexpected.to_string())),
        }
        i += 1;
    }
    let dir = dir.ok_or(CliError::MissingArgument("<dir>"))?;
    Ok(Command::New { dir, template })
}

fn parse_build_irx(args: &[&str]) -> Result<Command, CliError> {
    let mut manifest: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut release = true;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--debug" | "-d" => release = false,
            "--release" | "-r" => release = true,
            "--out" | "-o" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<out.irx>"));
                };
                output = Some(PathBuf::from(val));
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            positional if manifest.is_none() => manifest = Some(PathBuf::from(positional)),
            unexpected => return Err(CliError::UnknownFlag(unexpected.to_string())),
        }
        i += 1;
    }
    let manifest = manifest.unwrap_or_else(|| PathBuf::from("Cargo.toml"));
    Ok(Command::BuildIrx {
        manifest,
        output,
        release,
    })
}

fn parse_build_or_run_args(
    args: &[&str],
    allow_pcsx2: bool,
    allow_watch: bool,
) -> Result<(PathBuf, bool, Option<PathBuf>, bool), CliError> {
    let mut manifest: Option<PathBuf> = None;
    let mut release = true;
    let mut pcsx2: Option<PathBuf> = None;
    let mut watch = false;

    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--debug" | "-d" => release = false,
            "--release" | "-r" => release = true,
            "--watch" | "-w" if allow_watch => watch = true,
            "--pcsx2" if allow_pcsx2 => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<path/to/pcsx2-qt>"));
                };
                pcsx2 = Some(PathBuf::from(val));
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            positional if manifest.is_none() => manifest = Some(PathBuf::from(positional)),
            unexpected => return Err(CliError::UnknownFlag(unexpected.to_string())),
        }
        i += 1;
    }

    let manifest = manifest.unwrap_or_else(|| PathBuf::from("Cargo.toml"));
    Ok((manifest, release, pcsx2, watch))
}
