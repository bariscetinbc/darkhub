// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
package app.darkhub

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.media.MediaRecorder
import android.os.PowerManager
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.AtomicFile
import android.util.Base64
import android.util.Log
import android.content.res.Configuration
import kotlin.math.roundToInt
import android.webkit.ConsoleMessage
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.core.content.FileProvider
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.lang.ref.WeakReference
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean

/** A messaging network DarkHub can show. Native accounts run the engine; the others are web pages. */
data class Service(val id: String, val label: String, val url: String, val mark: String, val color: String, val desktop: Boolean = false)

val SERVICES = listOf(
    Service("whatsapp-native", "WhatsApp", "", "W", "#00a884"),
    Service("telegram", "Telegram", "https://web.telegram.org/k/", "Tg", "#2aabee"),
    Service("messages", "Google Messages", "https://messages.google.com/web/", "M", "#1a73e8"),
    // These sites send phones to their app store instead of their web app, so they get a computer's
    // browser identity (desktop = true) and their page is zoomed to fit.
    Service("teams", "Microsoft Teams", "https://teams.cloud.microsoft/", "T", "#5b5fc7", desktop = true),
    Service("slack", "Slack", "https://app.slack.com/client", "Sl", "#611f69", desktop = true),
    Service("discord", "Discord", "https://discord.com/app", "D", "#5865f2", desktop = true),
    Service("messenger", "Facebook Messenger", "https://www.messenger.com/", "Me", "#0866ff", desktop = true),
    Service("instagram", "Instagram", "https://www.instagram.com/direct/inbox/", "Ig", "#d6249f"),
    Service("googlechat", "Google Chat", "https://chat.google.com/", "GC", "#00ac47", desktop = true),
    Service("element", "Element (Matrix)", "https://app.element.io/", "E", "#0dbd8b"),
)

fun service(id: String) = SERVICES.firstOrNull { it.id == id } ?: SERVICES[0]

/**
 * Sign-in pages that stay inside DarkHub: the big providers', and the ones companies use for their
 * own logins (Teams and Slack work accounts often go through Okta, ADFS, Duo, Ping or OneLogin).
 */
val SIGN_IN = listOf(
    "microsoftonline.com", "live.com", "microsoft.com", "cloud.microsoft", "office.com", "microsoft365.com", "skype.com",
    "microsoftazuread-sso.com", "msauth.net", "msftauth.net", "accounts.google.com", "oauth.telegram.org", "www.facebook.com",
    "appleid.apple.com", "okta.com", "oktapreview.com", "okta-emea.com", "onelogin.com", "duosecurity.com", "pingone.com",
    "pingidentity.com", "auth0.com", "b2clogin.com",
)

fun isSignIn(host: String) = host.isNotEmpty() && SIGN_IN.any { host == it || host.endsWith(".$it") }

/** Messengers' own apps, which would take over from their web apps (Teams' "Open in the app"). */
val MESSENGER_SCHEMES = listOf("msteams", "ms-teams", "slack", "discord", "fb-messenger", "instagram")
val MESSENGER_APPS = listOf("com.microsoft.teams", "com.Slack", "com.discord", "com.facebook.orca", "com.instagram.android")

/** One account as saved on the phone: its nickname, its colour (empty: the network's) and notifications. */
data class Account(val id: Int, var name: String, val service: String, var color: String = "", var notify: Boolean = true) {
    fun toJson() = JSONObject().put("id", id).put("name", name).put("service", service).put("color", color).put("notify", notify)
}

/** A shown account: its page and, for native WhatsApp, its engine handle. */
class Loaded(val account: Account, val view: WebView, var handle: Long = 0, var unread: Int = 0)

/** One chat's notification: its recent lines, updated in place as messages come. */
class Thread(val key: String, val id: Int, val account: Int, var nid: Long, var title: String) {
    val lines = mutableListOf<Triple<String, Long, Boolean>>()
}

/** Something shared to DarkHub from another app, waiting for a chat to go to. */
class Share(val text: String, val uris: List<Uri>)

/**
 * DarkHub for Android: a unified inbox in the style of Beeper, without any chat server. Native
 * WhatsApp accounts talk to WhatsApp directly from the phone; other networks are their own web
 * apps inside DarkHub.
 */
class MainActivity : Activity() {
    private lateinit var root: FrameLayout
    private lateinit var shell: WebView
    private val accounts = mutableListOf<Account>()
    private val loaded = ConcurrentHashMap<Int, Loaded>()
    /** Notifications from native accounts: id → (account, chat note id). */
    private val threads = HashMap<String, Thread>()
    private var recorder: MediaRecorder? = null
    private var pendingShare: Share? = null
    /** The latest chat list and link state per account, given again whenever the inbox page (re)loads. */
    private val lastChats = ConcurrentHashMap<Int, String>()
    /** Chat lists waiting to be drawn: only the newest of each is, a few times a second at most. */
    private val pendingPageChats = ConcurrentHashMap<Int, String>()
    private val inboxChatsDirty: MutableSet<Int> = ConcurrentHashMap.newKeySet()
    @Volatile private var accountsDirty = false
    private val flushQueued = AtomicBoolean(false)
    private val lastLogin = HashMap<Int, String>()
    private var shellReady = false
    /** Unified chat (like Beeper): chats are opened from the one list and Back returns to it. On by default. */
    private val prefs by lazy { getSharedPreferences("darkhub", MODE_PRIVATE) }
    private var unified: Boolean
        get() = prefs.getBoolean("unified", true)
        set(v) { prefs.edit().putBoolean("unified", v).apply() }

    /** The settings page's choices, with their defaults. */
    private val defaults = mapOf(
        "unified" to "true", "showAccount" to "true", "preview" to "true", "density" to "comfortable",
        "enterSends" to "false", "theme" to "amoled-glass", "colors" to "red", "textSize" to "phone", "sounds" to "true",
        // Always-On Android background reliability settings
        "alwaysOn" to "true",
        "autoStartBoot" to "true",
        "restartOnSwipe" to "true",
        "networkReconnect" to "true",
        "wakeLockHeartbeat" to "true",
        "highPriorityChannel" to "false",
        // Speed, rounding & instant typing settings
        "autoFocusInput" to "true",
        "fastMode" to "true",
    )
    private fun setting(key: String): String {
        val v = prefs.getString("s:$key", null) ?: if (key == "unified") unified.toString() else defaults[key] ?: ""
        return if (key == "colors" && v == "green") "red" else v
    }
    private fun settingsJson(): JSONObject = JSONObject().also { o -> defaults.keys.forEach { o.put(it, setting(it)) } }

    /** Applies one setting to what's on screen. */
    private fun applySetting(key: String) {
        when (key) {
            "unified" -> unified = setting(key) == "true"
            "density", "enterSends", "sounds" -> for (l in loaded.values) if (l.handle != 0L) chatPrefs(l.view)
            "textSize" -> applyTextZoom()
            "alwaysOn", "autoStartBoot", "restartOnSwipe", "networkReconnect", "wakeLockHeartbeat", "highPriorityChannel" -> keepAlive()
            // New colours, theme or speed mode: redraw pages cleanly.
            "colors", "theme", "fastMode", "autoFocusInput" -> {
                m3 = Material(this, setting("colors"), setting("theme"), setting("fastMode") == "true")
                val bg = m3.color("surface")
                root.setBackgroundColor(bg)
                window.statusBarColor = bg
                window.navigationBarColor = bg
                shellReady = false
                loadShell()
                for (l in loaded.values) if (l.handle != 0L) l.view.loadDataWithBaseURL(base, nativePage(l.account), "text/html", "utf-8", null)
                show(showing)
            }
        }
    }

