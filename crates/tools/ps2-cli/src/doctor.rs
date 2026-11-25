use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

#[derive(Clone, Debug)]
pub struct CheckItem {
    pub name: &'static str,
    pub ok: bool,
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

pub fn find_pcsx2(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(env_path) = std::env::var("PCSX2_PATH") {
        let p = PathBuf::from(env_path);
        if p.exists() {
            return Some(p);
        }
    }
    for name in ["pcsx2-qt", "pcsx2", "pcsx2-qt.exe", "pcsx2.exe"] {
        if let Some(found) = which_in_path(name) {
            return Some(found);
        }
    }
    None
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
        detail: nightly_ver.unwrap_or_else(|| "MISSING (install with: rustup toolchain install nightly)".into()),
    });

    let components = run_capture("rustup", &["component", "list", "--toolchain", "nightly", "--installed"])
        .unwrap_or_default();
    let has_rust_src = components.lines().any(|l| l.starts_with("rust-src"));
    items.push(CheckItem {
        name: "rust-src (nightly)",
        ok: has_rust_src,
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
        detail: if has_llvm_tools {
            "installed".into()
        } else {
            "MISSING (install with: rustup component add llvm-tools-preview --toolchain nightly)".into()
        },
    });

    let pcsx2 = find_pcsx2(None);
    items.push(CheckItem {
        name: "PCSX2 Emulator",
        ok: pcsx2.is_some(),
        detail: match pcsx2 {
            Some(p) => p.display().to_string(),
            None => "not found in PATH or PCSX2_PATH (optional for build; required for `rps2 run`)".into(),
        },
    });

    items
}
