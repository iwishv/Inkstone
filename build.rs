fn main() {
    use std::{env, path::PathBuf, process::Command};
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rerun-if-changed=src/research/reader.m");
    let obj = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("reader.o");
    let mut clang = Command::new("xcrun");
    clang
        .args(["clang", "-fobjc-arc", "-c", "src/research/reader.m", "-o"])
        .arg(&obj);
    if env::var_os("CARGO_FEATURE_LAYOUT_TEST").is_some() {
        clang.arg("-DINKSTONE_TEST");
    }
    assert!(clang.status().unwrap().success());
    println!("cargo:rustc-link-arg={}", obj.display());
    println!("cargo:rustc-link-lib=framework=PDFKit");
    println!("cargo:rustc-link-lib=framework=AppKit");
}
