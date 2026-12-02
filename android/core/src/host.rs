// SPDX-License-Identifier: GPL-2.0-or-later
//! What the engine needs from the phone app: where "Save" puts files, opening files with other
//! apps (through the Kotlin side), and voice recording (not yet on Android).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static DOWNLOADS: OnceLock<PathBuf> = OnceLock::new();

pub fn set_download_folder(p: PathBuf) {
    let _ = DOWNLOADS.set(p);
}

pub fn download_folder() -> PathBuf {
    DOWNLOADS.get().cloned().unwrap_or_else(std::env::temp_dir)
}

/// Opens a file or address with another app (an Android "view" intent, done by the Kotlin side).
pub fn open_external(target: &str) {
    crate::jni_api::call_host("openExternal", target);
}

/// Voice messages are recorded by the desktop app; the phone version comes later.
pub struct Recorder;

impl Recorder {
    pub fn start(_folder: &Path) -> Result<Self, String> {
        Err("Recording voice messages isn't in the Android version yet.".into())
    }

    pub fn finish(self) -> Result<(Vec<u8>, u32), String> {
        Err("Recording voice messages isn't in the Android version yet.".into())
    }
}
