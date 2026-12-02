// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! DarkHub for Android: the native WhatsApp engine of the desktop app (`src/native.rs`, used as is),
//! with JNI functions for the Kotlin app. Everything runs on the phone: no server in between.

// Shared with the desktop app, which uses parts the phone doesn't (its own media server).
#[allow(dead_code)]
#[path = "../../../src/native.rs"]
mod native;

mod host;
mod jni_api;
