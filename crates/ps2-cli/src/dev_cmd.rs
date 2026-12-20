//! Interactive development workflow (`rps2 dev`): build, PCSX2 PINE status check & `--watch` loop.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use ps2_debug_bridge::pine::PineClient;

use crate::builder::{build_and_verify, resolve_manifest_path};
use crate::runner::spawn_elf_in_emulator;

pub fn run_dev(
    manifest: &Path,
    pcsx2: Option<&Path>,
    release: bool,
    watch: bool,
) -> Result<String, String> {
    let manifest = resolve_manifest_path(manifest);
    let art = build_and_verify(&manifest, release)?;
    let mut summary = format!(
        "DEV build PASS: {} (entry=0x{:08X}, {} insns)",
        art.elf_path.display(),
        art.report.entry_point,
        art.report.instructions_scanned
    );

    match spawn_elf_in_emulator(&art.elf_path, pcsx2) {
        Ok(pid) => {
            summary.push_str(&format!("\n  Launched PCSX2 (PID {pid})"));
            std::thread::sleep(Duration::from_millis(600));
        }
        Err(e) if pcsx2.is_some() => return Err(format!("failed to launch PCSX2: {e}")),
        Err(e) => summary.push_str(&format!("\n  Note: PCSX2 not launched ({e})")),
    }

    if let Ok(mut pine) = PineClient::connect_default() {
        if let (Ok(st), Ok(ver)) = (pine.status(), pine.version()) {
            let title = pine.game_title().unwrap_or_default();
            summary.push_str(&format!(
                "\n  PCSX2 PINE connected ({ver}): status={st:?}, title=\"{title}\""
            ));
        }
    }

    if !watch {
        return Ok(summary);
    }

    println!("{summary}\n  Watching src/, assets/, and Cargo.toml for changes (Ctrl+C to stop)...");
    let proj_dir = manifest.parent().unwrap_or_else(|| Path::new("."));
    let mut last_stamp = latest_mtime(proj_dir);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let cur = latest_mtime(proj_dir);
        if cur > last_stamp {
            last_stamp = cur;
            match build_and_verify(&manifest, release) {
                Ok(rebuilt) => println!(
                    "[rps2 dev] Rebuilt PASS: {} ({} insns)",
                    rebuilt.elf_path.display(),
                    rebuilt.report.instructions_scanned
                ),
                Err(e) => eprintln!("[rps2 dev] Build error: {e}"),
            }
        }
    }
}

fn latest_mtime_recursive(dir: &Path, newest: &mut SystemTime) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                latest_mtime_recursive(&path, newest);
            } else if let Ok(t) = meta.modified() {
                if t > *newest {
                    *newest = t;
                }
            }
        }
    }
}

fn latest_mtime(root: &Path) -> SystemTime {
    let mut newest = SystemTime::UNIX_EPOCH;
    if let Ok(meta) = fs::metadata(root.join("Cargo.toml")) {
        if let Ok(t) = meta.modified() {
            if t > newest {
                newest = t;
            }
        }
    }
    for sub in ["src", "assets", "irx"] {
        latest_mtime_recursive(&root.join(sub), &mut newest);
    }
    newest
}
