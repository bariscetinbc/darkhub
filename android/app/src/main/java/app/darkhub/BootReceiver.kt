// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
package app.darkhub

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log

/**
 * Restarts DarkHub's always-on background service automatically after the phone reboots or the app updates.
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        val action = intent?.action ?: return
        if (action !in ALLOWED_ACTIONS) return
        val prefs = context.getSharedPreferences("darkhub", Context.MODE_PRIVATE)
        val alwaysOn = prefs.getString("s:alwaysOn", "true") == "true"
        val autoStart = prefs.getString("s:autoStartBoot", "true") == "true"
        if (!alwaysOn || !autoStart) return
        if (!KeepAlive.hasNativeAccounts(context)) return
        try {
            context.startForegroundService(Intent(context, KeepAlive::class.java).setAction(KeepAlive.ACTION_START))
        } catch (e: Exception) {
            Log.w("DarkHub", "Couldn't auto-start KeepAlive after $action: $e")
        }
    }

    companion object {
        private val ALLOWED_ACTIONS = setOf(
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_LOCKED_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            "android.intent.action.QUICKBOOT_POWERON",
            "com.htc.intent.action.QUICKBOOT_POWERON",
        )
    }
}
