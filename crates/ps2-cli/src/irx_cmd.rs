//! Pure-Rust PlayStation 2 IOP `.irx` build, packaging, and verification commands (`rps2 build-irx`, `rps2 check-irx`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use ps2_irx::{pack_elf_to_irx, verify_irx_bytes, IrxPackConfig, IrxPackStats, IrxVerifyReport};

use crate::builder::{
    find_workspace_root, normalize_host_path, parse_package_name_from_cargo_toml,
};

#[derive(Debug)]
pub struct IrxBuildArtifact {
    pub irx_path: PathBuf,
    pub stats: IrxPackStats,
    pub report: IrxVerifyReport,
}

fn resolve_iop_manifest(input: &Path) -> PathBuf {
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
        let local_iop = Path::new("iop").join(input).join("Cargo.toml");
        if local_iop.is_file() {
            return local_iop;
        }
        if let Ok(root) = find_workspace_root() {
            let sdk_iop = root.join("iop").join(input).join("Cargo.toml");
            if sdk_iop.is_file() {
                return sdk_iop;
            }
        }
    }
    if input.file_name().is_some_and(|n| n == "Cargo.toml") {
        input.to_path_buf()
    } else {
        input.join("Cargo.toml")
    }
}

fn locate_iop_toolchain(start: &Path) -> Result<(PathBuf, PathBuf), String> {
    let root = find_workspace_root().or_else(|_| {
        let mut cur = start.to_path_buf();
        if cur.is_file() {
            cur.pop();
        }
        loop {
            if cur
                .join("toolchains/targets/mipsel-sony-ps2-iop.json")
                .is_file()
            {
                return Ok(cur);
            }
            if !cur.pop() {
                return Err(
                    "could not locate toolchains/targets/mipsel-sony-ps2-iop.json".to_string(),
                );
            }
        }
    })?;
    let target = root.join("toolchains/targets/mipsel-sony-ps2-iop.json");
    let linkscript = root.join("toolchains/linkscripts/ps2_iop.ld");
    if !target.is_file() {
        return Err(format!("IOP target spec missing: {}", target.display()));
    }
    if !linkscript.is_file() {
        return Err(format!("IOP linker script missing: {}", linkscript.display()));
    }
    Ok((normalize_host_path(target), normalize_host_path(linkscript)))
}

/// Compiles a Rust IOP crate targeting `mipsel-sony-ps2-iop.json`, packages it into a
/// PlayStation 2 `.irx` binary via `ps2-irx`, and verifies MIPS I legality and relocations.
pub fn build_irx_and_verify(
    manifest: &Path,
    out_override: Option<&Path>,
    release: bool,
) -> Result<IrxBuildArtifact, String> {
    let resolved = resolve_iop_manifest(manifest);
    let manifest_abs = normalize_host_path(
        resolved
            .canonicalize()
            .map_err(|e| format!("IOP manifest '{}' not found: {e}", resolved.display()))?,
    );
    let toml_text = fs::read_to_string(&manifest_abs)
        .map_err(|e| format!("failed to read '{}': {e}", manifest_abs.display()))?;
    let pkg_name = parse_package_name_from_cargo_toml(&toml_text)
        .ok_or_else(|| format!("missing [package] name in '{}'", manifest_abs.display()))?;
    let (target_spec, linkscript) = locate_iop_toolchain(&manifest_abs)?;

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

    let ld_clean = linkscript.to_string_lossy().replace('\\', "/");
    let flags = [
        "-C".to_string(),
        format!("link-arg=-T{ld_clean}"),
        "-C".to_string(),
        "relocation-model=static".to_string(),
        "-Z".to_string(),
        "unstable-options".to_string(),
        "-C".to_string(),
        "panic=immediate-abort".to_string(),
    ];
    cmd.env_remove("RUSTFLAGS");
    cmd.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"));

    let status = cmd
        .status()
        .map_err(|e| format!("failed to execute cargo +nightly for IOP: {e}"))?;
    if !status.success() {
        return Err(format!("cargo IOP build failed with status {status}"));
    }

    let profile_dir = if release { "release" } else { "debug" };
    let crate_dir = manifest_abs
        .parent()
        .ok_or_else(|| "invalid IOP manifest path".to_string())?;
    let target_root = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate_dir.join("target"));
    let raw_bin = target_root
        .join("mipsel-sony-ps2-iop")
        .join(profile_dir)
        .join(&pkg_name);

    let elf_bytes = fs::read(&raw_bin)
        .map_err(|e| format!("built IOP ELF '{}' not readable: {e}", raw_bin.display()))?;
    let (irx_bytes, stats) = pack_elf_to_irx(&elf_bytes, &IrxPackConfig::default())
        .map_err(|e| format!("IRX packaging failed on '{}': {e}", raw_bin.display()))?;
    let report = verify_irx_bytes(&irx_bytes)
        .map_err(|e| format!("IRX verification FAILED on '{}': {e}", raw_bin.display()))?;

    let irx_path = out_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| raw_bin.with_extension("irx"));
    if let Some(parent) = irx_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&irx_path, &irx_bytes)
        .map_err(|e| format!("failed to write '{}': {e}", irx_path.display()))?;

    Ok(IrxBuildArtifact {
        irx_path,
        stats,
        report,
    })
}

/// Validates an existing `.irx` binary on disk and formats a concise summary report.
pub fn run_check_irx(path: &Path) -> Result<String, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    let rep = verify_irx_bytes(&bytes).map_err(|e| format!("IRX FAIL: {e}"))?;
    Ok(format!(
        "PASS: {} ({} bytes) | mod='{}' v{}.{:02} | entry=0x{:04X} | text=0x{:X} data=0x{:X} bss=0x{:X} | {} MIPS1 insns | {} relocs | {} imports / {} exports",
        path.display(),
        rep.total_bytes,
        rep.header.name,
        rep.header.version_bcd >> 8,
        rep.header.version_bcd & 0xFF,
        rep.header.entry,
        rep.header.text_size,
        rep.header.data_size,
        rep.header.bss_size,
        rep.instruction_count,
        rep.reloc_count,
        rep.import_tables,
        rep.export_tables,
    ))
}
