//! Puts the icon and the manifest into the program.

use std::{env, path::Path, process::Command};

fn main() {
    println!("cargo::rerun-if-changed=wiqaya.rc");
    println!("cargo::rerun-if-changed=wiqaya.manifest");
    println!("cargo::rerun-if-changed=../assets/wiqaya.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("wiqaya.res.o");
    let done = Command::new("x86_64-w64-mingw32-windres").arg("wiqaya.rc").arg(&out).status();
    assert!(done.is_ok_and(|s| s.success()), "windres failed. Is mingw-w64 installed?");
    println!("cargo::rustc-link-arg-bins={}", out.display());
}
