use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use ps2_elf_check::{
    legalize_r5900_elf_in_place, verify_elf_bytes, LegalizeStats, VerificationReport,
};
use ps2_formats::fnv1a_64;

#[derive(Debug)]
pub struct BuildArtifact {
    pub elf_path: PathBuf,
    pub legalized: LegalizeStats,
    pub report: VerificationReport,
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

/// Optional `[package.metadata.ps2]` settings read directly from `Cargo.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ps2CargoMetadata {
    pub title_id: Option<String>,
    pub host_files: Option<String>,
}

/// Extracts `[package.metadata.ps2]` keys (`title_id`, `host_files`) from a `Cargo.toml`.
pub fn parse_ps2_metadata_from_cargo_toml(content: &str) -> Ps2CargoMetadata {
    let mut meta = Ps2CargoMetadata::default();
    let mut in_meta = false;
    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_meta = line == "[package.metadata.ps2]";
            continue;
        }
        if !in_meta {
            continue;
        }
        let Some((k, raw_v)) = line.split_once('=') else {
            continue;
        };
        let v = raw_v
            .trim()
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(raw_v.trim())
            .trim();
        if v.is_empty() {
            continue;
        }
        match k.trim() {
            "title_id" => meta.title_id = Some(v.to_string()),
            "host_files" => meta.host_files = Some(v.to_string()),
            _ => {}
        }
    }
    meta
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    let Ok(entries) = fs::read_dir(src) else {
        return;
    };
    let _ = fs::create_dir_all(dst);
    for entry in entries.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target);
        } else {
            let _ = fs::copy(&p, &target);
        }
    }
}

/// Extracts `[package] name = "..."` from a Cargo.toml file without external TOML dependencies.
pub fn parse_package_name_from_cargo_toml(content: &str) -> Option<String> {
    let mut in_package = false;
    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line).trim();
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
        if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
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

/// Locates `toolchains/linkscripts/ps2_ee.ld` relative to the SDK workspace root.
pub fn locate_linker_script(start: &Path) -> Result<PathBuf, String> {
    if let Ok(root) = find_workspace_root_from(start) {
        return Ok(root.join("toolchains/linkscripts/ps2_ee.ld"));
    }
    let root = find_workspace_root()?;
    Ok(root.join("toolchains/linkscripts/ps2_ee.ld"))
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

fn hash_file_into(acc: &mut u64, label: &str, path: &Path) {
    *acc ^= fnv1a_64(label);
    if let Ok(bytes) = fs::read(path) {
        *acc = acc.wrapping_mul(1_099_511_628_211);
        for &b in &bytes {
            *acc ^= b as u64;
            *acc = acc.wrapping_mul(1_099_511_628_211);
        }
    }
}

fn hash_irx_dir(acc: &mut u64, prefix: &str, dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.to_ascii_lowercase().ends_with(".irx") {
                    let label = format!("{prefix}/{name}");
                    hash_file_into(acc, &label, &path);
                }
            }
        }
    }
}

pub fn compute_project_sig(project_dir: &Path) -> String {
    let mut acc = fnv1a_64("rustedps2_sig");
    hash_file_into(&mut acc, "Cargo.toml", &project_dir.join("Cargo.toml"));
    hash_file_into(&mut acc, "data.rpak", &project_dir.join("target/cooked/data.rpak"));
    hash_irx_dir(&mut acc, "proj_irx", &project_dir.join("irx"));
    if let Ok(root) = find_workspace_root_from(project_dir).or_else(|_| find_workspace_root()) {
        hash_irx_dir(&mut acc, "sdk_irx", &root.join("toolchains/irx"));
        hash_irx_dir(&mut acc, "sdk_native_irx", &root.join("toolchains/irx/native"));
        hash_file_into(
            &mut acc,
            "ps2_ee.ld",
            &root.join("toolchains/linkscripts/ps2_ee.ld"),
        );
    }
    format!("{acc:016x}")
}

/// Resolves a user-supplied project target (`Cargo.toml`, project directory, or short example name
/// such as `file-manager` inside the SDK repo) into a concrete `Cargo.toml` path.
pub fn resolve_manifest_path(input: &Path) -> PathBuf {
    if input.is_file() {
        return input.to_path_buf();
    }
    if input.is_dir() {
        let candidate = input.join("Cargo.toml");
        if candidate.is_file() {
            return candidate;
        }
    }
    if input.components().count() == 1 {
        let local_ex = Path::new("examples").join(input).join("Cargo.toml");
        if local_ex.is_file() {
            return local_ex;
        }
        if let Ok(root) = find_workspace_root() {
            let sdk_ex = root.join("examples").join(input).join("Cargo.toml");
            if sdk_ex.is_file() {
                return sdk_ex;
            }
        }
    }
    if input.file_name().is_some_and(|n| n == "Cargo.toml") {
        input.to_path_buf()
    } else {
        input.join("Cargo.toml")
    }
}

