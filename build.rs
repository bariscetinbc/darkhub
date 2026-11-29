// SPDX-License-Identifier: GPL-2.0-or-later
//! Builds the native WhatsApp engine (ZapFast, MIT, in vendor/zapfast) and puts its program
//! next to ZapDark's, so native WhatsApp works without installing anything else.
//!
//! It is a separate program because ZapFast uses its own versions of egui and winit.
//! Set ZAPDARK_SKIP_NATIVE=1 to skip it (the release workflow builds it separately for Linux).
//! If it can't be built, ZapDark still builds; the native account then says it's missing.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/zapfast/src");
    println!("cargo:rerun-if-changed=vendor/zapfast/Cargo.toml");
    println!("cargo:rerun-if-changed=vendor/zapfast/Cargo.lock");
    println!("cargo:rerun-if-changed=vendor/opusic-sys/build.rs");
    println!("cargo:rerun-if-env-changed=ZAPDARK_SKIP_NATIVE");
    if std::env::var_os("ZAPDARK_SKIP_NATIVE").is_some() {
        return;
    }
    let host = std::env::var("HOST").unwrap_or_default();
    let target = std::env::var("TARGET").unwrap_or_default();
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // OUT_DIR lies under <target>/[<triple>/]<profile>/build/...: the profile folder holds "build".
    let Some(profile_dir) = out_dir
        .ancestors()
        .find(|p| p.file_name().map(|n| n == "build").unwrap_or(false))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    else {
        return;
    };
    let target_root = if host == target { profile_dir.parent() } else { profile_dir.parent().and_then(Path::parent) };
    let Some(target_root) = target_root.map(Path::to_path_buf) else { return };
    let engine_target = target_root.join("native-engine");
    let exe = if target.contains("windows") { "zapfast.exe" } else { "zapfast" };

    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.arg("build")
        .arg("--release")
        .arg("--manifest-path")
        .arg(manifest_dir.join("vendor/zapfast/Cargo.toml"))
        .arg("--target-dir")
        .arg(&engine_target);
    if host != target {
        cmd.arg("--target").arg(&target);
    }
    // Don't pass this build's own settings on to the inner one.
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy();
        let inherited = (k.starts_with("CARGO_") && k != "CARGO_HOME")
            || ["RUSTFLAGS", "RUSTC", "RUSTDOC", "OUT_DIR", "TARGET", "HOST", "OPT_LEVEL", "PROFILE", "DEBUG", "NUM_JOBS", "RUSTC_LINKER"].contains(&k.as_ref());
        if inherited {
            cmd.env_remove(&key);
        }
    }
    match cmd.status() {
        Ok(s) if s.success() => {
            let built = if host == target {
                engine_target.join("release").join(exe)
            } else {
                engine_target.join(&target).join("release").join(exe)
            };
            let dest = profile_dir.join(exe);
            if let Err(e) = std::fs::copy(&built, &dest) {
                println!("cargo:warning=native WhatsApp engine built but not copied from {} to {}: {e}", built.display(), dest.display());
            }
        }
        Ok(s) => println!("cargo:warning=native WhatsApp engine (ZapFast) wasn't built ({s}); native accounts will say it's missing"),
        Err(e) => println!("cargo:warning=native WhatsApp engine (ZapFast) wasn't built: {e}"),
    }
}
