use std::path::PathBuf;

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
}
