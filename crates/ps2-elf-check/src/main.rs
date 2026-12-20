use std::env;
use std::fs;
use std::process::ExitCode;

use ps2_elf_check::verify_elf_bytes;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("Usage: ps2-elf-check <path/to/binary.elf>");
        return ExitCode::from(2);
    };

    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(err) => {
            eprintln!("error: failed to read '{path}': {err}");
            return ExitCode::from(2);
        }
    };

    match verify_elf_bytes(&bytes) {
        Ok(report) => {
            println!("ps2-elf-check: {path}");
            println!("  Entry point       : 0x{:08X}", report.entry_point);
            println!("  Instructions      : {}", report.instructions_scanned);
            println!("  COP1 f32 ops      : {}", report.single_float_insns);
            println!(
                "  NOP-padded loops  : {}",
                report.short_loops_with_nop_delay
            );
            if report.is_clean() {
                println!("  Status            : PASS (R5900 hardware safe)");
                ExitCode::SUCCESS
            } else {
                eprintln!(
                    "  Status            : FAIL ({} violation(s))",
                    report.violations.len()
                );
                for v in &report.violations {
                    eprintln!("    - {v}");
                }
                ExitCode::FAILURE
            }
        }
        Err(err) => {
            eprintln!("error: {path}: {err}");
            ExitCode::FAILURE
        }
    }
}