/// Builds a PlayStation 2 project for R5900 (`mipsel-sony-ps2-llvm.json`), runs `ps2-elf-check`
/// COP1/MIPS R5900 legalization, and verifies binary safety.
pub fn build_and_verify(manifest: &Path, release: bool) -> Result<BuildArtifact, String> {
    build_and_verify_with_target_dir(manifest, release, None)
}

/// Same as [`build_and_verify`], optionally redirecting Cargo's `--target-dir` (e.g. for shared
/// `build-std=core` caching across `rps2 verify` example builds).
pub fn build_and_verify_with_target_dir(
    manifest: &Path,
    release: bool,
    target_dir_override: Option<&Path>,
) -> Result<BuildArtifact, String> {
    let resolved = resolve_manifest_path(manifest);
    let manifest_abs = normalize_host_path(
        resolved
            .canonicalize()
            .map_err(|e| format!("manifest '{}' not found: {e}", resolved.display()))?,
    );
    let toml_text = fs::read_to_string(&manifest_abs)
        .map_err(|e| format!("failed to read '{}': {e}", manifest_abs.display()))?;
    let pkg_name = parse_package_name_from_cargo_toml(&toml_text)
        .ok_or_else(|| format!("could not find [package] name in '{}'", manifest_abs.display()))?;
    let ps2_meta = parse_ps2_metadata_from_cargo_toml(&toml_text);
    let target_spec = locate_target_spec(&manifest_abs)?;
    if let Some(project_dir) = manifest_abs.parent() {
        if project_dir.join("assets").is_dir() {
            cook_project_assets(project_dir, PipelineOptions::default())?;
        } else {
            let stale_rpak = project_dir.join("target/cooked/data.rpak");
            if stale_rpak.is_file() {
                let _ = fs::remove_file(&stale_rpak);
            }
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
    if let Some(dir) = target_dir_override {
        cmd.arg("--target-dir").arg(dir);
    }
    if let Some(project_dir) = manifest_abs.parent() {
        cmd.env("RUSTEDPS2_PROJECT_SIG", compute_project_sig(project_dir));
        if let Ok(ld) = locate_linker_script(&manifest_abs) {
            let ld_clean = normalize_host_path(ld)
                .to_string_lossy()
                .replace('\\', "/");
            let mut flags: Vec<String> = if let Ok(enc) = std::env::var("CARGO_ENCODED_RUSTFLAGS") {
                if enc.is_empty() {
                    Vec::new()
                } else {
                    enc.split('\x1f').map(String::from).collect()
                }
            } else {
                std::env::var("RUSTFLAGS")
                    .unwrap_or_default()
                    .split_whitespace()
                    .map(String::from)
                    .collect()
            };
            if !flags.iter().any(|f| f.contains("ps2_ee.ld")) {
                flags.push("-C".to_string());
                flags.push(format!("link-arg=-T{ld_clean}"));
            }
            cmd.env_remove("RUSTFLAGS");
            cmd.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"));
        }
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
    let target_root = target_dir_override
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from))
        .unwrap_or_else(|| crate_dir.join("target"));
    let raw_bin = target_root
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

    // Auto-stage optional `[package.metadata.ps2] host_files = "..."` and `rustedps2.ini` next to the ELF.
    if let Some(out_dir) = elf_path.parent() {
        if let Some(ref rel_dir) = ps2_meta.host_files {
            let src_dir = crate_dir.join(rel_dir);
            if src_dir.is_dir() {
                copy_dir_recursive(&src_dir, out_dir);
            }
        }
        stage_boot_ini(crate_dir, out_dir);
    }

    Ok(BuildArtifact {
        elf_path,
        legalized,
        report,
    })
}

fn stage_boot_ini(crate_dir: &Path, out_dir: &Path) {
    let dst_ini = out_dir.join("rustedps2.ini");
    let proj_ini = ["rustedps2.ini", "RUSTEDPS2.INI"]
        .into_iter()
        .map(|n| crate_dir.join(n))
        .find(|p| p.is_file());
    if let Some(src) = proj_ini {
        let _ = fs::copy(src, &dst_ini);
        return;
    }
    if !dst_ini.is_file() {
        if let Ok(root) = find_workspace_root_from(crate_dir).or_else(|_| find_workspace_root()) {
            let root_ini = root.join("rustedps2.ini");
            if root_ini.is_file() {
                let _ = fs::copy(root_ini, &dst_ini);
            }
        }
    }
}
