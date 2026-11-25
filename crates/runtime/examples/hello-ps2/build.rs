use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ld_script = manifest_dir
        .join("../../../../toolchains/linkscripts/ps2_ee.ld")
        .canonicalize()
        .expect("ps2_ee.ld linker script must exist");
    println!("cargo:rerun-if-changed={}", ld_script.display());
    println!("cargo:rustc-link-arg=-T{}", ld_script.display());
}
