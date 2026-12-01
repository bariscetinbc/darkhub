// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! Recording voice messages for native WhatsApp: the microphone through GStreamer (already
//! installed for the web engine's audio and video) into Opus in an Ogg file, which is what
//! WhatsApp uses for voice messages.

use gstreamer as gst;
use gst::prelude::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Longest voice message, like on the phone (15 minutes).
pub const MAX_SECONDS: u64 = 15 * 60;

pub struct Recorder {
    pipeline: gst::Element,
    path: PathBuf,
    started: Instant,
}

impl Recorder {
    /// Starts recording into a new file in `folder`.
    pub fn start(folder: &Path) -> Result<Self, String> {
        Self::start_from(folder, "autoaudiosrc")
    }

    fn start_from(folder: &Path, source: &str) -> Result<Self, String> {
        gst::init().map_err(|e| format!("Recording isn't available: {e}"))?;
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let path = folder.join(format!("recording-{}.ogg", std::process::id()));
        let pipeline = gst::parse::launch(&format!(
            "{source} ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=1 \
             ! opusenc bitrate=32000 ! oggmux ! filesink name=out"
        ))
        .map_err(|e| format!("Recording isn't available (GStreamer's Opus or audio plugins are missing): {e}"))?;
        let sink = pipeline
            .downcast_ref::<gst::Bin>()
            .and_then(|b| b.by_name("out"))
            .ok_or("Recording isn't available.")?;
        sink.set_property("location", path.to_string_lossy().to_string());
        pipeline.set_state(gst::State::Playing).map_err(|_| "Couldn't open the microphone.".to_string())?;
        // A missing or busy microphone shows up as an error right away.
        if let Some(bus) = pipeline.bus() {
            if let Some(msg) = bus.timed_pop_filtered(gst::ClockTime::from_mseconds(300), &[gst::MessageType::Error]) {
                let _ = pipeline.set_state(gst::State::Null);
                let _ = std::fs::remove_file(&path);
                let why = match msg.view() {
                    gst::MessageView::Error(e) => e.error().to_string(),
                    _ => String::new(),
                };
                return Err(format!("Couldn't open the microphone. {why}"));
            }
        }
        Ok(Self { pipeline, path, started: Instant::now() })
    }

    /// Stops and returns the recording and its length in seconds.
    pub fn finish(self) -> Result<(Vec<u8>, u32), String> {
        let secs = self.started.elapsed().as_secs().min(MAX_SECONDS) as u32;
        self.pipeline.send_event(gst::event::Eos::new());
        if let Some(bus) = self.pipeline.bus() {
            let _ = bus.timed_pop_filtered(gst::ClockTime::from_seconds(3), &[gst::MessageType::Eos, gst::MessageType::Error]);
        }
        let _ = self.pipeline.set_state(gst::State::Null);
        let data = std::fs::read(&self.path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&self.path);
        if data.is_empty() {
            return Err("The recording is empty.".into());
        }
        Ok((data, secs))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records two seconds of a test tone (not the microphone) and checks it's an Ogg Opus file.
    #[test]
    fn records_ogg_opus() {
        let dir = std::env::temp_dir().join(format!("zd-voice-{}", std::process::id()));
        let r = Recorder::start_from(&dir, "audiotestsrc is-live=true wave=sine").expect("starts");
        std::thread::sleep(std::time::Duration::from_millis(2100));
        let (data, secs) = r.finish().expect("finishes");
        assert!(secs >= 2, "{secs}");
        assert!(data.starts_with(b"OggS"), "Ogg container");
        assert!(data.windows(8).any(|w| w == b"OpusHead"), "Opus audio");
        assert!(data.len() > 2000, "{} bytes", data.len());
        let _ = std::fs::remove_dir_all(dir);
    }
}
