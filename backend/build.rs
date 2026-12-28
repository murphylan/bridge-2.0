use std::{env, fs, path::PathBuf, process::Command};

fn run(command: &mut Command) {
    let status = command.status().expect("could not start macOS native AX build tool");
    assert!(status.success(), "native AX build failed: {command:?}");
}

fn main() {
    println!("cargo:rerun-if-changed=ax.m");
    for key in ["MACOSX_DEPLOYMENT_TARGET", "SDKROOT", "DEVELOPER_DIR"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("unsupported macOS AX target architecture"),
    };
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo output dir"));
    let source = root.join("ax.m");
    let object = out.join("bridge_ax_scan.o");
    let archive = out.join("libbridge_ax_scan.a");
    let reader = out.join("bridge-ax");

    // One source of truth for both the scan-only sender ABI and the
    // standalone read-only patrol worker. No external 1.0 build input.
    run(Command::new("xcrun")
        .args(["--sdk", "macosx", "clang", "-arch", arch, "-fobjc-arc", "-DBRIDGE_AX_LIBRARY", "-c"])
        .arg(&source)
        .arg("-o")
        .arg(&object));
    if archive.exists() {
        fs::remove_file(&archive).expect("remove stale AX archive");
    }
    run(Command::new("xcrun")
        .args(["--sdk", "macosx", "ar", "crs"])
        .arg(&archive)
        .arg(&object));
    run(Command::new("xcrun")
        .args(["--sdk", "macosx", "clang", "-arch", arch, "-fobjc-arc"])
        .arg(&source)
        .args(["-framework", "Cocoa", "-framework", "ApplicationServices", "-framework", "CoreFoundation", "-o"])
        .arg(&reader));

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=bridge_ax_scan");
    println!("cargo:rustc-link-lib=framework=Cocoa");
    println!("cargo:rustc-link-lib=framework=ApplicationServices");
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
}
