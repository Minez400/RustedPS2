use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

use crate::builder::{build_and_verify, BuildArtifact};
use crate::doctor::find_pcsx2;

fn prepare_emulator_launch(
    manifest: &Path,
    pcsx2_override: Option<&Path>,
    release: bool,
) -> Result<(BuildArtifact, PathBuf), String> {
    let artifact = build_and_verify(manifest, release)?;
    println!(
        "Built & verified R5900 ELF: {} (entry 0x{:08X}, {} insns, {} COP1 f32 ops)",
        artifact.elf_path.display(),
        artifact.report.entry_point,
        artifact.report.instructions_scanned,
        artifact.report.single_float_insns
    );

    let Some(pcsx2_bin) = find_pcsx2(pcsx2_override) else {
        return Err(format!(
            "PCSX2 executable not found automatically. Pass --pcsx2 <path/to/pcsx2-qt.exe>, or set PCSX2_PATH.\nELF is ready at: {}",
            artifact.elf_path.display()
        ));
    };

    Ok((artifact, pcsx2_bin))
}

/// Builds and launches the project ELF in PCSX2, blocking until the emulator exits (CLI `rps2 run`).
pub fn run_in_emulator(
    manifest: &Path,
    pcsx2_override: Option<&Path>,
    release: bool,
) -> Result<(), String> {
    let (artifact, pcsx2_bin) = prepare_emulator_launch(manifest, pcsx2_override, release)?;

    // PCSX2 Qt (1.7+/2.x) no longer accepts --elf; pass the ELF as a positional argument.
    let status = ProcessCommand::new(&pcsx2_bin)
        .arg(&artifact.elf_path)
        .status()
        .map_err(|e| format!("failed to launch '{}': {e}", pcsx2_bin.display()))?;

    if !status.success() {
        return Err(format!("PCSX2 exited with status {status}"));
    }
    Ok(())
}

/// Launches an already-built ELF in PCSX2 detached (non-blocking for `rps2 dev`), returning OS PID.
pub fn spawn_elf_in_emulator(
    elf_path: &Path,
    pcsx2_override: Option<&Path>,
) -> Result<u32, String> {
    let Some(pcsx2_bin) = find_pcsx2(pcsx2_override) else {
        return Err(format!(
            "PCSX2 executable not found automatically. Pass --pcsx2 <path/to/pcsx2-qt.exe>, or set PCSX2_PATH.\nELF is ready at: {}",
            elf_path.display()
        ));
    };
    let mut child = ProcessCommand::new(&pcsx2_bin)
        .arg(elf_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to launch '{}': {e}", pcsx2_bin.display()))?;

    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// Builds and launches the project ELF in PCSX2 detached, returning OS PID.
pub fn spawn_in_emulator(
    manifest: &Path,
    pcsx2_override: Option<&Path>,
    release: bool,
) -> Result<u32, String> {
    let (artifact, pcsx2_bin) = prepare_emulator_launch(manifest, pcsx2_override, release)?;
    spawn_elf_in_emulator(&artifact.elf_path, Some(&pcsx2_bin))
}
