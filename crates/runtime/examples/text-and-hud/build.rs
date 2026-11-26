use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let canonical = manifest_dir
        .join("../../../../toolchains/linkscripts/ps2_ee.ld")
        .canonicalize()
        .expect("ps2_ee.ld linker script must exist");
    let ld_script = match canonical.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(stripped) => PathBuf::from(stripped),
        None => canonical,
    };
    println!("cargo:rerun-if-changed={}", ld_script.display());
    println!("cargo:rustc-link-arg=-T{}", ld_script.display());

    let cooked_rpak = Path::new("target/cooked/data.rpak");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=target/cooked/data.rpak");
    if cooked_rpak.is_file() {
        let abs = std::fs::canonicalize(cooked_rpak).expect("canonical data.rpak");
        let clean = abs
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .replace('\\', "/");
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
        let rs = format!("pub static RPAK_BYTES: &[u8] = include_bytes!(\"{clean}\");\n");
        let _ = std::fs::write(out_dir.join("rustedps2_rpak.rs"), rs);
    }
}
