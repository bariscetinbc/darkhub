// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows: puts the icon into DarkHub.exe.
//! Linux: DarkHub finds Chromium's library (libcef.so, copied next to the program by the `cef`
//! crate) in its own folder, and that copy is stripped of debugging data (1.5 GB → about 300 MB).

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    windows_icon();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
    // The SQLite built into DarkHub (for native WhatsApp) must stay private: exported, it replaces
    // the system's SQLite inside the libraries that use that one (Chromium's certificate store,
    // the web engine's network cache) and crashes them.
    println!("cargo:rustc-link-arg-bins=-Wl,--exclude-libs,ALL");
    // OUT_DIR lies under <target>/<profile>/build/…: the program goes in <target>/<profile>.
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let build = out.ancestors().find(|p| p.file_name().map(|n| n == "build").unwrap_or(false));
    if let Some(profile_dir) = build.and_then(Path::parent) {
        // The `cef` crate leaves Chromium's files in <profile>/build: put them beside the program.
        let from = profile_dir.join("build");
        strip_big(&from.join("libcef.so"));
        place_runtime(&from, profile_dir);
        strip_big(&profile_dir.join("libcef.so"));
    }
    if let Ok(cef) = std::env::var("CEF_PATH") {
        for entry in walk(Path::new(&cef), 3) {
            if entry.file_name().map(|n| n == "libcef.so").unwrap_or(false) {
                strip_big(&entry);
                // Also straight from the download, in case the `cef` crate hasn't copied them yet.
                if let (Some(dir), Some(profile_dir)) = (entry.parent(), build.and_then(Path::parent))
                    && !profile_dir.join("libcef.so").exists()
                {
                    place_runtime(dir, profile_dir);
                }
            }
        }
    }
}

/// Windows: the icon Explorer, the Start menu and the task bar show for DarkHub.exe is part of the file.
#[cfg(windows)]
fn windows_icon() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "DarkHub")
        .set("FileDescription", "DarkHub")
        .compile()
        .expect("DarkHub.exe needs its icon");
}

#[cfg(not(windows))]
fn windows_icon() {}

/// Chromium's runtime files, linked (or copied) from `from` into `to` when missing or changed.
fn place_runtime(from: &Path, to: &Path) {
    let files = [
        "libcef.so", "chrome_100_percent.pak", "chrome_200_percent.pak", "resources.pak", "icudtl.dat",
        "v8_context_snapshot.bin", "libvk_swiftshader.so", "libvulkan.so.1", "vk_swiftshader_icd.json",
        "libEGL.so", "libGLESv2.so",
    ];
    for f in files {
        link(&from.join(f), &to.join(f));
    }
    if let Ok(rd) = std::fs::read_dir(from.join("locales")) {
        let _ = std::fs::create_dir_all(to.join("locales"));
        for e in rd.flatten() {
            link(&e.path(), &to.join("locales").join(e.file_name()));
        }
    }
}

fn link(src: &Path, dst: &Path) {
    let Ok(meta) = std::fs::metadata(src) else { return };
    let same = std::fs::metadata(dst).map(|d| d.len() == meta.len()).unwrap_or(false);
    if same {
        return;
    }
    let _ = std::fs::remove_file(dst);
    if std::fs::hard_link(src, dst).is_err() {
        let _ = std::fs::copy(src, dst);
    }
}

/// Strips a libcef.so that still carries its debugging data.
fn strip_big(path: &Path) {
    let big = std::fs::metadata(path).map(|m| m.len() > 600 << 20).unwrap_or(false);
    if big {
        let _ = std::process::Command::new("strip").arg("--strip-unneeded").arg(path).status();
    }
}

fn walk(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && depth > 0 {
                out.extend(walk(&p, depth - 1));
            } else {
                out.push(p);
            }
        }
    }
    out
}