    /** A chat page's own settings: spacing, and whether Enter sends. */
    private fun chatPrefs(view: WebView) {
        view.evaluateJavascript("window.zdNative && (zdNative.density(${JSONObject.quote(setting("density"))}), zdNative.enterSends && zdNative.enterSends(${setting("enterSends") == "true"}), zdNative.sounds && zdNative.sounds(${setting("sounds") == "true"}))", null)
    }
    private var showing: Int? = null
    /** Windows a web account opened on top of itself (sign-in pop-ups), newest last. */
    private val popups = mutableListOf<WebView>()
    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var pendingPermission: PermissionRequest? = null
    /**
     * A new notification number. Numbers carry on from the last run instead of starting at 1 again:
     * Android gives a new notification's Reply and tap the same slot as an older one with the same
     * number, so an old notification left on screen after a restart would answer a different chat.
     * They stay above the background notification's number and wrap long before the Int runs out.
     */
    private fun newNotificationId(): Int {
        var n = prefs.getInt("noteSeq", FIRST_NOTE) + 1
        if (n !in FIRST_NOTE until 400_000_000) n = FIRST_NOTE
        prefs.edit().putInt("noteSeq", n).apply()
        return n
    }

    private val base = "https://darkhub.local/"

    /** The inbox page. */
    private fun loadShell() = shell.loadDataWithBaseURL(base, withNonce(assets.open("shell.html").bufferedReader().readText())
        .replaceFirst("/*M3*/", m3.inboxCss()), "text/html", "utf-8", null)

    /**
     * Only the scripts DarkHub put in its own pages run: each carries this page's random number (the
     * page's Content-Security-Policy names it), so nothing inside a message could ever run as one.
     */
    private fun withNonce(html: String): String {
        val n = ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
        return html.replace("__NONCE__", n)
    }
    /** Material 3 colours: from the wallpaper on Android 12 and newer (Material You). */
    private var m3Made: Material? = null
    private var m3: Material
        get() = m3Made ?: Material(this, setting("colors"), setting("theme"), setting("fastMode") == "true").also { m3Made = it }
        set(v) { m3Made = v }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val downloads = getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: filesDir
        current = WeakReference(this)
        // Test builds only: the pages can be inspected from a computer.
        if (applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0) WebView.setWebContentsDebuggingEnabled(true)
        KeepAlive.ensureNativeInit(applicationContext)
        createChannel()
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        CookieManager.getInstance().setAcceptCookie(true)

        root = FrameLayout(this)
        val bg = m3.color("surface")
        root.setBackgroundColor(bg)
        window.statusBarColor = bg
        window.navigationBarColor = bg
        shell = makeWebView(web = false)
        shell.addJavascriptInterface(ShellBridge(), "hubBridge")
        shell.webViewClient = MediaClient(null)
        root.addView(shell, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        setContentView(root)

        loadAccounts()
        loadShell()
        // WhatsApp connects at once; web accounts (heavy sites) load the first time they're opened,
        // so they don't slow down the inbox and chats they share the browser engine with.
        for (a in accounts) if (service(a.service).id == "whatsapp-native") load(a)
        keepAlive()
        handleIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        if (::shell.isInitialized) pushAccounts()
    }

    override fun onPause() {
        super.onPause()
        // Logins (cookies) are written to storage now, so a sign-in isn't lost if Android closes the app.
        CookieManager.getInstance().flush()
    }

    /** A window a web account opened (window.open, links to a new window): shown on top of it. */
    private fun openPopup(parent: WebView, resultMsg: android.os.Message): Boolean {
        val owner = loaded.values.firstOrNull { it.view === parent } ?: return false
        val transport = resultMsg.obj as? WebView.WebViewTransport ?: return false
        val popup = makeWebView(web = true)
        val svc = service(owner.account.service)
        // A computer-mode site's sign-in window is a computer too: with only the browser name copied,
        // its hidden device hints still said "Android phone", and Teams then offered its phone app
        // ("Download Microsoft Teams") after signing in.
        if (svc.desktop) desktopMode(popup) else popup.settings.userAgentString = parent.settings.userAgentString
        popup.webViewClient = WebClient(svc, popup = true)
        // Hidden until it shows a real page: sites also open empty windows to script in the background,
        // which mustn't cover the account with a black screen.
        popup.visibility = View.INVISIBLE
        root.addView(popup, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        popups.add(popup)
        transport.webView = popup
        resultMsg.sendToTarget()
        return true
    }

    private fun closePopup(p: WebView) {
        if (!popups.remove(p)) return
        root.removeView(p)
        // Not while the page is still running the script that closed it.
        root.post { p.destroy() }
    }

    private fun closePopups() {
        for (p in popups.toList()) closePopup(p)
    }

    /** Links to apps from a web account (intent://, msauth:// for Microsoft Authenticator, market://…). */
    private fun openApp(target: String) {
        val scheme = target.substringBefore(':').lowercase()
        if (scheme in MESSENGER_SCHEMES || scheme in LOCAL_SCHEMES) return
        try {
            val intent = if (scheme == "intent") {
                Intent.parseUri(target, Intent.URI_INTENT_SCHEME).apply {
                    // Only apps that open links may answer, never one of DarkHub's own screens.
                    addCategory(Intent.CATEGORY_BROWSABLE)
                    component = null
                    selector = null
                }
            } else {
                Intent(Intent.ACTION_VIEW, Uri.parse(target))
            }
            if (intent.`package`?.let { it in MESSENGER_APPS } == true) return
            // A web page can't hand out this phone's files, nor pass on rights DarkHub has.
            if (intent.data?.scheme?.lowercase() in LOCAL_SCHEMES) return
            intent.flags = Intent.FLAG_ACTIVITY_NEW_TASK
            startActivity(intent)
        } catch (e: Exception) {
            // No app for it: an intent:// link may name a web page to use instead.
            val fallback = Regex("""S\.browser_fallback_url=([^;]+)""").find(target)?.groupValues?.get(1)?.let { Uri.decode(it) }
            if (fallback != null && fallback.startsWith("https://")) openOutside(fallback)
        }
    }

    override fun onDestroy() {
        val stayAlive = setting("alwaysOn") == "true" && accounts.any { service(it.service).id == "whatsapp-native" }
        // Keep native WhatsApp sessions alive inside KeepAlive when Always-On is enabled so closing
        // or swiping the UI never drops incoming messages.
        if (!stayAlive) {
            for (l in loaded.values) {
                if (l.handle != 0L) KeepAlive.stopSession(l.account.id, forget = false)
                l.handle = 0
            }
            if (!isChangingConfigurations) stopService(Intent(this, KeepAlive::class.java))
        } else {
            keepAlive()
        }
        stopRecorder()
        // The pages end too; left alone they'd keep running, unseen, until Android closes the app.
        root.removeAllViews()
        for (v in popups + loaded.values.map { it.view } + shell) v.destroy()
        popups.clear()
        if (current?.get() === this) current = null
        super.onDestroy()
    }

    /** While there's a native account, a sticky foreground service keeps the connections running in the background. */
    private fun keepAlive() {
        val any = accounts.any { service(it.service).id == "whatsapp-native" }
        val alwaysOn = setting("alwaysOn") == "true"
        val svc = Intent(this, KeepAlive::class.java).setAction(KeepAlive.ACTION_START)
        try {
            if (any && alwaysOn) startForegroundService(svc) else {
                KeepAlive.cancelHeartbeat(applicationContext)
                stopService(svc)
            }
        } catch (e: Exception) {
            Log.w("DarkHub", "Couldn't start the background connection: $e")
        }
    }

    private fun batteryOk() = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    /** A tap on a notification: that account's chat. Something shared from another app: pick a chat. */
    private fun handleIntent(intent: Intent?) {
        if (intent?.action == Intent.ACTION_SEND || intent?.action == Intent.ACTION_SEND_MULTIPLE) {
            val text = intent.getStringExtra(Intent.EXTRA_TEXT) ?: ""
            val uris = mutableListOf<Uri>()
            @Suppress("DEPRECATION")
            if (intent.action == Intent.ACTION_SEND) (intent.getParcelableExtra(Intent.EXTRA_STREAM) as? Uri)?.let { uris.add(it) }
            else intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)?.let { uris.addAll(it) }
            // Only files another app offers. An address of DarkHub's own files (its WhatsApp keys, say)
            // would let any app have them sent to a chat.
            uris.retainAll { it.scheme == "content" && it.authority?.startsWith(packageName) == false }
            if (text.isBlank() && uris.isEmpty()) return
            pendingShare = Share(text, uris)
            show(null)
            offerShare()
            return
        }
        intent?.getStringExtra("thread")?.let { forgetThread(it) }
        val acct = intent?.getIntExtra("account", -1) ?: -1
        val nid = intent?.getLongExtra("nid", -1) ?: -1
        if (acct < 0) return
        show(acct)
        if (nid >= 0) loaded[acct]?.view?.evaluateJavascript("window.__zdNotifyClick && window.__zdNotifyClick($nid)", null)
    }

