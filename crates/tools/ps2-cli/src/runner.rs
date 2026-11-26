use std::path::Path;
use std::process::Command as ProcessCommand;

use crate::builder::build_and_verify;
use crate::doctor::find_pcsx2;

pub fn run_in_emulator(
    manifest: &Path,
    pcsx2_override: Option<&Path>,
    release: bool,
) -> Result<(), String> {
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
            "PCSX2 executable not found automatically. Click 'Browse PCSX2...' in Studio (saved to %APPDATA%\\RustedPS2\\studio.cfg), pass --pcsx2 <path/to/pcsx2-qt.exe>, or set PCSX2_PATH.\nELF is ready at: {}",
            artifact.elf_path.display()
        ));
    };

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
