//! Unified SDK verification command (`rps2 verify`): workspace clippy, unit tests, and MIPS ELF builds.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::builder::{build_and_verify_with_target_dir, find_workspace_root};
use crate::irx_cmd::build_irx_and_verify;

fn run_cargo(root: &Path, args: &[&str]) -> Result<(), String> {
    let status = Command::new("cargo")
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|e| format!("failed to launch cargo {:?}: {e}", args))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo {:?} exited with {status}", args))
    }
}

pub fn validate_example_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("example name cannot be empty".to_string());
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(format!(
            "invalid example name '{name}': expected a single directory name under examples/"
        )),
    }
}

fn discover_examples(root: &Path) -> Result<Vec<PathBuf>, String> {
    let examples_dir = root.join("examples");
    let rd = fs::read_dir(&examples_dir)
        .map_err(|e| format!("cannot read '{}': {e}", examples_dir.display()))?;
    let mut manifests = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path().join("Cargo.toml");
        if p.is_file() {
            manifests.push(p);
        }
    }
    manifests.sort();
    Ok(manifests)
}

fn discover_irx_crates(root: &Path) -> Result<Vec<PathBuf>, String> {
    let iop_dir = root.join("iop");
    if !iop_dir.is_dir() {
        return Ok(Vec::new());
    }
    let rd = fs::read_dir(&iop_dir)
        .map_err(|e| format!("cannot read '{}': {e}", iop_dir.display()))?;
    let mut manifests = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path().join("Cargo.toml");
        if p.is_file() {
            manifests.push(p);
        }
    }
    manifests.sort();
    Ok(manifests)
}

pub fn run_verify(workspace_only: bool, example: Option<&str>) -> Result<String, String> {
    let root = find_workspace_root()?;
    if let Some(name) = example {
        validate_example_name(name)?;
    }

    println!("[rps2 verify] 1/4 cargo clippy --workspace --all-targets -- -D warnings");
    run_cargo(&root, &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])?;

    println!("[rps2 verify] 2/4 cargo test --workspace");
    run_cargo(&root, &["test", "--workspace"])?;

    if workspace_only {
        return Ok("PASS: workspace clippy + tests clean (--workspace)".to_string());
    }

    let manifests = if let Some(name) = example {
        let p = root.join("examples").join(name).join("Cargo.toml");
        if !p.is_file() {
            return Err(format!("example manifest not found: {}", p.display()));
        }
        vec![p]
    } else {
        discover_examples(&root)?
    };

    // Share one target dir across example builds so `build-std=core` and SDK crates compile once.
    let shared_target = root.join("target").join("ps2-examples");
    println!("[rps2 verify] 3/4 building, clippy-checking & verifying {} PS2 example(s)", manifests.len());
    let mut verified = 0usize;
    for manifest in &manifests {
        let label = manifest
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| manifest.display().to_string());
        println!("  -> building example '{label}'...");
        let art = build_and_verify_with_target_dir(manifest, true, Some(&shared_target))
            .map_err(|e| format!("example '{label}' failed: {e}"))?;
        println!(
            "     OK: {} ({} insns, {} R5900 legalized)",
            art.elf_path.display(),
            art.report.instructions_scanned,
            art.legalized.total()
        );
        verified += 1;
    }

    let irx_manifests = if example.is_some() {
        Vec::new()
    } else {
        discover_irx_crates(&root)?
    };
    let mut irx_verified = 0usize;
    if !irx_manifests.is_empty() {
        println!("[rps2 verify] 4/4 building & verifying {} native IOP IRX driver(s)", irx_manifests.len());
        for manifest in &irx_manifests {
            let label = manifest
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| manifest.display().to_string());
            println!("  -> building IRX '{label}'...");
            let art = build_irx_and_verify(manifest, None, true)
                .map_err(|e| format!("IRX '{label}' failed: {e}"))?;
            println!(
                "     OK: {} ({} bytes, {} MIPS1 insns, {} relocs)",
                art.irx_path.display(),
                art.stats.irx_bytes,
                art.report.instruction_count,
                art.stats.reloc_count
            );
            irx_verified += 1;
        }
    }

    Ok(format!(
        "PASS: workspace clippy + tests + {verified} PS2 example ELF(s) + {irx_verified} native IOP IRX driver(s) verified"
    ))
}
