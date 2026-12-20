//! CLI command enum, error type, and formatted usage text for `rps2`.

use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Doctor,
    New {
        dir: PathBuf,
        template: String,
    },
    CheckElf {
        path: PathBuf,
    },
    CheckIrx {
        path: PathBuf,
    },
    BuildIrx {
        manifest: PathBuf,
        output: Option<PathBuf>,
        release: bool,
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
    Dev {
        manifest: PathBuf,
        pcsx2: Option<PathBuf>,
        release: bool,
        watch: bool,
    },
    Inspect {
        path: PathBuf,
    },
    Cook {
        input: PathBuf,
        output: Option<PathBuf>,
        psm: Option<String>,
        looping: bool,
        size: u16,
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
    CookVideo {
        input: PathBuf,
        output: PathBuf,
        fps: u32,
        size: String,
        codec: String,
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
    Proxy {
        port: u16,
        readability: bool,
    },
    Verify {
        workspace_only: bool,
        example: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliError {
    MissingCommand,
    UnknownCommand(String),
    MissingArgument(&'static str),
    UnknownFlag(String),
    InvalidValue(&'static str, String),
    UnexpectedArgument(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCommand => write!(f, "missing subcommand"),
            Self::UnknownCommand(cmd) => write!(f, "unknown subcommand '{cmd}'"),
            Self::MissingArgument(arg) => write!(f, "missing required argument: {arg}"),
            Self::UnknownFlag(flag) => write!(f, "unknown option '{flag}'"),
            Self::InvalidValue(flag, val) => write!(f, "invalid value '{val}' for {flag}"),
            Self::UnexpectedArgument(arg) => write!(f, "unexpected argument '{arg}'"),
        }
    }
}

pub fn usage() -> &'static str {
    "RustedPS2 CLI (rps2)\n\
     \n\
     Core commands (project path is optional; defaults to current dir):\n\
       rps2 new <dir> [-t|--template 3d|2d|app]\n\
       rps2 build [dir|Cargo.toml|example] [-d|--debug]\n\
       rps2 run [dir|Cargo.toml|example] [--pcsx2 <exe>] [-d|--debug]\n\
       rps2 dev [dir|Cargo.toml|example] [-w|--watch] [--pcsx2 <exe>] [-d|--debug]\n\
       rps2 doctor\n\
     \n\
     Assets & tools:\n\
       rps2 cook [file|project_dir] [out] [--psm psmt8|psmt4|psmct32] [--loop] [--size 20]\n\
       rps2 cook-video <in.(mp4|mkv|avi)> [out.ps2vid] [--fps 24] [--size 320x240] [--codec mjpeg|mpeg2]\n\
       rps2 pack <out.rpak> <asset1> [asset2 ...]\n\
       rps2 iso <boot.elf> [out.iso] [--vmode ntsc|pal] [--pack <file>]...\n\
       rps2 inspect <artifact.(elf|irx|rpak|ps2tex|ps2mesh)>\n\
       rps2 check-elf <binary.elf>\n\
       rps2 build-irx [dir|Cargo.toml|iop_mod] [--out <out.irx>] [-d|--debug]\n\
       rps2 check-irx <module.irx>\n\
       rps2 proxy [--port 8080] [--readability]\n\
       rps2 verify [--workspace] [--example <name>]\n\
       rps2 --help | --version"
}
