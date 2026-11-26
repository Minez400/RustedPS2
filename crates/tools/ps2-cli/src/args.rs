use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Doctor,
    New {
        dir: PathBuf,
        template: String,
    },
    CheckElf {
        path: PathBuf,
    },
    Build {
        manifest: PathBuf,
        release: bool,
    },
    Run {
        manifest: PathBuf,
        pcsx2: Option<PathBuf>,
        release: bool,
    },
    CookTex {
        input: PathBuf,
        output: PathBuf,
        psm: String,
    },
    CookMesh {
        input: PathBuf,
        output: PathBuf,
    },
    CookAudio {
        input: PathBuf,
        output: PathBuf,
        looping: bool,
    },
    CookFont {
        input: PathBuf,
        output: PathBuf,
        size: u16,
    },
    Pack {
        output: PathBuf,
        inputs: Vec<PathBuf>,
    },
    Iso {
        boot_elf: PathBuf,
        output: PathBuf,
        vmode: String,
        extra_files: Vec<PathBuf>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliError {
    MissingCommand,
    UnknownCommand(String),
    MissingArgument(&'static str),
    UnknownFlag(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCommand => write!(f, "missing subcommand"),
            Self::UnknownCommand(cmd) => write!(f, "unknown subcommand '{cmd}'"),
            Self::MissingArgument(arg) => write!(f, "missing required argument: {arg}"),
            Self::UnknownFlag(flag) => write!(f, "unknown option '{flag}'"),
        }
    }
}

pub fn usage() -> &'static str {
    "RustedPS2 CLI (rps2)\n\
     Usage:\n\
       rps2 doctor\n\
       rps2 new <dir> [--template game-3d|game-2d|homebrew-app]\n\
       rps2 check-elf <binary.elf>\n\
       rps2 build <path/to/Cargo.toml> [--debug]\n\
       rps2 run <path/to/Cargo.toml> [--pcsx2 <path/to/pcsx2-qt>] [--debug]\n\
       rps2 cook-tex <in.png> <out.ps2tex> [--psm psmt8|psmt4|psmct32]\n\
       rps2 cook-mesh <in.glb> <out.ps2mesh>\n\
       rps2 cook-audio <in.wav> <out.vag> [--loop]\n\
       rps2 cook-font <in.ttf|otf> <out.ps2font> [--size 20]\n\
       rps2 pack <out.rpak> <asset1> [asset2 ...]\n\
       rps2 iso <boot.elf> <out.iso> [--vmode ntsc|pal] [--pack <file>]..."
}

pub fn parse_args<S: AsRef<str>>(raw: &[S]) -> Result<Command, CliError> {
    let args: Vec<&str> = raw.iter().map(AsRef::as_ref).collect();
    let Some((&cmd, rest)) = args.split_first() else {
        return Err(CliError::MissingCommand);
    };

    match cmd {
        "doctor" => Ok(Command::Doctor),
        "new" => parse_new(rest),
        "check-elf" => {
            let Some(&path) = rest.first() else {
                return Err(CliError::MissingArgument("<binary.elf>"));
            };
            Ok(Command::CheckElf {
                path: PathBuf::from(path),
            })
        }
        "build" => {
            let (manifest, release, _) = parse_build_or_run_args(rest, false)?;
            Ok(Command::Build { manifest, release })
        }
        "run" => {
            let (manifest, release, pcsx2) = parse_build_or_run_args(rest, true)?;
            Ok(Command::Run {
                manifest,
                pcsx2,
                release,
            })
        }
        "cook-tex" => parse_cook_tex(rest),
        "cook-mesh" => parse_cook_mesh(rest),
        "cook-audio" => parse_cook_audio(rest),
        "cook-font" => parse_cook_font(rest),
        "pack" => parse_pack(rest),
        "iso" => parse_iso(rest),
        other => Err(CliError::UnknownCommand(other.to_string())),
    }
}

