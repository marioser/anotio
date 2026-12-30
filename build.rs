// LAME's __builtin_cpu_supports needs __cpu_model from clang's runtime, which rustc (-nodefaultlibs) does not link.
use std::{env, process::Command};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let var = |key| env::var(key).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "macos" || var("CARGO_CFG_TARGET_ARCH") != "x86_64" {
        return;
    }
    let clang = Command::new("clang")
        .arg("-print-resource-dir")
        .output()
        .expect("cannot run clang; install the Xcode Command Line Tools");
    assert!(
        clang.status.success(),
        "clang -print-resource-dir failed: {}",
        String::from_utf8_lossy(&clang.stderr)
    );
    let dir = String::from_utf8_lossy(&clang.stdout);
    println!(
        "cargo::rustc-link-arg={}/lib/darwin/libclang_rt.osx.a",
        dir.trim()
    );
}
