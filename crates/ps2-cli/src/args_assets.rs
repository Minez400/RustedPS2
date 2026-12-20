//! Subcommand argument parsers for asset cooking, `.rpak` packing, and ISO mastering.

use std::path::PathBuf;

use crate::cli_types::{CliError, Command};

pub(crate) fn parse_cook_auto(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    let mut psm: Option<String> = None;
    let mut looping = false;
    let mut size: u16 = 20;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--psm" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<psmt8|psmt4|psmct32>"));
                };
                psm = Some(val.to_string());
            }
            "--loop" => looping = true,
            "--size" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<pixels>"));
                };
                size = val
                    .parse::<u16>()
                    .map_err(|_| CliError::InvalidValue("--size", val.to_string()))?;
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() > 2 {
        return Err(CliError::UnexpectedArgument(pos[2].display().to_string()));
    }
    let input = if pos.is_empty() {
        PathBuf::from(".")
    } else {
        pos.remove(0)
    };
    let output = if pos.is_empty() {
        None
    } else {
        Some(pos.remove(0))
    };
    Ok(Command::Cook {
        input,
        output,
        psm,
        looping,
        size,
    })
}

pub(crate) fn parse_cook_tex(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    let mut psm = String::from("psmt8");
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--psm" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<psmt8|psmt4|psmct32>"));
                };
                psm = val.to_string();
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<in.png> <out.ps2tex>"));
    }
    if pos.len() > 2 {
        return Err(CliError::UnexpectedArgument(pos[2].display().to_string()));
    }
    Ok(Command::CookTex {
        input: pos.remove(0),
        output: pos.remove(0),
        psm,
    })
}

pub(crate) fn parse_cook_mesh(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    for &arg in args {
        if arg.starts_with('-') {
            return Err(CliError::UnknownFlag(arg.to_string()));
        }
        pos.push(PathBuf::from(arg));
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<in.glb> <out.ps2mesh>"));
    }
    if pos.len() > 2 {
        return Err(CliError::UnexpectedArgument(pos[2].display().to_string()));
    }
    Ok(Command::CookMesh {
        input: pos.remove(0),
        output: pos.remove(0),
    })
}

pub(crate) fn parse_cook_audio(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    let mut looping = false;
    for &arg in args {
        match arg {
            "--loop" => looping = true,
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<in.wav> <out.vag>"));
    }
    if pos.len() > 2 {
        return Err(CliError::UnexpectedArgument(pos[2].display().to_string()));
    }
    Ok(Command::CookAudio {
        input: pos.remove(0),
        output: pos.remove(0),
        looping,
    })
}

pub(crate) fn parse_cook_font(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    let mut size: u16 = 20;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--size" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<pixels>"));
                };
                size = val
                    .parse::<u16>()
                    .map_err(|_| CliError::InvalidValue("--size", val.to_string()))?;
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<in.ttf|otf> <out.ps2font>"));
    }
    if pos.len() > 2 {
        return Err(CliError::UnexpectedArgument(pos[2].display().to_string()));
    }
    Ok(Command::CookFont {
        input: pos.remove(0),
        output: pos.remove(0),
        size,
    })
}

pub(crate) fn parse_pack(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    for &arg in args {
        if arg.starts_with('-') {
            return Err(CliError::UnknownFlag(arg.to_string()));
        }
        pos.push(PathBuf::from(arg));
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<out.rpak> <asset1> [...]"));
    }
    let output = pos.remove(0);
    Ok(Command::Pack {
        output,
        inputs: pos,
    })
}

pub(crate) fn parse_iso(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    let mut vmode = String::from("ntsc");
    let mut extra_files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--vmode" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<ntsc|pal>"));
                };
                vmode = val.to_string();
            }
            "--pack" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<extra_file>"));
                };
                extra_files.push(PathBuf::from(val));
            }
            flag if flag.starts_with('-') => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.is_empty() {
        return Err(CliError::MissingArgument("<boot.elf> [out.iso]"));
    }
    if pos.len() > 2 {
        return Err(CliError::UnexpectedArgument(pos[2].display().to_string()));
    }
    let boot_elf = pos.remove(0);
    let output = if pos.is_empty() {
        boot_elf.with_extension("iso")
    } else {
        pos.remove(0)
    };
    Ok(Command::Iso {
        boot_elf,
        output,
        vmode,
        extra_files,
    })
}
