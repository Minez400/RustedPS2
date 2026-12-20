use std::env;
use std::fs;
use std::process::ExitCode;

use ps2_cli::args::{parse_args, usage, Command};
use ps2_cli::builder::build_and_verify;
use ps2_cli::cook_cmd::{
    run_cook_audio, run_cook_auto, run_cook_font, run_cook_mesh, run_cook_tex, run_iso, run_pack,
};
use ps2_cli::dev_cmd::run_dev;
use ps2_cli::doctor::run_doctor;
use ps2_cli::inspect::run_inspect;
use ps2_cli::irx_cmd::{build_irx_and_verify, run_check_irx};
use ps2_cli::proxy::run_proxy;
use ps2_cli::runner::run_in_emulator;
use ps2_cli::scaffold::{scaffold_project, ProjectTemplate};
use ps2_cli::verify_cmd::run_verify;
use ps2_cli::video_cmd::run_cook_video;
use ps2_elf_check::verify_elf_bytes;

fn print_result(res: Result<String, String>) -> ExitCode {
    match res {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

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
        Command::Help => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Command::Version => {
            println!("rps2 {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Command::Doctor => {
            println!("RustedPS2 Toolchain Doctor:");
            let items = run_doctor();
            let mut critical_ok = true;
            for item in &items {
                let tag = if item.ok { "OK" } else { "WARN" };
                println!("  [{tag:4}] {:22} {}", item.name, item.detail);
                if !item.ok && item.critical {
                    critical_ok = false;
                }
            }
            if critical_ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Command::New { dir, template } => print_result(
            ProjectTemplate::parse(&template)
                .and_then(|tpl| scaffold_project(&dir, tpl, None))
                .map(|manifest| format!("Created RustedPS2 project ({template}): {}", manifest.display())),
        ),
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
        Command::CheckIrx { path } => print_result(run_check_irx(&path)),
        Command::BuildIrx {
            manifest,
            output,
            release,
        } => print_result(build_irx_and_verify(&manifest, output.as_deref(), release).map(|art| {
            format!(
                "PASS: {} ({} bytes) | mod='{}' v{}.{:02} | entry=0x{:04X} | text=0x{:X} data=0x{:X} bss=0x{:X} | {} MIPS1 insns | {} relocs | {} imports / {} exports",
                art.irx_path.display(),
                art.stats.irx_bytes,
                art.stats.module_name,
                art.stats.version_bcd >> 8,
                art.stats.version_bcd & 0xFF,
                art.stats.entry,
                art.stats.text_size,
                art.stats.data_size,
                art.stats.bss_size,
                art.report.instruction_count,
                art.stats.reloc_count,
                art.report.import_tables,
                art.report.export_tables,
            )
        })),
        Command::Build { manifest, release } => print_result(
            build_and_verify(&manifest, release).map(|art| {
                format!(
                    "PASS: {} (entry=0x{:08X}, {} insns, {} COP1 f32 ops, {} R5900 COP1 legalized)",
                    art.elf_path.display(),
                    art.report.entry_point,
                    art.report.instructions_scanned,
                    art.report.single_float_insns,
                    art.legalized.total()
                )
            }),
        ),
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
        Command::Dev {
            manifest,
            pcsx2,
            release,
            watch,
        } => print_result(run_dev(&manifest, pcsx2.as_deref(), release, watch)),
        Command::Inspect { path } => print_result(run_inspect(&path)),
        Command::Cook {
            input,
            output,
            psm,
            looping,
            size,
        } => print_result(run_cook_auto(&input, output.as_deref(), psm.as_deref(), looping, size)),
        Command::CookTex { input, output, psm } => print_result(run_cook_tex(&input, &output, &psm)),
        Command::CookMesh { input, output } => print_result(run_cook_mesh(&input, &output)),
        Command::CookAudio {
            input,
            output,
            looping,
        } => print_result(run_cook_audio(&input, &output, looping)),
        Command::CookFont {
            input,
            output,
            size,
        } => print_result(run_cook_font(&input, &output, size)),
        Command::CookVideo {
            input,
            output,
            fps,
            size,
            codec,
        } => print_result(run_cook_video(&input, &output, fps, &size, &codec)),
        Command::Pack { output, inputs } => print_result(run_pack(&output, &inputs)),
        Command::Iso {
            boot_elf,
            output,
            vmode,
            extra_files,
        } => print_result(run_iso(&boot_elf, &output, &vmode, &extra_files)),
        Command::Proxy { port, readability } => print_result(run_proxy(port, readability)),
        Command::Verify {
            workspace_only,
            example,
        } => print_result(run_verify(workspace_only, example.as_deref())),
    }
}
