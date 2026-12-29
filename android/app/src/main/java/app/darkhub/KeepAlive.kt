// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
package app.darkhub

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.Environment
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ConcurrentHashMap

/**
 * Owns DarkHub's always-on WhatsApp connections in a sticky foreground service so messages keep
 * arriving even when the screen is closed, swiped from Recents, or after a reboot.
 */
class KeepAlive : Service() {
    private var netCallback: ConnectivityManager.NetworkCallback? = null
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        ensureNativeInit(applicationContext)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val prefs = getSharedPreferences("darkhub", MODE_PRIVATE)
        val alwaysOn = prefs.getString("s:alwaysOn", "true") == "true"
        val highPriority = prefs.getString("s:highPriorityChannel", "false") == "true"
        val netReconnect = prefs.getString("s:networkReconnect", "true") == "true"
        val heartbeat = prefs.getString("s:wakeLockHeartbeat", "true") == "true"

        val channelId = if (highPriority) CHANNEL_VISIBLE else CHANNEL
        val importance = if (highPriority) NotificationManager.IMPORTANCE_LOW else NotificationManager.IMPORTANCE_MIN
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(channelId, "Staying connected", importance).apply {
            description = "Keeps DarkHub's chat connections alive in the background so messages arrive on time."
            setShowBadge(false)
        })
        ensureMessageChannel(this)

        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE
        )
        val n = Notification.Builder(this, channelId)
            .setSmallIcon(R.drawable.ic_notify)
            .setColor(getColor(R.color.icon_red))
            .setContentTitle("DarkHub Always-On")
            .setContentText("Connected in the background · messages arrive automatically.")
            .setContentIntent(open)
            .setOngoing(true)
            .build()

        try {
            if (Build.VERSION.SDK_INT >= 34) {
                startForeground(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING)
            } else {
                startForeground(ID, n)
            }
        } catch (e: Exception) {
            Log.w("DarkHub", "Couldn't enter foreground: $e")
            stopSelf()
            return START_NOT_STICKY
        }

        // Start or verify all native WhatsApp connections right inside the service.
        ensureAllNativeSessions(applicationContext)

        if (netReconnect) registerNetworkWatcher() else unregisterNetworkWatcher()
        if (heartbeat) {
            pulseWakeLock(3_500L)
            scheduleHeartbeat(applicationContext)
        } else {
            cancelHeartbeat(applicationContext)
        }

        return if (alwaysOn) START_STICKY else START_NOT_STICKY
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        super.onTaskRemoved(rootIntent)
        val prefs = getSharedPreferences("darkhub", MODE_PRIVATE)
        val alwaysOn = prefs.getString("s:alwaysOn", "true") == "true"
        val restartOnSwipe = prefs.getString("s:restartOnSwipe", "true") == "true"
        if (alwaysOn && restartOnSwipe && hasNativeAccounts(applicationContext)) {
            scheduleRestart(applicationContext, 1_500L)
        }
    }

    override fun onDestroy() {
        unregisterNetworkWatcher()
        try { wakeLock?.takeIf { it.isHeld }?.release() } catch (_: Exception) {}
        super.onDestroy()
    }

    private fun pulseWakeLock(durationMs: Long) {
        try {
            val pm = getSystemService(PowerManager::class.java)
            if (wakeLock == null) {
                wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "DarkHub::KeepAlivePulse").apply {
                    setReferenceCounted(false)
                }
            }
            wakeLock?.acquire(durationMs)
        } catch (e: Exception) {
            Log.w("DarkHub", "WakeLock unavailable: $e")
        }
    }

    private fun registerNetworkWatcher() {
        if (netCallback != null) return
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                pulseWakeLock(4_000L)
                ensureAllNativeSessions(applicationContext)
            }
        }
        val req = NetworkRequest.Builder()
            .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        try {
            cm.registerNetworkCallback(req, cb)
            netCallback = cb
        } catch (e: Exception) {
            Log.w("DarkHub", "Couldn't register network watcher: $e")
        }
    }

    private fun unregisterNetworkWatcher() {
        val cb = netCallback ?: return
        netCallback = null
        try {
            getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(cb)
        } catch (_: Exception) {}
    }

    companion object {
        const val CHANNEL = "status"
        const val CHANNEL_VISIBLE = "status_visible"
        const val ID = 424242
        const val ACTION_START = "app.darkhub.KEEP_ALIVE_START"
        const val ACTION_HEARTBEAT = "app.darkhub.KEEP_ALIVE_HEARTBEAT"
        private const val RESTART_REQ = 424243
        private const val HEARTBEAT_REQ = 424244
        private const val HEARTBEAT_MS = 12 * 60 * 1000L

        /** Native WhatsApp session handles owned at the process/service level so UI close never drops them. */
        val sessions = ConcurrentHashMap<Int, Long>()
        @Volatile private var nativeInitialized = false

        fun ensureNativeInit(ctx: Context) {
            if (nativeInitialized) return
            synchronized(this) {
                if (nativeInitialized) return
                val dl = ctx.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: ctx.filesDir
                Native.init(dl.absolutePath, object : Native.Host {
                    override fun openExternal(target: String) {
                        MainActivity.current?.get()?.openExternalFromService(target)
                    }
                    override fun startRecording(path: String): String =
                        MainActivity.current?.get()?.startRecordingFromService(path) ?: "DarkHub isn't open."
                    override fun stopRecording(unused: String): String =
                        MainActivity.current?.get()?.stopRecordingFromService() ?: ""
                })
                nativeInitialized = true
            }
        }

        fun hasNativeAccounts(ctx: Context): Boolean {
            val f = File(ctx.filesDir, "accounts.json")
            if (!f.isFile) return false
            return try {
                val arr = JSONArray(f.readText())
                (0 until arr.length()).any { arr.getJSONObject(it).optString("service") == "whatsapp-native" }
            } catch (_: Exception) {
                false
            }
        }

        fun getOrStartSession(ctx: Context, accountId: Int, accountDir: File): Long {
            ensureNativeInit(ctx)
            sessions[accountId]?.takeIf { it != 0L }?.let { return it }
            val dir = File(accountDir, "native").apply { mkdirs() }
            val handle = Native.start(dir.absolutePath, "DarkHub", object : Native.Callback {
                override fun onUpdate(kind: String, payload: String) {
                    val ui = MainActivity.current?.get()
                    if (ui != null && !ui.isDestroyed) {
                        ui.dispatchFromService(accountId, kind, payload)
                    } else if (kind == "notify") {
                        postBackgroundNotification(ctx.applicationContext, accountId, payload)
                    }
                }
            })
            if (handle != 0L) sessions[accountId] = handle
            return handle
        }

        fun stopSession(accountId: Int, forget: Boolean = false) {
            val h = sessions.remove(accountId) ?: return
            if (h != 0L) {
                if (forget) Native.forget(h) else Native.stop(h)
            }
        }

        fun stopAllSessions() {
            for (id in sessions.keys.toList()) stopSession(id, forget = false)
        }

        fun ensureAllNativeSessions(ctx: Context) {
            val f = File(ctx.filesDir, "accounts.json")
            if (!f.isFile) return
            try {
                val arr = JSONArray(f.readText())
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    if (o.optString("service") == "whatsapp-native") {
                        val id = o.getInt("id")
                        val dir = File(File(ctx.filesDir, "accounts"), id.toString())
                        getOrStartSession(ctx, id, dir)
                    }
                }
            } catch (e: Exception) {
                Log.w("DarkHub", "Couldn't ensure native sessions: $e")
            }
        }

        private fun ensureMessageChannel(ctx: Context) {
            val nm = ctx.getSystemService(NotificationManager::class.java)
            if (nm.getNotificationChannel("messages") == null) {
                nm.createNotificationChannel(
                    NotificationChannel("messages", "Messages", NotificationManager.IMPORTANCE_HIGH)
                )
            }
        }

        private fun postBackgroundNotification(ctx: Context, accountId: Int, payload: String) {
            try {
                val n = JSONObject(payload)
                val prefs = ctx.getSharedPreferences("darkhub", Context.MODE_PRIVATE)
                val showPreview = prefs.getString("s:preview", "true") == "true"
                val title = n.optString("title", "New message")
                val body = if (showPreview) n.optString("body", "New message") else "New message"
                val nid = n.optLong("nid", -1)
                val chat = n.optString("chat", title)
                val noteId = 500_000 + ((accountId * 31 + chat.hashCode()) and 0x7FFF)
                ensureMessageChannel(ctx)
                val tap = Intent(ctx, MainActivity::class.java)
                    .putExtra("account", accountId)
                    .putExtra("nid", nid)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                val pi = PendingIntent.getActivity(
                    ctx, noteId, tap, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
                )
                val notification = Notification.Builder(ctx, "messages")
                    .setSmallIcon(R.drawable.ic_notify)
                    .setColor(ctx.getColor(R.color.icon_red))
                    .setContentTitle(title)
                    .setContentText(body)
                    .setCategory(Notification.CATEGORY_MESSAGE)
                    .setContentIntent(pi)
                    .setAutoCancel(true)
                    .build()
                ctx.getSystemService(NotificationManager::class.java).notify(noteId, notification)
            } catch (e: Exception) {
                Log.w("DarkHub", "Background notification failed: $e")
            }
        }

        fun scheduleRestart(ctx: Context, delayMs: Long) {
            try {
                val intent = Intent(ctx, KeepAlive::class.java).setAction(ACTION_START)
                val pi = PendingIntent.getForegroundService(
                    ctx, RESTART_REQ, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
                )
                val am = ctx.getSystemService(AlarmManager::class.java)
                am.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + delayMs, pi)
            } catch (e: Exception) {
                Log.w("DarkHub", "Couldn't schedule restart: $e")
            }
        }

        fun scheduleHeartbeat(ctx: Context) {
            try {
                val intent = Intent(ctx, KeepAlive::class.java).setAction(ACTION_HEARTBEAT)
                val pi = PendingIntent.getForegroundService(
                    ctx, HEARTBEAT_REQ, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
                )
                val am = ctx.getSystemService(AlarmManager::class.java)
                am.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + HEARTBEAT_MS, pi)
            } catch (e: Exception) {
                Log.w("DarkHub", "Couldn't schedule heartbeat: $e")
            }
        }

        fun cancelHeartbeat(ctx: Context) {
            try {
                val intent = Intent(ctx, KeepAlive::class.java).setAction(ACTION_HEARTBEAT)
                val pi = PendingIntent.getForegroundService(
                    ctx, HEARTBEAT_REQ, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_NO_CREATE
                ) ?: return
                ctx.getSystemService(AlarmManager::class.java).cancel(pi)
            } catch (_: Exception) {}
        }
    }
}
