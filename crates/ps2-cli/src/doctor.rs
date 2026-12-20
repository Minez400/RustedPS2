use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

#[derive(Clone, Debug)]
pub struct CheckItem {
    pub name: &'static str,
    pub ok: bool,
    pub critical: bool,
    pub detail: String,
}

fn run_capture(program: &str, args: &[&str]) -> Option<String> {
    let output = ProcessCommand::new(program).args(args).output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

const PCSX2_CANDIDATE_NAMES: &[&str] = &[
    "pcsx2-qt.exe",
    "pcsx2-qtx64-avx2.exe",
    "pcsx2-qtx64.exe",
    "pcsx2-qt-avx2.exe",
    "pcsx2.exe",
    "pcsx2-qt",
    "pcsx2",
    "net.pcsx2.PCSX2",
    "PCSX2-qt.AppImage",
    "pcsx2-qt.AppImage",
];

fn match_pcsx2_in_dir(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    for name in PCSX2_CANDIDATE_NAMES {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = fname.to_ascii_lowercase();
        let is_installer = lower.contains("setup")
            || lower.contains("install")
            || lower.contains("unins")
            || lower.contains("updater");
        if !is_installer
            && lower.starts_with("pcsx2")
            && (lower.ends_with(".exe")
                || (cfg!(not(windows))
                    && (!lower.contains('.') || lower.ends_with(".appimage"))))
        {
            return Some(path);
        }
    }
    None
}

/// Resolves PCSX2 deterministically from explicit override, env path, or candidate search roots
/// (checking both each root directly and immediate `pcsx2*` subdirectories such as extracted GitHub zips).
pub fn find_pcsx2_in_roots(
    explicit: Option<&Path>,
    env_override: Option<&Path>,
    search_roots: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Some(p) = env_override {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    for root in search_roots {
        if let Some(found) = match_pcsx2_in_dir(root) {
            return Some(found);
        }
        let Ok(children) = std::fs::read_dir(root) else {
            continue;
        };
        for child in children.flatten() {
            let child_path = child.path();
            if !child_path.is_dir() {
                continue;
            }
            let Some(name) = child_path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.to_ascii_lowercase().starts_with("pcsx2") {
                if let Some(found) = match_pcsx2_in_dir(&child_path) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn default_pcsx2_search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(var) {
            let b = PathBuf::from(base);
            roots.push(b.join("PCSX2"));
            roots.push(b);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let l = PathBuf::from(local);
        roots.push(l.join("Programs").join("PCSX2"));
        roots.push(l.join("Programs"));
        roots.push(l.join("PCSX2"));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(profile);
        roots.push(p.join("Downloads"));
        roots.push(p.join("Desktop"));
        roots.push(p.join("Documents"));
    }
    for fixed in [
        r"C:\Emulators\PCSX2",
        r"C:\Emulators",
        r"D:\Emulators\PCSX2",
        r"D:\Emulators",
        r"C:\PCSX2",
        r"D:\PCSX2",
    ] {
        roots.push(PathBuf::from(fixed));
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            roots.push(h.join(".local/bin"));
            roots.push(h.join(".local/share/flatpak/exports/bin"));
            roots.push(h.join("Applications"));
            roots.push(h.join("Downloads"));
            roots.push(h.join("Emulators"));
        }
        for unix_dir in [
            "/usr/bin",
            "/usr/local/bin",
            "/opt/pcsx2",
            "/opt",
            "/var/lib/flatpak/exports/bin",
            "/Applications/PCSX2.app/Contents/MacOS",
        ] {
            roots.push(PathBuf::from(unix_dir));
        }
    }
    roots
}

pub fn find_pcsx2(explicit: Option<&Path>) -> Option<PathBuf> {
    let env_path = std::env::var("PCSX2_PATH")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);
    if let Some(found) = find_pcsx2_in_roots(explicit, env_path.as_deref(), &[]) {
        return Some(found);
    }
    for name in PCSX2_CANDIDATE_NAMES {
        if let Some(found) = which_in_path(name) {
            return Some(found);
        }
    }
    let roots = default_pcsx2_search_roots();
    find_pcsx2_in_roots(None, None, &roots)
}

fn which_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn run_doctor() -> Vec<CheckItem> {
    let mut items = Vec::new();

    let nightly_ver = run_capture("rustc", &["+nightly", "--version"]);
    items.push(CheckItem {
        name: "Rust Nightly",
        ok: nightly_ver.is_some(),
        critical: true,
        detail: nightly_ver.unwrap_or_else(|| "MISSING (install with: rustup toolchain install nightly)".into()),
    });

    let components = run_capture("rustup", &["component", "list", "--toolchain", "nightly", "--installed"])
        .unwrap_or_default();
    let has_rust_src = components.lines().any(|l| l.starts_with("rust-src"));
    items.push(CheckItem {
        name: "rust-src (nightly)",
        ok: has_rust_src,
        critical: true,
        detail: if has_rust_src {
            "installed".into()
        } else {
            "MISSING (install with: rustup component add rust-src --toolchain nightly)".into()
        },
    });

    let has_llvm_tools = components.lines().any(|l| l.starts_with("llvm-tools"));
    items.push(CheckItem {
        name: "llvm-tools / rust-lld",
        ok: has_llvm_tools,
        critical: true,
        detail: if has_llvm_tools {
            "installed".into()
        } else {
            "MISSING (install with: rustup component add llvm-tools-preview --toolchain nightly)".into()
        },
    });

    let has_clippy = run_capture("cargo", &["clippy", "--version"]).is_some();
    items.push(CheckItem {
        name: "cargo clippy",
        ok: has_clippy,
        critical: false,
        detail: if has_clippy {
            "installed (required for `rps2 verify`)".into()
        } else {
            "not found (optional for build; install with: rustup component add clippy)".into()
        },
    });

    if let Ok(root) = crate::builder::find_workspace_root() {
        let ee_ok = root.join("toolchains/targets/mipsel-sony-ps2-llvm.json").is_file()
            && root.join("toolchains/linkscripts/ps2_ee.ld").is_file();
        items.push(CheckItem {
            name: "PS2 EE Target Spec",
            ok: ee_ok,
            critical: true,
            detail: if ee_ok {
                root.join("toolchains/targets/mipsel-sony-ps2-llvm.json")
                    .display()
                    .to_string()
            } else {
                "MISSING toolchains/targets/mipsel-sony-ps2-llvm.json or ps2_ee.ld".into()
            },
        });

        let audio_irx_ok = root.join("toolchains/irx/native/rps2-audio.irx").is_file();
        items.push(CheckItem {
            name: "Native IRX Drivers",
            ok: audio_irx_ok,
            critical: false,
            detail: if audio_irx_ok {
                "toolchains/irx/native/*.irx present".into()
            } else {
                "rps2-audio.irx not found in toolchains/irx/native/ (run `rps2 build-irx iop/rps2-audio`)".into()
            },
        });
    }

    let pcsx2 = find_pcsx2(None);
    items.push(CheckItem {
        name: "PCSX2 Emulator",
        ok: pcsx2.is_some(),
        critical: false,
        detail: match pcsx2 {
            Some(p) => p.display().to_string(),
            None => "not found in PATH or PCSX2_PATH (optional for build; required for `rps2 run`)".into(),
        },
    });

    items
}