fn parse_new(args: &[&str]) -> Result<Command, CliError> {
    let mut dir: Option<PathBuf> = None;
    let mut template = String::from("game-3d");
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--template" => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<game-3d|game-2d|homebrew-app>"));
                };
                template = val.to_string();
            }
            flag if flag.starts_with("--") => return Err(CliError::UnknownFlag(flag.to_string())),
            positional if dir.is_none() => dir = Some(PathBuf::from(positional)),
            unexpected => return Err(CliError::UnknownFlag(unexpected.to_string())),
        }
        i += 1;
    }
    let dir = dir.ok_or(CliError::MissingArgument("<dir>"))?;
    Ok(Command::New { dir, template })
}

fn parse_build_or_run_args(
    args: &[&str],
    allow_pcsx2: bool,
) -> Result<(PathBuf, bool, Option<PathBuf>), CliError> {
    let mut manifest: Option<PathBuf> = None;
    let mut release = true;
    let mut pcsx2: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--debug" => release = false,
            "--release" => release = true,
            "--pcsx2" if allow_pcsx2 => {
                i += 1;
                let Some(&val) = args.get(i) else {
                    return Err(CliError::MissingArgument("<path/to/pcsx2-qt>"));
                };
                pcsx2 = Some(PathBuf::from(val));
            }
            flag if flag.starts_with("--") => return Err(CliError::UnknownFlag(flag.to_string())),
            positional if manifest.is_none() => manifest = Some(PathBuf::from(positional)),
            unexpected => return Err(CliError::UnknownFlag(unexpected.to_string())),
        }
        i += 1;
    }

    let manifest = manifest.ok_or(CliError::MissingArgument("<path/to/Cargo.toml>"))?;
    Ok((manifest, release, pcsx2))
}

fn parse_cook_tex(args: &[&str]) -> Result<Command, CliError> {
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
            flag if flag.starts_with("--") => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<in.png> <out.ps2tex>"));
    }
    Ok(Command::CookTex {
        input: pos.remove(0),
        output: pos.remove(0),
        psm,
    })
}

fn parse_cook_mesh(args: &[&str]) -> Result<Command, CliError> {
    if args.len() < 2 {
        return Err(CliError::MissingArgument("<in.glb> <out.ps2mesh>"));
    }
    Ok(Command::CookMesh {
        input: PathBuf::from(args[0]),
        output: PathBuf::from(args[1]),
    })
}

fn parse_cook_audio(args: &[&str]) -> Result<Command, CliError> {
    let mut pos = Vec::new();
    let mut looping = false;
    for &arg in args {
        match arg {
            "--loop" => looping = true,
            flag if flag.starts_with("--") => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<in.wav> <out.vag>"));
    }
    Ok(Command::CookAudio {
        input: pos.remove(0),
        output: pos.remove(0),
        looping,
    })
}

fn parse_cook_font(args: &[&str]) -> Result<Command, CliError> {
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
                    .map_err(|_| CliError::UnknownFlag(val.to_string()))?;
            }
            flag if flag.starts_with("--") => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<in.ttf|otf> <out.ps2font>"));
    }
    Ok(Command::CookFont {
        input: pos.remove(0),
        output: pos.remove(0),
        size,
    })
}

fn parse_pack(args: &[&str]) -> Result<Command, CliError> {
    if args.len() < 2 {
        return Err(CliError::MissingArgument("<out.rpak> <asset1> [...]"));
    }
    Ok(Command::Pack {
        output: PathBuf::from(args[0]),
        inputs: args[1..].iter().map(PathBuf::from).collect(),
    })
}

fn parse_iso(args: &[&str]) -> Result<Command, CliError> {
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
            flag if flag.starts_with("--") => return Err(CliError::UnknownFlag(flag.to_string())),
            p => pos.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if pos.len() < 2 {
        return Err(CliError::MissingArgument("<boot.elf> <out.iso>"));
    }
    Ok(Command::Iso {
        boot_elf: pos.remove(0),
        output: pos.remove(0),
        vmode,
        extra_files,
    })
}
