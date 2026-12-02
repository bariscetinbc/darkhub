// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! What the native WhatsApp engine needs from the app around it. The Android app has its own.

use std::path::PathBuf;

pub use crate::voice::Recorder;

/// Where "Save" puts files.
pub fn download_folder() -> PathBuf {
    crate::config::Settings::load().download_folder()
}

/// Opens a file or address with the system's app.
pub fn open_external(target: &str) {
    crate::config::open_external(target)
}