    // ---------- accounts ----------

    private fun accountsFile() = AtomicFile(File(filesDir, "accounts.json"))

    private fun loadAccounts() {
        accounts.clear()
        val f = accountsFile()
        val dirs = File(filesDir, "accounts").listFiles().orEmpty()
        if (f.baseFile.exists() || dirs.isNotEmpty()) {
            try {
                val arr = JSONArray(f.readFully().toString(Charsets.UTF_8))
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    accounts.add(Account(o.getInt("id"), o.getString("name"), o.getString("service"), o.optString("color"), o.optBoolean("notify", true)))
                }
            } catch (e: Exception) {
                // The list is damaged: the WhatsApp accounts are found again by their folders.
                Log.w("DarkHub", "The accounts list couldn't be read: $e")
                accounts.clear()
                for (d in dirs) {
                    val id = d.name.toIntOrNull() ?: continue
                    if (File(d, "native").isDirectory && !File(d, REMOVED).exists()) accounts.add(Account(id, "WhatsApp", "whatsapp-native"))
                }
                accounts.sortBy { it.id }
                if (accounts.isNotEmpty()) saveAccounts()
            }
        }
        // Removed accounts whose files an earlier run didn't get to delete.
        for (d in dirs) if (File(d, REMOVED).exists() && accounts.none { it.id.toString() == d.name }) d.deleteRecursively()
    }

    /** Written beside the old list first, so a phone that dies meanwhile never leaves half a file. */
    private fun saveAccounts() {
        val arr = JSONArray()
        accounts.forEach { arr.put(it.toJson()) }
        val f = accountsFile()
        val out = try { f.startWrite() } catch (e: java.io.IOException) { Log.w("DarkHub", "Couldn't save the accounts: $e"); return }
        try { out.write(arr.toString().toByteArray()); f.finishWrite(out) } catch (e: java.io.IOException) { f.failWrite(out) }
    }

    /** A number no account has had before: a new account must never get a folder still being deleted. */
    private fun newAccountId(): Int {
        var id = maxOf(prefs.getInt("acctSeq", 0), accounts.maxOfOrNull { it.id } ?: 0) + 1
        while (accountDir(id).exists()) id++
        prefs.edit().putInt("acctSeq", id).apply()
        return id
    }

    private fun accountDir(id: Int) = File(filesDir, "accounts/$id")

    @SuppressLint("SetJavaScriptEnabled")
    private fun makeWebView(web: Boolean): WebView {
        val w = WebView(this)
        w.setBackgroundColor(0xFF000000.toInt())
        w.settings.javaScriptEnabled = true
        w.settings.domStorageEnabled = true
        w.settings.mediaPlaybackRequiresUserGesture = false
        w.settings.allowFileAccess = false
        w.settings.allowContentAccess = false
        w.settings.setSupportMultipleWindows(false)
        CookieManager.getInstance().setAcceptThirdPartyCookies(w, web)
        w.webChromeClient = Chrome()
        w.settings.textZoom = textZoom()
        return w
    }

    /**
     * Text size in percent: a size chosen in Settings, or by default the phone's own font size
     * (Android's Settings → Display → Font size), like other apps follow it.
     */
    private fun textZoom(): Int =
        setting("textSize").toIntOrNull() ?: (resources.configuration.fontScale * 100).roundToInt().coerceIn(85, 160)

    private fun applyTextZoom() {
        val z = textZoom()
        shell.settings.textZoom = z
        for (l in loaded.values) l.view.settings.textZoom = z
        for (p in popups) p.settings.textZoom = z
    }

    // The activity stays when the phone's font or display size changes: the pages follow at once.
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (::shell.isInitialized) applyTextZoom()
    }

    /** Opens an account's page (once) and, for native WhatsApp, starts its connection. */
    @SuppressLint("SetJavaScriptEnabled")
    private fun load(a: Account) {
        if (loaded.containsKey(a.id)) return
        val svc = service(a.service)
        val view = makeWebView(web = svc.id != "whatsapp-native")
        view.visibility = View.GONE
        root.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val l = Loaded(a, view)
        loaded[a.id] = l
        if (svc.id == "whatsapp-native") {
            view.webViewClient = MediaClient(a.id)
            view.addJavascriptInterface(PageBridge(a.id), "ipcBridge")
            l.handle = KeepAlive.getOrStartSession(applicationContext, a.id, accountDir(a.id))
            view.loadDataWithBaseURL(base, nativePage(a), "text/html", "utf-8", null)
        } else {
            view.webViewClient = WebClient(svc)
            // Sign-in pop-ups ("Sign in with…", Microsoft's account pickers) open as windows on top.
            view.settings.setSupportMultipleWindows(true)
            view.settings.javaScriptCanOpenWindowsAutomatically = true
            if (svc.desktop) desktopMode(view)
            // The sites' desktop versions work best for messaging; the phone layout is theirs to choose.
            view.loadUrl(svc.url)
        }
    }

    /**
     * A computer's browser identity (the same Chrome version this phone's WebView is) and a page laid
     * out at desktop width, zoomed to fit, with pinch-to-zoom.
     */
    @SuppressLint("RestrictedApi")
    private fun desktopMode(view: WebView) {
        val chrome = Regex("""Chrome/[\d.]+""").find(view.settings.userAgentString)?.value ?: "Chrome/131.0.0.0"
        view.settings.userAgentString = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) $chrome Safari/537.36"
        view.settings.useWideViewPort = true
        view.settings.loadWithOverviewMode = true
        view.settings.setSupportZoom(true)
        view.settings.builtInZoomControls = true
        view.settings.displayZoomControls = false
        // The hidden device hints (navigator.userAgentData and the Sec-CH-UA headers) said "Android
        // phone" behind the computer's name: Teams then stopped on its loading screen. They say "a
        // computer running Chrome" now, and the page no longer gets DarkHub's app name in a header.
        if (WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) {
            val now = WebSettingsCompat.getUserAgentMetadata(view.settings)
            val brands = now.brandVersionList.map { b ->
                if (b.brand.contains("WebView")) {
                    UserAgentMetadata.BrandVersion.Builder().setBrand("Google Chrome").setMajorVersion(b.majorVersion).setFullVersion(b.fullVersion).build()
                } else b
            }
            val desktop = UserAgentMetadata.Builder()
                .setBrandVersionList(brands)
                .setFullVersion(now.fullVersion ?: chrome.removePrefix("Chrome/"))
                .setPlatform("Linux")
                .setPlatformVersion("6.8.0")
                .setArchitecture("x86")
                .setBitness(64)
                .setModel("")
                .setMobile(false)
                .setWow64(false)
                .build()
            WebSettingsCompat.setUserAgentMetadata(view.settings, desktop)
        }
        if (WebViewFeature.isFeatureSupported(WebViewFeature.REQUESTED_WITH_HEADER_ALLOW_LIST)) {
            WebSettingsCompat.setRequestedWithHeaderOriginAllowList(view.settings, emptySet())
        }
        // What the page's own scripts can ask agrees with the computer's name: no touch screen, an
        // ordinary PC processor (an ARM phone's says "Linux aarch64") and a laptop-sized screen, before
        // any of the site's code runs.
        // Touches still work; the site just lays itself out for a computer.
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            WebViewCompat.addDocumentStartJavaScript(view, COMPUTER_JS, setOf("*"))
        }
    }

    /** The desktop app's chat page, in DarkHub's AMOLED colours, talking to the engine. */
    private fun nativePage(a: Account): String {
        val vars = m3.chatVars()
        val autoFocus = setting("autoFocusInput") == "true"
        val bridge = "<script nonce=\"__NONCE__\">window.ipc = { postMessage: (s) => ipcBridge.postMessage(String(s)) }; window.zdPhoneFirst = true; window.zdTouch = true; window.zdAutoFocus = $autoFocus;</script>"
        val runtimeFix = """<script nonce="__NONCE__">
(() => {
  // 1. Prevent duplicate pictures/media bubbles when Android receives echoed or overlapping media events.
  const recentMedia = new Map();
  const origAppend = window.zdNative && window.zdNative.append;
  if (origAppend) {
    window.zdNative.append = function(d) {
      try {
        const m = d && d.message;
        if (m && m.id) {
          const existing = document.querySelector('#msgs .msg[data-id="' + CSS.escape(String(m.id)) + '"]');
          if (existing) {
            if (window.zdNative.update) window.zdNative.update(d);
            return;
          }
          if (m.kind === 'image' || m.kind === 'video' || m.kind === 'sticker') {
            const sig = [d.chat || '', m.kind, m.me ? '1' : '0', m.sender || '', m.text || '', (m.thumb || '').slice(0, 64)].join('|');
            const prev = recentMedia.get(sig);
            if (prev && Math.abs((m.ts || 0) - prev) <= 6) return;
            recentMedia.set(sig, m.ts || 0);
            if (recentMedia.size > 120) recentMedia.clear();
          }
        }
      } catch (_) {}
      return origAppend.apply(this, arguments);
    };
  }
  const origMedia = window.zdNative && window.zdNative.media;
  if (origMedia) {
    window.zdNative.media = function(d) {
      const res = origMedia.apply(this, arguments);
      try {
        const b = d && d.id && document.querySelector('#msgs .msg[data-id="' + CSS.escape(String(d.id)) + '"]');
        const p = b && b.querySelector('.pic');
        if (p) {
          const imgs = p.querySelectorAll('img');
          for (let i = 0; i < imgs.length - 1; i++) imgs[i].remove();
        }
      } catch (_) {}
      return res;
    };
  }
  // 2. Focus the text composer immediately when opening a chat (like WhatsApp).
  function focusComposerNow() {
    if (!window.zdAutoFocus) return;
    const t = document.getElementById('text');
    if (!t) return;
    setTimeout(() => {
      try {
        t.focus({ preventScroll: true });
        if (window.ipc) window.ipc.postMessage(JSON.stringify({ t: 'focusInput' }));
      } catch (_) {}
    }, 60);
  }
  const origOpen = window.zdNative && window.zdNative.openChat;
  if (origOpen) {
    window.zdNative.openChat = function() {
      const res = origOpen.apply(this, arguments);
      focusComposerNow();
      return res;
    };
  }
  document.addEventListener('click', (e) => {
    if (e.target && e.target.closest && e.target.closest('#list .chat, #favs .fav')) focusComposerNow();
  }, true);
})();
</script>"""
        val page = assets.open("native.html").bufferedReader().readText()
            .replaceFirst("<head>", "<head><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")
            .replaceFirst("<style>", "$bridge<style>")
            .replace("</body>", "$runtimeFix</body>")
        return withNonce(page)
            .replaceFirst("/*VARS*/", vars)
            .replaceFirst("<span id=\"acctName\">WhatsApp</span>", "<span id=\"acctName\">${escape(a.name)}</span>")
            .replaceFirst("</style>", m3.chatCss() + "</style>")
            // The page was written for the desktop; here the device is a phone.
            .replace("Your chats stay on your phone and on this computer.", "Your chats stay on your devices: no server of ours in between.")
            .replace("this computer", "this phone")
    }

    private fun escape(s: String) = s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

    /**
     * An update from a native account's engine, on the engine's thread. The big ones (whole chat
     * lists, sent again with every change) are prepared here and gathered, so the screen's thread
     * draws only the newest list a few times a second instead of every one.
     */
    internal fun dispatchFromService(id: Int, kind: String, payload: String) = fromEngineThread(id, kind, payload)
    internal fun openExternalFromService(target: String) = runOnUiThread { if (target.startsWith("/")) openFile(target) else openOutside(target) }
    internal fun startRecordingFromService(path: String): String = startRecorder(path)
    internal fun stopRecordingFromService(): String = stopRecorder()

    private fun fromEngineThread(id: Int, kind: String, payload: String) {
        // Media addresses become this account's own (served from its folder).
        val fixed = if (kind == "js" || kind == "chats") payload.replace("zdm://media/", "${base}a$id/") else payload
        when {
            kind == "js" && fixed.startsWith(CHATS_JS) -> { pendingPageChats[id] = fixed; scheduleFlush() }
            kind == "chats" -> { lastChats[id] = fixed; inboxChatsDirty.add(id); scheduleFlush() }
            kind == "unread" -> { loaded[id]?.unread = fixed.toIntOrNull() ?: 0; accountsDirty = true; scheduleFlush() }
            else -> runOnUiThread { fromEngine(id, kind, fixed) }
        }
    }

    private fun fromEngine(id: Int, kind: String, payload: String) {
        val l = loaded[id] ?: return
        if (isDestroyed) return
        when (kind) {
            "js" -> l.view.evaluateJavascript(payload, null)
            "login" -> { lastLogin[id] = payload; if (shellReady) shell.evaluateJavascript("hub.login($id, $payload)", null) }
            "notify" -> notifyMessage(id, JSONObject(payload))
        }
    }

    private fun scheduleFlush() {
        if (flushQueued.compareAndSet(false, true)) root.postDelayed({ flushQueued.set(false); flush() }, 150)
    }

    /** Draws what was gathered. The inbox is only redrawn while it's on screen (and when it comes back). */
    private fun flush() {
        if (isDestroyed) return
        for (id in pendingPageChats.keys.toList()) {
            val js = pendingPageChats.remove(id) ?: continue
            loaded[id]?.view?.evaluateJavascript(js, null)
        }
        if (!shellReady || showing != null) return
        if (accountsDirty) { accountsDirty = false; pushAccounts() }
        for (id in inboxChatsDirty.toList()) {
            inboxChatsDirty.remove(id)
            lastChats[id]?.let { shell.evaluateJavascript("hub.chats($id, $it)", null) }
        }
    }

    private fun pushAccounts() {
        val arr = JSONArray()
        for (a in accounts) {
            val svc = service(a.service)
            arr.put(a.toJson().put("label", svc.label).put("mark", svc.mark).put("color", a.color.ifBlank { svc.color }).put("custom", a.color)
                .put("native", svc.id == "whatsapp-native").put("unread", loaded[a.id]?.unread ?: 0))
        }
        val svcs = JSONArray()
        SERVICES.forEach { svcs.put(JSONObject().put("id", it.id).put("label", it.label).put("mark", it.mark).put("color", it.color)) }
        val favorites = try { JSONArray(prefs.getString("favorites", "[]")) } catch (e: Exception) { JSONArray() }
        val info = JSONObject().put("battery", batteryOk()).put("unified", unified).put("settings", settingsJson()).put("favorites", favorites)
            .put("version", try { packageManager.getPackageInfo(packageName, 0).versionName ?: "" } catch (e: Exception) { "" }).put("anyNative", accounts.any { service(it.service).id == "whatsapp-native" })
        if (shellReady) shell.evaluateJavascript("hub.accounts($arr, $svcs, $info)", null)
    }

    /** Shows one account (null: the inbox). */
    private fun show(id: Int?) {
        closePopups()
        // A web account loads the first time it's opened.
        if (id != null && !loaded.containsKey(id)) accounts.firstOrNull { it.id == id }?.let { load(it) }
        showing = id
        if (id == null) flush()
        for ((k, l) in loaded) l.view.visibility = if (k == id) View.VISIBLE else View.GONE
        shell.visibility = if (id == null) View.VISIBLE else View.GONE
        // The system's navigation bar matches what's at the bottom: the inbox's navigation bar, a
        // chat's message box, or a website.
        val native = id != null && accounts.firstOrNull { it.id == id }?.let { service(it.service).id == "whatsapp-native" } == true
        window.navigationBarColor = when {
            id == null -> m3.color("surface-container")
            native -> m3.color("surface")
            else -> 0xFF000000.toInt()
        }
        if (id != null) loaded[id]?.view?.requestFocus()
    }

    private fun addAccount(service: String, name: String) {
        val id = newAccountId()
        val a = Account(id, name.ifBlank { service(service).label }, service)
        accounts.add(a)
        saveAccounts()
        load(a)
        pushAccounts()
        show(id)
        keepAlive()
    }

    private fun removeAccount(id: Int) {
        val l = loaded.remove(id)
        if (l != null) {
            KeepAlive.stopSession(id, forget = true)
            root.removeView(l.view)
            l.view.destroy()
        } else {
            KeepAlive.stopSession(id, forget = true)
        }
        val gone = accounts.firstOrNull { it.id == id }
        accounts.removeAll { it.id == id }
        saveAccounts()
        // The engine says goodbye to WhatsApp first; its files go a little later (or at the next
        // start, if DarkHub closes before that: the marker says so).
        val dir = accountDir(id)
        if (dir.isDirectory) try { File(dir, REMOVED).createNewFile() } catch (_: java.io.IOException) {}
        root.postDelayed({ java.lang.Thread { dir.deleteRecursively() }.start() }, 10_000)
        if (gone != null && service(gone.service).url.isNotEmpty()) signOut(service(gone.service))
        val favs = try { JSONArray(prefs.getString("favorites", "[]")) } catch (e: Exception) { JSONArray() }
        val kept = JSONArray()
        for (i in 0 until favs.length()) if (!favs.optString(i).startsWith("$id|")) kept.put(favs.optString(i))
        prefs.edit().putString("favorites", kept.toString()).apply()
        threads.values.filter { it.account == id }.forEach { forgetThread(it.key) }
        lastChats.remove(id); lastLogin.remove(id)
        if (shellReady) shell.evaluateJavascript("hub.removed($id)", null)
        pushAccounts()
        show(null)
        keepAlive()
    }

    /** A web account was removed: its sign-in goes with it. */
    private fun signOut(svc: Service) {
        val cookies = CookieManager.getInstance()
        // The answers to its microphone and camera questions too.
        prefs.edit().apply { prefs.all.keys.filter { it.startsWith("perm:${svc.id}:") }.forEach { remove(it) } }.apply()
        if (accounts.none { service(it.service).url.isNotEmpty() }) {
            // It was the last one: nothing of any site stays.
            cookies.removeAllCookies(null)
            WebStorage.getInstance().deleteAllData()
        } else {
            val host = Uri.parse(svc.url).host ?: return
            WebStorage.getInstance().deleteOrigin("https://$host")
            // Cookies can only be overwritten with expired ones, under each address they may belong to.
            val parts = host.split('.')
            val domains = (0..parts.size - 2).map { parts.drop(it).joinToString(".") }
            for (c in cookies.getCookie(svc.url).orEmpty().split(';')) {
                val name = c.substringBefore('=').trim()
                if (name.isEmpty()) continue
                val end = "$name=; Max-Age=0; Path=/; Secure"
                cookies.setCookie(svc.url, end)
                for (d in domains) cookies.setCookie(svc.url, "$end; Domain=$d")
            }
        }
        cookies.flush()
    }

    // ---------- notifications ----------

    private fun createChannel() {
        val ch = NotificationChannel("messages", "Messages", NotificationManager.IMPORTANCE_HIGH)
        getSystemService(NotificationManager::class.java).createNotificationChannel(ch)
    }

    /** A new message: one notification per chat, with its last lines, Reply and Mark as read. */
    private fun notifyMessage(account: Int, n: JSONObject) {
        if (accounts.firstOrNull { it.id == account }?.notify == false) return
        if (setting("preview") != "true") n.put("body", "New message")
        // With several accounts, the notification says which one it came through.
        val acct = accounts.firstOrNull { it.id == account }
        if (acct != null && accounts.size > 1) n.put("title", "${n.optString("title")} · ${acct.name}")
        val title = n.optString("title")
        // One notification per chat, never per name: two chats can show the same name ("Unknown
        // number", two people called Ali), and Reply must go to the chat the message came from.
        val key = "$account|" + n.optString("chat").ifEmpty { title }
        val t = threads.getOrPut(key) { Thread(key, newNotificationId(), account, -1, title) }
        t.title = title
        t.nid = n.optLong("nid", -1)
        t.lines.add(Triple(n.optString("body"), System.currentTimeMillis(), false))
        while (t.lines.size > 8) t.lines.removeAt(0)
        postThread(t)
    }

    @Suppress("DEPRECATION")
    private fun postThread(t: Thread) {
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val tap = Intent(this, MainActivity::class.java).putExtra("account", t.account).putExtra("nid", t.nid).putExtra("thread", t.key)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val pi = PendingIntent.getActivity(this, t.id, tap, flags)
        fun action(what: String, code: Int, mutable: Boolean) = PendingIntent.getBroadcast(this, t.id * 4 + code,
            Intent(this, NotifyAction::class.java).setAction(what).putExtra("thread", t.key).putExtra("note", t.id),
            (if (mutable) PendingIntent.FLAG_MUTABLE else PendingIntent.FLAG_IMMUTABLE) or PendingIntent.FLAG_UPDATE_CURRENT)
        val reply = Notification.Action.Builder(Icon.createWithResource(this, R.drawable.ic_send), "Reply", action(NotifyAction.REPLY, 1, true))
            .addRemoteInput(RemoteInput.Builder("reply").setLabel("Message").build())
            .build()
        val read = Notification.Action.Builder(Icon.createWithResource(this, R.drawable.ic_done_all), "Mark as read", action(NotifyAction.READ, 2, false)).build()
        val style = Notification.MessagingStyle("You")
        for ((line, at, mine) in t.lines) style.addMessage(line, at, if (mine) null else t.title)
        val notification = Notification.Builder(this, "messages")
            .setSmallIcon(R.drawable.ic_notify)
            .setColor(getColor(R.color.icon_red))
            .setContentTitle(t.title)
            .setContentText(t.lines.lastOrNull()?.first ?: "")
            .setStyle(style)
            .setCategory(Notification.CATEGORY_MESSAGE)
            .setAutoCancel(true)
            .setContentIntent(pi)
            .setDeleteIntent(action(NotifyAction.CLEAR, 3, false))
            .addAction(reply)
            .addAction(read)
            .build()
        getSystemService(NotificationManager::class.java).notify(t.id, notification)
    }

    /** The Reply button on a notification: sent from that account, then the notification goes. */
    fun replyFromNotification(key: String, text: String, note: Int) = runOnUiThread {
        val t = threads[key] ?: run { notSent(this, note, text); return@runOnUiThread }
        val view = loaded[t.account]?.view
        if (text.isBlank()) { forgetThread(key); return@runOnUiThread }
        if (view == null) { notSent(this, note, text); return@runOnUiThread }
        view.evaluateJavascript("window.__zdNotifySend ? window.__zdNotifySend(${t.nid}, ${JSONObject.quote(text)}) : false") { ok ->
            if (ok == "true") forgetThread(key)
            else {
                // The chat isn't known any more: show that it didn't go, so nothing is lost silently.
                t.lines.add(Triple("Not sent: open DarkHub to send it.", System.currentTimeMillis(), true)); postThread(t)
            }
        }
    }

    fun readFromNotification(key: String) = runOnUiThread {
        val t = threads[key] ?: return@runOnUiThread
        loaded[t.account]?.view?.evaluateJavascript("window.__zdNotifyRead && window.__zdNotifyRead(${t.nid})", null)
        forgetThread(key)
    }

    fun forgetThread(key: String) = runOnUiThread {
        val t = threads.remove(key) ?: return@runOnUiThread
        getSystemService(NotificationManager::class.java).cancel(t.id)
    }

    // ---------- voice messages ----------

    /** Called by the engine (not on the main thread): records Opus in Ogg, what WhatsApp uses. */
    private fun startRecorder(path: String): String {
        if (Build.VERSION.SDK_INT < 29) return "Recording voice messages needs Android 10 or newer."
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            runOnUiThread { requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 3) }
            return "Allow DarkHub to use the microphone, then tap the microphone again."
        }
        synchronized(this) {
            recorder?.let { try { it.release() } catch (_: Exception) {} }
            recorder = null
            return try {
                @Suppress("DEPRECATION")
                val r = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(this) else MediaRecorder()
                r.setAudioSource(MediaRecorder.AudioSource.MIC)
                r.setOutputFormat(MediaRecorder.OutputFormat.OGG)
                r.setAudioEncoder(MediaRecorder.AudioEncoder.OPUS)
                r.setAudioChannels(1)
                r.setAudioSamplingRate(48000)
                r.setAudioEncodingBitRate(32000)
                r.setOutputFile(path)
                r.prepare()
                r.start()
                recorder = r
                ""
            } catch (e: Exception) {
                Log.w("DarkHub", "Recording didn't start: $e")
                "Couldn't open the microphone."
            }
        }
    }

    private fun stopRecorder(): String = synchronized(this) {
        val r = recorder ?: return ""
        recorder = null
        try { r.stop(); "" } catch (e: Exception) { "The recording was too short." } finally { try { r.release() } catch (_: Exception) {} }
    }

    // ---------- sharing from other apps ----------

    private fun offerShare() {
        val sh = pendingShare ?: return
        val names = JSONArray()
        sh.uris.forEach { names.put(fileName(it)) }
        if (shellReady) shell.evaluateJavascript("hub.share(${JSONObject().put("text", sh.text).put("files", names)})", null)
    }

    private fun fileName(u: Uri): String {
        try {
            contentResolver.query(u, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0)?.let { return it }
            }
        } catch (_: Exception) {}
        return u.lastPathSegment?.substringAfterLast('/') ?: "file"
    }

    /** Sends what was shared to one chat, then opens it. */
    private fun shareTo(account: Int, chat: String) {
        val sh = pendingShare ?: return
        pendingShare = null
        val l = loaded[account] ?: return
        val handle = l.handle
        if (handle == 0L) return
        val limit = 64 * 1024 * 1024
        val caption = if (sh.uris.size == 1) sh.text else ""

        java.lang.Thread {
            for (u in sh.uris) {
                try {
                    val size = contentResolver.openAssetFileDescriptor(u, "r")?.use { it.length } ?: -1
                    if (size > limit) { toast("${fileName(u)} is too big to share here (up to 64 MB)."); continue }
                    // Some apps don't say the size: reading stops at the limit.
                    val bytes = contentResolver.openInputStream(u)?.use { readUpTo(it, limit) }
                    if (bytes == null) { toast("${fileName(u)} is too big to share here (up to 64 MB)."); continue }
                    val msg = JSONObject().put("t", "native").put("a", "sendfile").put("chat", chat).put("name", fileName(u))
                        .put("mime", contentResolver.getType(u) ?: "").put("data", Base64.encodeToString(bytes, Base64.NO_WRAP)).put("caption", caption)
                    Native.send(handle, msg.toString())
                } catch (e: Exception) {
                    toast("Couldn't read ${fileName(u)}.")
                } catch (e: OutOfMemoryError) {
                    toast("${fileName(u)} is too big for this phone's memory.")
                }
            }
        }.start()
        show(account)
        l.view.evaluateJavascript("window.zdNative && zdNative.openChat(${JSONObject.quote(chat)})", null)
        // Shared text (a link, a note) waits in the message box to be checked and sent.
        if (sh.text.isNotBlank() && caption.isEmpty()) {
            l.view.evaluateJavascript("window.zdNative && zdNative.compose(${JSONObject.quote(sh.text)})", null)
        }
    }

    /** The whole stream, or null when it holds more than `limit` bytes. */
    private fun readUpTo(input: java.io.InputStream, limit: Int): ByteArray? {
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(64 * 1024)
        while (true) {
            val n = input.read(buf)
            if (n < 0) return out.toByteArray()
            if (out.size() + n > limit) return null
            out.write(buf, 0, n)
        }
    }

    private fun toast(text: String) = runOnUiThread {
        if (isDestroyed) return@runOnUiThread
        shell.evaluateJavascript("window.hub && hub.toast(${JSONObject.quote(text)})", null)
        loaded[showing ?: -1]?.view?.evaluateJavascript("window.zdNative && zdNative.toast && zdNative.toast(${JSONObject.quote(text)})", null)
    }

    // ---------- outside the app ----------

    /** A web, email, phone or map address, with the phone's own app for it. Nothing else leaves from here. */
    private fun openOutside(target: String) {
        val uri = Uri.parse(target)
        if (uri.scheme?.lowercase() !in LINK_SCHEMES) return
        view(Intent(Intent.ACTION_VIEW, uri))
    }

    /** A file from a message, or one just saved, with another app: only that file, only for that app. */
    private fun openFile(path: String) {
        val f = try { File(path).canonicalFile } catch (e: java.io.IOException) { return }
        val media = File(filesDir, "accounts").canonicalPath + "/"
        val saved = getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)?.canonicalPath?.plus("/")
        val ours = f.path.startsWith(media) && f.parentFile?.name == "media" || saved != null && f.path.startsWith(saved)
        if (!ours || !f.isFile) return
        val uri = try { FileProvider.getUriForFile(this, "$packageName.files", f) } catch (e: IllegalArgumentException) { return }
        val mime = contentResolver.getType(uri) ?: "application/octet-stream"
        view(Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
    }

    private fun view(intent: Intent) {
        try {
            startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (e: Exception) {
            toast("No app here opens that.")
        }
    }

    /** What the engine asks for, from any thread: passed to the screen that's running now. */
    private object EngineHost : Native.Host {
        override fun openExternal(target: String) {
            val a = current?.get() ?: return
            a.runOnUiThread { if (target.startsWith("/")) a.openFile(target) else a.openOutside(target) }
        }
        override fun startRecording(path: String) = current?.get()?.startRecorder(path) ?: "DarkHub isn't open."
        override fun stopRecording(unused: String) = current?.get()?.stopRecorder() ?: ""
    }

    /**
     * Android closed the process that draws the pages (low memory, or a page crashed). Unhandled, that
     * closes DarkHub; instead the screen starts again, unless it keeps happening.
     */
    private fun pagesGone(): Boolean {
        val now = System.currentTimeMillis()
        if (now - lastGone < 15_000) { finish(); return true }
        lastGone = now
        Log.w("DarkHub", "The pages' process ended: starting them again")
        recreate()
        return true
    }

    @Deprecated("Activity results")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == 7) {
            fileCallback?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(resultCode, data))
            fileCallback = null
        }
        super.onActivityResult(requestCode, resultCode, data)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == 2) {
            val req = pendingPermission ?: return
            pendingPermission = null
            val ok = grantResults.isNotEmpty() && grantResults.all { it == PackageManager.PERMISSION_GRANTED }
            if (ok) req.grant(callResources(req)) else req.deny()
        }
    }

    @Deprecated("Back handling for API 26+")
    override fun onBackPressed() {
        // A sign-in window goes back a page, then closes.
        popups.lastOrNull { it.visibility == View.VISIBLE }?.let { p ->
            if (p.canGoBack()) p.goBack() else closePopup(p)
            return
        }
        val id = showing
        if (id == null) {
            shell.evaluateJavascript("hub.back()") { closed -> if (closed != "true") moveTaskToBack(true) }
            return
        }
        val l = loaded[id] ?: return show(null)
        if (service(l.account.service).id == "whatsapp-native") {
            // An open chat closes first (on a phone the chat fills the screen), then the inbox.
            l.view.evaluateJavascript("window.zdNative && zdNative.back ? zdNative.back() : false") { closed ->
                when (closed) {
                    // A chat closed: with unified chat, back to the one list; otherwise this account's list.
                    "\"chat\"" -> if (unified) show(null)
                    "true" -> {}
                    else -> show(null)
                }
            }
        } else if (l.view.canGoBack()) {
            l.view.goBack()
        } else {
            show(null)
        }
    }

    // ---------- calls in web accounts ----------

    /** The microphone and camera out of what a page asks for; nothing else is ever given. */
    private fun callResources(r: PermissionRequest): Array<String> =
        r.resources.filter { it == PermissionRequest.RESOURCE_AUDIO_CAPTURE || it == PermissionRequest.RESOURCE_VIDEO_CAPTURE }.toTypedArray()

    private fun askForCall(request: PermissionRequest) {
        val want = callResources(request)
        // Only the account on screen may ask, over a secure connection.
        val svc = showing?.let { id -> accounts.firstOrNull { it.id == id } }?.let { service(it.service) }
        val host = request.origin?.host ?: ""
        if (want.isEmpty() || svc == null || svc.url.isEmpty() || request.origin?.scheme != "https" || host.isEmpty()) { request.deny(); return }
        val keys = want.map { "perm:${svc.id}:$host:${it.substringAfterLast('.')}" }
        if (keys.all { prefs.getBoolean(it, false) }) { grantCall(request); return }
        val what = when {
            want.size > 1 -> "microphone and camera"
            want[0] == PermissionRequest.RESOURCE_AUDIO_CAPTURE -> "microphone"
            else -> "camera"
        }
        AlertDialog.Builder(this)
            .setTitle("Use your $what?")
            .setMessage("$host (${svc.label}) wants to use your $what, for calls and recordings. DarkHub remembers a yes until you remove the account.")
            .setPositiveButton("Allow") { _, _ ->
                prefs.edit().apply { keys.forEach { putBoolean(it, true) } }.apply()
                grantCall(request)
            }
            .setNegativeButton("Don't allow") { _, _ -> request.deny() }
            .setOnCancelListener { request.deny() }
            .show()
    }

    /** The site may; Android itself is asked next, the first time. */
    private fun grantCall(request: PermissionRequest) {
        val want = callResources(request)
        val need = want.map { if (it == PermissionRequest.RESOURCE_AUDIO_CAPTURE) Manifest.permission.RECORD_AUDIO else Manifest.permission.CAMERA }
        val missing = need.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (missing.isEmpty()) { request.grant(want); return }
        pendingPermission?.deny()
        pendingPermission = request
        requestPermissions(missing.toTypedArray(), 2)
    }

    // ---------- page clients ----------

    inner class Chrome : WebChromeClient() {
        // A video that hasn't started yet shows nothing, not the browser engine's grey robot picture.
        override fun getDefaultVideoPoster(): android.graphics.Bitmap? =
            android.graphics.Bitmap.createBitmap(1, 1, android.graphics.Bitmap.Config.ARGB_8888)

        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: android.os.Message): Boolean =
            openPopup(view, resultMsg)

        override fun onCloseWindow(window: WebView) = closePopup(window)

        override fun onConsoleMessage(m: ConsoleMessage): Boolean {
            if (m.messageLevel() == ConsoleMessage.MessageLevel.ERROR) Log.w("DarkHub", "${m.message()} (${m.lineNumber()})")
            return true
        }

        override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
            fileCallback?.onReceiveValue(null)
            fileCallback = callback
            return try {
                @Suppress("DEPRECATION")
                startActivityForResult(params.createIntent().putExtra(Intent.EXTRA_ALLOW_MULTIPLE, params.mode == FileChooserParams.MODE_OPEN_MULTIPLE), 7)
                true
            } catch (e: Exception) {
                fileCallback = null
                false
            }
        }

        /** Calls in web accounts (Teams, Messenger…): microphone and camera, once you've said yes to that site. */
        override fun onPermissionRequest(request: PermissionRequest) = runOnUiThread { askForCall(request) }

        override fun onPermissionRequestCanceled(request: PermissionRequest) {
            if (pendingPermission === request) pendingPermission = null
        }

        override fun onReceivedTitle(view: WebView, title: String?) {
            // Web accounts: "(3) Chat | …" carries the unread count.
            val l = loaded.values.firstOrNull { it.view === view } ?: return
            if (service(l.account.service).id == "whatsapp-native") return
            l.unread = Regex("""^\((\d+)\)""").find(title ?: "")?.groupValues?.get(1)?.toIntOrNull() ?: 0
            pushAccounts()
        }
    }

    /** Pages built here (the inbox, native chat pages): DarkHub's own addresses, links go outside. */
    inner class MediaClient(private val account: Int?) : WebViewClient() {
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail) = pagesGone()

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val url = request.url
            if (url.host != "darkhub.local") return null
            // https://darkhub.local/a<id>/<file>: a picture or file from that account's media folder.
            val parts = url.pathSegments
            if (parts.size != 2 || !parts[0].startsWith("a")) return null
            val acct = parts[0].drop(1).toIntOrNull() ?: return null
            val name = parts[1]
            // A chat page only gets its own account's files; the inbox shows everyone's pictures.
            if (account != null && account != acct) return WebResourceResponse("text/plain", "utf-8", 403, "Not allowed", mapOf(), null)
            if (name.contains('/') || name.startsWith(".")) return null
            val f = File(accountDir(acct), "native/media/$name")
            if (!f.isFile) return WebResourceResponse("text/plain", "utf-8", 404, "Not found", mapOf(), null)
            val mime = when (f.extension.lowercase()) {
                "jpg", "jpeg" -> "image/jpeg"; "png" -> "image/png"; "webp" -> "image/webp"; "gif" -> "image/gif"
                "mp4" -> "video/mp4"; "ogg", "opus" -> "audio/ogg"; "mp3" -> "audio/mpeg"; "m4a" -> "audio/mp4"
                "pdf" -> "application/pdf"; else -> "application/octet-stream"
            }
            return WebResourceResponse(mime, null, 200, "OK", mapOf("Access-Control-Allow-Origin" to "*", "Cache-Control" to "no-store"), f.inputStream())
        }

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val u = request.url
            if (u.host == "darkhub.local") return true
            openOutside(u.toString())
            return true
        }
    }

    /**
     * Web accounts: their own site and sign-in pages stay inside, other links open in the browser.
     * `popup`: a window the site opened on top; one that only led elsewhere closes again.
     */
    inner class WebClient(private val svc: Service, private val popup: Boolean = false) : WebViewClient() {
        private val home = Uri.parse(svc.url).host ?: ""
        private var lastRecovery = 0L
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail) = pagesGone()

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url
            val scheme = url.scheme?.lowercase() ?: return false
            if (scheme != "http" && scheme != "https") {
                if (scheme in listOf("about", "blob", "data", "javascript")) return false
                // An app link (Authenticator's "Approve" button, a store page): to that app, never an error page.
                if (request.isForMainFrame || request.hasGesture()) openApp(url.toString())
                return true
            }
            val host = url.host ?: return false
            if (!request.isForMainFrame) return false
            // Teams moves between several Microsoft addresses (teams.live.com for personal accounts); a
            // sign-in bounces through redirects, and from a sign-in page on to a company's own one.
            val from = Uri.parse(view.url ?: "").host ?: ""
            val inside = host == home || host.endsWith("." + home.substringAfter('.')) || isSignIn(host) ||
                request.isRedirect || isSignIn(from)
            if (inside) return false
            openOutside(url.toString())
            if (popup && (view.url == null || view.url == "about:blank")) closePopup(view)
            return true
        }

        /**
         * A page that didn't load (WebView's "Web page not available"). Right after signing in this is
         * usually a form page that can't be shown twice, or an address the site moved away from: the
         * account's start page loads instead, now signed in. A second failure soon after shows DarkHub's
         * own page saying why, with Try again, instead of the browser engine's error.
         */
        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            if (!request.isForMainFrame) return
            val failed = request.url.toString()
            Log.w("DarkHub", "${svc.id}: ${error.errorCode} ${error.description} at ${request.url.host}")
            if (popup) { closePopup(view); return }
            val now = System.currentTimeMillis()
            if (now - lastRecovery > 20_000 && !failed.startsWith(svc.url)) {
                lastRecovery = now
                view.post { view.loadUrl(svc.url) }
                return
            }
            val why = android.text.TextUtils.htmlEncode(error.description?.toString() ?: "")
            val page = """<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
                <body style="margin:0;background:#0b1014;color:#e4e9ec;font:16px/1.5 sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh">
                <div style="max-width:340px;padding:24px;text-align:center"><div style="font-size:20px;font-weight:600;margin-bottom:8px">${svc.label} didn't load</div>
                <div style="color:#9aa6ad;margin-bottom:6px">Check the connection, then try again.</div><div style="color:#6c7a82;font-size:13px;margin-bottom:20px">$why</div>
                <a href="${svc.url}" style="display:inline-block;background:#00a884;color:#05090c;padding:10px 22px;border-radius:20px;text-decoration:none;font-weight:600">Try again</a></div></body>"""
            view.post { view.loadDataWithBaseURL(svc.url, page, "text/html", "utf-8", null) }
        }

        override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
            super.onPageStarted(view, url, favicon)
            // A window the site opened appears once it loads an actual page (a sign-in, say).
            if (popup && url != null && (url.startsWith("https://") || url.startsWith("http://")) && view.visibility != View.VISIBLE) {
                view.visibility = View.VISIBLE
                view.requestFocus()
            }
        }
    }

    /** Messages from a native account's chat page, on to its engine. */
    inner class PageBridge(private val account: Int) {
        @JavascriptInterface
        fun postMessage(message: String) {
            // The back arrow in a chat's header: the same as Android's Back.
            if (message.contains("\"t\":\"back\"")) { runOnUiThread { @Suppress("DEPRECATION") onBackPressed() }; return }
            if (message.contains("\"t\":\"haptic\"")) { runOnUiThread { haptic() }; return }
            if (message.contains("\"t\":\"focusInput\"")) {
                runOnUiThread {
                    val v = loaded[account]?.view ?: return@runOnUiThread
                    v.requestFocus()
                    val imm = getSystemService(InputMethodManager::class.java)
                    imm?.showSoftInput(v, InputMethodManager.SHOW_IMPLICIT)
                }
                return
            }
            // The page has loaded: its spacing and Enter-key settings.
            if (message.contains("\"t\":\"ready\"")) runOnUiThread { loaded[account]?.view?.let { chatPrefs(it) } }
            val handle = loaded[account]?.handle ?: return
            if (message.contains("\"t\":\"key\"")) return
            Native.send(handle, message)
        }
    }

    /** The little buzz of a long press, as strong as the phone's own (and off when that is). */
    private fun haptic() { root.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS) }

    /** Messages from the inbox page. */
    inner class ShellBridge {
        @JavascriptInterface
        fun post(message: String) = runOnUiThread {
            val m = JSONObject(message)
            when (m.optString("t")) {
                "ready" -> {
                    shellReady = true
                    pushAccounts()
                    for ((id, v) in lastLogin) shell.evaluateJavascript("hub.login($id, $v)", null)
                    for ((id, v) in lastChats) shell.evaluateJavascript("hub.chats($id, $v)", null)
                    offerShare()
                }
                "open" -> {
                    val id = m.getInt("account")
                    show(id)
                    val chat = m.optString("chat")
                    if (chat.isNotEmpty()) loaded[id]?.view?.evaluateJavascript("window.zdNative && zdNative.openChat(${JSONObject.quote(chat)})", null)
                }
                "haptic" -> haptic()
                // The round button in the inbox: that account's contacts, to start a chat.
                "newchat" -> {
                    val id = m.getInt("account")
                    show(id)
                    loaded[id]?.view?.evaluateJavascript("window.zdNative && zdNative.newChat && zdNative.newChat()", null)
                }
                "add" -> addAccount(m.getString("service"), m.optString("name"))
                "remove" -> removeAccount(m.getInt("account"))
                "rename", "acctEdit" -> {
                    val a = accounts.firstOrNull { it.id == m.getInt("account") } ?: return@runOnUiThread
                    m.optString("name").trim().takeIf { it.isNotEmpty() }?.let { a.name = it.take(40) }
                    if (m.has("color")) a.color = m.optString("color")
                    if (m.has("notify")) a.notify = m.optBoolean("notify", true)
                    saveAccounts(); pushAccounts()
                    loaded[a.id]?.view?.evaluateJavascript("window.zdNative && zdNative.name(${JSONObject.quote(a.name)})", null)
                }
                "setting" -> {
                    val key = m.optString("key")
                    if (key in defaults) {
                        prefs.edit().putString("s:$key", m.optString("value")).apply()
                        applySetting(key)
                        pushAccounts()
                    }
                }
                "notifySettings" -> startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName))
                "logout" -> loaded[m.getInt("account")]?.handle?.takeIf { it != 0L }?.let { Native.logout(it) }
                // Long-press in the inbox: pin, mute, archive, mark as read or unread (synced with the phone).
                "chat" -> loaded[m.getInt("account")]?.handle?.takeIf { it != 0L }?.let {
                    Native.send(it, JSONObject().put("t", "native").put("a", "chat").put("chat", m.getString("chat"))
                        .put("action", m.getString("action")).put("hours", m.optInt("hours", 0)).toString())
                }
                // Profile pictures for the chats on screen in the inbox.
                "avatars" -> loaded[m.getInt("account")]?.handle?.takeIf { it != 0L }?.let {
                    Native.send(it, JSONObject().put("t", "native").put("a", "avatars").put("ids", m.optJSONArray("ids") ?: JSONArray()).toString())
                }
                // Mark all as read: every WhatsApp account.
                "readAll" -> for (l in loaded.values) if (l.handle != 0L) Native.send(l.handle, JSONObject().put("t", "native").put("a", "readall").toString())
                "shareTo" -> shareTo(m.getInt("account"), m.getString("chat"))
                "shareCancel" -> pendingShare = null
                // Favourite chats (like Beeper), "account|chat" each, kept on this phone.
                "favorites" -> prefs.edit().putString("favorites", (m.optJSONArray("list") ?: JSONArray()).toString()).apply()
                "unified" -> { unified = m.optBoolean("on", true); prefs.edit().putString("s:unified", unified.toString()).apply(); pushAccounts() }
                "battery" -> try {
                    @SuppressLint("BatteryLife")
                    val i = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName"))
                    startActivity(i)
                } catch (e: Exception) {
                    startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                }
                "appDetails" -> try {
                    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
                } catch (_: Exception) {
                    startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                }
            }
        }
    }

    companion object {
        /** For computer-mode sites, run before their own scripts in every page and frame. */
        const val COMPUTER_JS = "(() => { try { const n = Navigator.prototype;" +
            " Object.defineProperty(n, 'maxTouchPoints', { get: () => 0, configurable: true });" +
            " Object.defineProperty(n, 'platform', { get: () => 'Linux x86_64', configurable: true });" +
            " const s = Screen.prototype, px = { width: 1366, height: 768, availWidth: 1366, availHeight: 728 };" +
            " for (const k in px) Object.defineProperty(s, k, { get: () => px[k], configurable: true });" +
            " } catch (e) {} })();"

        /** The first message notification number: above the background notification's (KeepAlive.ID). */
        const val FIRST_NOTE = 500_000

        /** How the engine's whole-chat-list update to a chat page starts (gathered, see fromEngineThread). */
        const val CHATS_JS = "window.zdNative && zdNative.chats("

        /** Addresses that open in the phone's other apps. */
        val LINK_SCHEMES = setOf("http", "https", "mailto", "tel", "sms", "geo")

        /** Addresses of things on this phone, which no web page may have opened. */
        val LOCAL_SCHEMES = setOf("file", "content", "javascript", "data", "android-app", "android.resource")

        /** Marks the folder of a removed account, until its files are gone. */
        const val REMOVED = ".removed"

        private var lastGone = 0L

        /** The running screen, for notification buttons. */
        var current: WeakReference<MainActivity>? = null

        /** A notification button pressed while DarkHub isn't running: the notification just goes. */
        fun dropThread(context: Context, note: Int) {
            context.getSystemService(NotificationManager::class.java).cancel(note)
        }

        /** A reply typed while DarkHub isn't connected: the notification says so and keeps the words. */
        fun notSent(context: Context, note: Int, text: String) {
            if (text.isBlank()) { dropThread(context, note); return }
            val open = PendingIntent.getActivity(context, note, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            val line = "“$text”\nTap to open DarkHub and send it again."
            context.getSystemService(NotificationManager::class.java).notify(note, Notification.Builder(context, "messages")
                .setSmallIcon(R.drawable.ic_notify)
                .setColor(context.getColor(R.color.icon_red))
                .setContentTitle("Your reply wasn't sent")
                .setContentText(line)
                .setStyle(Notification.BigTextStyle().bigText(line))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build())
        }
    }
}