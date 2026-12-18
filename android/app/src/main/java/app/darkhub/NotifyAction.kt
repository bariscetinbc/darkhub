// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
package app.darkhub

import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Buttons on message notifications: Reply (typed right there), Mark as read, and swiping one away. */
class NotifyAction : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val key = intent.getStringExtra("thread") ?: return
        val app = MainActivity.current?.get()
        when (intent.action) {
            REPLY -> {
                val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence("reply")?.toString() ?: return
                val note = intent.getIntExtra("note", 0)
                app?.replyFromNotification(key, text, note) ?: MainActivity.notSent(context, note, text)
            }
            READ -> app?.readFromNotification(key) ?: MainActivity.dropThread(context, intent.getIntExtra("note", 0))
            CLEAR -> app?.forgetThread(key)
        }
    }

    companion object {
        const val REPLY = "app.darkhub.REPLY"
        const val READ = "app.darkhub.READ"
        const val CLEAR = "app.darkhub.CLEAR"
    }
}
