// SPDX-License-Identifier: GPL-2.0-or-later
//! What the engine needs from the phone app: where "Save" puts files, opening files with other
//! apps (through the Kotlin side), and recording voice messages (Android's recorder, through the Kotlin side).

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

/// Voice messages: Android's own recorder (Opus in an Ogg file, like WhatsApp), run by the Kotlin
/// side; it asks for the microphone the first time.
pub struct Recorder {
    path: PathBuf,
    started: std::time::Instant,
    done: bool,
}

/// Longest voice message, like on the phone (15 minutes).
const MAX_SECONDS: u64 = 15 * 60;

impl Recorder {
    pub fn start(folder: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let path = folder.join(format!("recording-{}.ogg", std::process::id()));
        let err = crate::jni_api::call_host_text("startRecording", &path.to_string_lossy());
        if !err.is_empty() {
            return Err(err);
        }
        Ok(Self { path, started: std::time::Instant::now(), done: false })
    }

    pub fn finish(mut self) -> Result<(Vec<u8>, u32), String> {
        self.done = true;
        let secs = self.started.elapsed().as_secs().min(MAX_SECONDS) as u32;
        let err = crate::jni_api::call_host_text("stopRecording", "");
        let data = std::fs::read(&self.path).unwrap_or_default();
        let _ = std::fs::remove_file(&self.path);
        if !err.is_empty() {
            return Err(err);
        }
        if data.is_empty() {
            return Err("The recording is empty.".into());
        }
        Ok((data, secs))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if !self.done {
            crate::jni_api::call_host_text("stopRecording", "");
        }
        let _ = std::fs::remove_file(&self.path);
    }
}
