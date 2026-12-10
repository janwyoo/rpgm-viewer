//! Embeds `assets/app.ico` into the Windows executable so that Explorer and the
//! taskbar show the app's own icon instead of the generic executable icon.
//!
//! The icon is compiled with `rc.exe` from the Windows SDK, which means no extra
//! crate is needed. When `rc.exe` is not available the build still succeeds and
//! simply produces an executable without an embedded icon.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    embed_windows_icon();
}

fn embed_windows_icon() {
    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo"),
    );
    let icon = manifest_dir.join("assets").join("app.ico");
    if !icon.is_file() {
        println!("cargo:warning=assets/app.ico is missing; building without an embedded icon");
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let rc_file = out_dir.join("app_icon.rc");
    let res_file = out_dir.join("app_icon.res");

    // rc.exe expects a quoted, backslash-escaped string literal.
    let icon_literal = icon.display().to_string().replace('\\', "\\\\");
    if let Err(err) = std::fs::write(&rc_file, format!("1 ICON \"{icon_literal}\"\n")) {
        println!("cargo:warning=could not write the resource script: {err}");
        return;
    }

    let status = Command::new("rc.exe")
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status();

    match status {
        Ok(status) if status.success() && res_file.is_file() => {
            println!("cargo:rustc-link-arg-bins={}", res_file.display());
        }
        Ok(status) => {
            println!("cargo:warning=rc.exe failed ({status}); building without an embedded icon");
        }
        Err(err) => {
            println!(
                "cargo:warning=rc.exe not found ({err}); building without an embedded icon"
            );
        }
    }
}
