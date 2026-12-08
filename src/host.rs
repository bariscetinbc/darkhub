// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! What the native WhatsApp engine needs from the app around it. The Android app has its own.

use std::path::PathBuf;

#[cfg(target_os = "linux")]
pub use crate::voice::Recorder;

/// Voice messages: recorded with GStreamer on Linux; not yet on Windows and macOS.
#[cfg(not(target_os = "linux"))]
pub struct Recorder;

#[cfg(not(target_os = "linux"))]
impl Recorder {
    pub fn start(_folder: &std::path::Path) -> Result<Self, String> {
        Err("Recording voice messages works in the Linux and phone versions for now.".into())
    }

    pub fn finish(self) -> Result<(Vec<u8>, u32), String> {
        Err("Nothing was recorded.".into())
    }
}

/// Where "Save" puts files.
pub fn download_folder() -> PathBuf {
    crate::config::Settings::load().download_folder()
}

/// Opens a file or address with the system's app.
pub fn open_external(target: &str) {
    crate::config::open_external(target)
}
