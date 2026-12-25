// Optional public distribution only. The local build has no updater or feed.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows();
        return;
    }
    materials();
    dictation();
    println!("cargo:rerun-if-env-changed=SPARKLE_DIR");
    println!("cargo:rerun-if-changed=packaging/updates.m");
    if std::env::var_os("CARGO_FEATURE_SPARKLE").is_none() {
        return;
    }
    let dir = std::path::PathBuf::from(
        std::env::var_os("SPARKLE_DIR")
            .expect("Provide the absolute directory containing Sparkle.framework"),
    );
    assert!(dir.is_absolute() && dir.join("Sparkle.framework").is_dir());
    let obj = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("updates.o");
    assert!(
        std::process::Command::new("/usr/bin/xcrun")
            .args(["clang", "-fobjc-arc", "-fmodules", "-F"])
            .arg(&dir)
            .args(["-c", "packaging/updates.m", "-o"])
            .arg(&obj)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg={}", obj.display());
    println!("cargo:rustc-link-arg=-F{}", dir.display());
    println!("cargo:rustc-link-arg=-Wl,-framework,Sparkle");
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
}

/// Icon, version and manifest. Dialogs need the manifest (common controls 6).
fn windows() {
    // Debug builds of GPUI need more than the default stack of 1 MiB.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/stack:8388608");
    }
    println!("cargo:rerun-if-changed=packaging/windows");
    #[cfg(windows)]
    {
        let version = std::env::var("CARGO_PKG_VERSION").unwrap();
        let macros = [
            format!("APP_VERSION=\"{version}\""),
            format!("APP_NUMBERS={},0", version.replace('.', ",")),
        ];
        embed_resource::compile("packaging/windows/app.rc", macros)
            .manifest_required()
            .unwrap();
    }
}

use std::{env, path::PathBuf, process::Command};
fn dictation() {
    let object = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("Dictation.o");
    let mut clang = Command::new("/usr/bin/xcrun");
    clang
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-fobjc-arc",
            "-fblocks",
            "-O2",
            "-Wall",
        ])
        .args([
            "-mmacosx-version-min=12.0",
            "-c",
            "packaging/Dictation.m",
            "-o",
        ])
        .arg(&object);
    assert!(clang.status().unwrap().success(), "Dictation.m");
    println!("cargo:rustc-link-arg={}", object.display());
    for framework in ["Speech", "AVFoundation", "AVFAudio"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    println!("cargo:rerun-if-changed=packaging/Dictation.m");
}
fn materials() {
    // Build with the active public macOS SDK; we do not patch GPUI or load private frameworks.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("Glacier.o");
    let mut clang = Command::new("/usr/bin/xcrun");
    clang
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-fobjc-arc",
            "-fblocks",
            "-O2",
            "-Wall",
            "-mmacosx-version-min=12.0",
            "-c",
            "packaging/Glacier.m",
            "-o",
        ])
        .arg(&object);
    assert!(clang.status().unwrap().success(), "Glacier.m");
    println!("cargo:rustc-link-arg={}", object.display());
    for framework in ["AppKit", "QuartzCore", "CoreGraphics", "ImageIO"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    println!("cargo:rerun-if-changed=packaging/Glacier.m");
    println!("cargo:rerun-if-env-changed=SDKROOT");
}
