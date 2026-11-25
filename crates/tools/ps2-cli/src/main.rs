use std::env;
use std::fs;
use std::process::ExitCode;

use ps2_cli::args::{parse_args, usage, Command};
use ps2_cli::builder::build_and_verify;
use ps2_cli::doctor::run_doctor;
use ps2_cli::runner::run_in_emulator;
use ps2_elf_check::verify_elf_bytes;

fn main() -> ExitCode {
    let raw: Vec<String> = env::args().skip(1).collect();
    let cmd = match parse_args(&raw) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error: {err}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };

    match cmd {
        Command::Doctor => {
            println!("RustedPS2 Toolchain Doctor:");
            let items = run_doctor();
            let mut critical_ok = true;
            for item in &items {
                let tag = if item.ok { "OK" } else { "WARN" };
                println!("  [{tag:4}] {:22} {}", item.name, item.detail);
                if !item.ok && item.name != "PCSX2 Emulator" {
                    critical_ok = false;
                }
            }
            if critical_ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Command::CheckElf { path } => {
            let bytes = match fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("error: failed to read '{}': {e}", path.display());
                    return ExitCode::FAILURE;
                }
            };
            match verify_elf_bytes(&bytes) {
                Ok(report) => {
                    println!(
                        "{}: entry=0x{:08X}, insns={}, f32_ops={}, nop_loops={}",
                        path.display(),
                        report.entry_point,
                        report.instructions_scanned,
                        report.single_float_insns,
                        report.short_loops_with_nop_delay
                    );
                    if report.is_clean() {
                        println!("PASS (R5900 hardware safe)");
                        ExitCode::SUCCESS
                    } else {
                        for v in &report.violations {
                            eprintln!("  - {v}");
                        }
                        ExitCode::FAILURE
                    }
                }
                Err(err) => {
                    eprintln!("error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Command::Build { manifest, release } => match build_and_verify(&manifest, release) {
            Ok(art) => {
                println!(
                    "PASS: {} (entry=0x{:08X}, {} insns, {} COP1 f32 ops)",
                    art.elf_path.display(),
                    art.report.entry_point,
                    art.report.instructions_scanned,
                    art.report.single_float_insns
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
        Command::Run {
            manifest,
            pcsx2,
            release,
        } => match run_in_emulator(&manifest, pcsx2.as_deref(), release) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
    }
}
