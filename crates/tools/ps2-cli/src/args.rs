use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Doctor,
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
       rps2 check-elf <binary.elf>\n\
       rps2 build <path/to/Cargo.toml> [--debug]\n\
       rps2 run <path/to/Cargo.toml> [--pcsx2 <path/to/pcsx2-qt>] [--debug]"
}

pub fn parse_args<S: AsRef<str>>(raw: &[S]) -> Result<Command, CliError> {
    let args: Vec<&str> = raw.iter().map(AsRef::as_ref).collect();
    let Some((&cmd, rest)) = args.split_first() else {
        return Err(CliError::MissingCommand);
    };

    match cmd {
        "doctor" => Ok(Command::Doctor),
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
        other => Err(CliError::UnknownCommand(other.to_string())),
    }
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
