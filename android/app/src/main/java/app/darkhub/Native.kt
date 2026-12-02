// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
package app.darkhub

/**
 * The native WhatsApp engine (Rust, shared with the desktop app) in libdarkhub_core.so.
 * Everything runs on the phone; there is no server in between.
 */
object Native {
    init {
        System.loadLibrary("darkhub_core")
    }

    /** What the engine asks of the app (from any thread). */
    interface Host {
        fun openExternal(target: String)
        /** Starts recording a voice message into [path]; empty when it started, else why not. */
        fun startRecording(path: String): String
        /** Stops the recording; empty when the file is ready, else why not. */
        fun stopRecording(unused: String): String
    }

    /** Updates from one account: kind is js, unread, login, notify, chats or unreadchats. */
    interface Callback {
        fun onUpdate(kind: String, payload: String)
    }

    @JvmStatic external fun init(downloads: String, host: Host)
    @JvmStatic external fun start(dir: String, deviceName: String, callback: Callback): Long
    @JvmStatic external fun send(handle: Long, message: String)
    @JvmStatic external fun logout(handle: Long)
    @JvmStatic external fun forget(handle: Long)
    @JvmStatic external fun stop(handle: Long)
    @JvmStatic external fun version(): String
}
