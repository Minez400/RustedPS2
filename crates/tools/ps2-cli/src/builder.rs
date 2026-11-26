use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use ps2_elf_check::{
    legalize_r5900_elf_in_place, verify_elf_bytes, LegalizeStats, VerificationReport,
};

#[derive(Debug)]
pub struct BuildArtifact {
    pub elf_path: PathBuf,
    pub legalized: LegalizeStats,
    pub report: VerificationReport,
}

/// Extracts `[package] name = "..."` from a Cargo.toml file without external TOML dependencies.
pub fn parse_package_name_from_cargo_toml(content: &str) -> Option<String> {
    let mut in_package = false;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_package = line == "[package]";
            continue;
        }
        if in_package {
            if let Some(rest) = line.strip_prefix("name") {
                let rest = rest.trim_start();
                if let Some(val) = rest.strip_prefix('=') {
                    let val = val.trim();
                    if let Some(stripped) = val.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                        return Some(stripped.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Strips the Windows `\\?\` verbatim UNC prefix returned by `Path::canonicalize`,
/// which breaks MinGW `ld` when compiling host build scripts on Windows GNU toolchains.
pub fn normalize_host_path(path: PathBuf) -> PathBuf {
    if let Some(s) = path.to_str() {
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    path
}

/// Walks upward from `start` until it finds `toolchains/targets/mipsel-sony-ps2-llvm.json`.
pub fn locate_target_spec(start: &Path) -> Result<PathBuf, String> {
    if let Ok(root) = find_workspace_root_from(start) {
        return Ok(root.join("toolchains/targets/mipsel-sony-ps2-llvm.json"));
    }
    let root = find_workspace_root()?;
    Ok(root.join("toolchains/targets/mipsel-sony-ps2-llvm.json"))
}

/// Locates the RustedPS2 SDK workspace root from CWD or the `rps2` binary location.
pub fn find_workspace_root() -> Result<PathBuf, String> {
    if let Ok(cwd) = std::env::current_dir() {
        if let Ok(root) = find_workspace_root_from(&cwd) {
            return Ok(root);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(root) = find_workspace_root_from(&exe) {
            return Ok(root);
        }
    }
    Err("could not locate RustedPS2 workspace root (toolchains/targets/mipsel-sony-ps2-llvm.json)".into())
}

fn find_workspace_root_from(start: &Path) -> Result<PathBuf, String> {
    let mut cur = normalize_host_path(
        start
            .canonicalize()
            .map_err(|e| format!("failed to canonicalize '{}': {e}", start.display()))?,
    );
    if cur.is_file() {
        cur.pop();
    }
    loop {
        if cur
            .join("toolchains/targets/mipsel-sony-ps2-llvm.json")
            .is_file()
        {
            return Ok(normalize_host_path(cur));
        }
        if !cur.pop() {
            return Err("workspace root not found".into());
        }
    }
}

pub fn build_and_verify(manifest: &Path, release: bool) -> Result<BuildArtifact, String> {
    let manifest_abs = normalize_host_path(
        manifest
            .canonicalize()
            .map_err(|e| format!("manifest '{}' not found: {e}", manifest.display()))?,
    );
    let toml_text = fs::read_to_string(&manifest_abs)
        .map_err(|e| format!("failed to read '{}': {e}", manifest_abs.display()))?;
    let pkg_name = parse_package_name_from_cargo_toml(&toml_text)
        .ok_or_else(|| format!("could not find [package] name in '{}'", manifest_abs.display()))?;
    let target_spec = locate_target_spec(&manifest_abs)?;
    if let Some(project_dir) = manifest_abs.parent() {
        if project_dir.join("assets").is_dir() {
            cook_project_assets(project_dir, PipelineOptions::default())?;
        }
    }

    let mut cmd = ProcessCommand::new("cargo");
    cmd.arg("+nightly")
        .arg("build")
        .arg("--manifest-path")
        .arg(&manifest_abs)
        .arg("--target")
        .arg(&target_spec)
        .arg("-Z")
        .arg("build-std=core")
        .arg("-Z")
        .arg("build-std-features=compiler-builtins-mem")
        .arg("-Z")
        .arg("json-target-spec");
    if release {
        cmd.arg("--release");
    }

    let status = cmd
        .status()
        .map_err(|e| format!("failed to execute cargo +nightly: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build failed with status {status}"));
    }

    let profile_dir = if release { "release" } else { "debug" };
    let crate_dir = manifest_abs
        .parent()
        .ok_or_else(|| "invalid manifest path".to_string())?;
    let raw_bin = crate_dir
        .join("target")
        .join("mipsel-sony-ps2-llvm")
        .join(profile_dir)
        .join(&pkg_name);

    let mut bytes = fs::read(&raw_bin)
        .map_err(|e| format!("built ELF '{}' not readable: {e}", raw_bin.display()))?;
    let legalized = legalize_r5900_elf_in_place(&mut bytes)
        .map_err(|e| format!("R5900 legalizer failed on '{}': {e}", raw_bin.display()))?;
    let report = verify_elf_bytes(&bytes)
        .map_err(|e| format!("ELF parsing failed on '{}': {e}", raw_bin.display()))?;

    if !report.is_clean() {
        let mut msg = format!(
            "R5900 safety verification FAILED ({} violation(s)):",
            report.violations.len()
        );
        for v in &report.violations {
            msg.push_str(&format!("\n  - {v}"));
        }
        return Err(msg);
    }

    let elf_path = raw_bin.with_extension("elf");
    fs::write(&elf_path, &bytes)
        .map_err(|e| format!("failed to write '{}': {e}", elf_path.display()))?;

    Ok(BuildArtifact {
        elf_path,
        legalized,
        report,
    })
}
