package dev.dioxus.main

import android.Manifest
import android.app.Activity
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.PackageInstaller
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Log
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.lifecycle.Lifecycle
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.roundToInt
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONArray
import org.json.JSONObject

typealias BuildConfig = cc.attodao.ahd.BuildConfig

// tao/wry cannot survive a destroyed Activity: the Rust event loop ends and the process
// aborts ("pthread_mutex_lock called on a destroyed mutex"), and a second instance aborts
// in create(). So there is only ever one instance (launchMode singleTask, set with the
// manifest's configChanges by scripts/build-android.sh), it is never finished or recreated
// on purpose (Back on the first history entry moves the app to the background like Home,
// configuration changes are applied in place), and when the system destroys it anyway
// (task swiped away, unhandled change) the process ends without running native teardown.
class MainActivity : WryActivity() {
    private var webView: WebView? = null
    // Back goes to the page first (it closes its topmost dialog); see handleOnBackPressed.
    override val handleBackNavigation: Boolean = false

    override fun onCreate(savedInstanceState: Bundle?) {
        AhdBgGuard.cancelPendingKill()
        if (savedInstanceState == null) {
            AhdNotifications.rememberOpenTarget(intent)
            AhdBrowserLogin.remember(intent)
        }
        super.onCreate(savedInstanceState)
        AhdNotifications.ensureChannels(this)
        AhdUpdater.clearInstalledNotice(this)
        // The page (mobile/back.rs) closes its topmost dialog, keeps one that must stay, or
        // calls AhdBack.navigate. Before it has installed its handler, navigate directly.
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val view = webView ?: return navigateBack()
                view.evaluateJavascript("window.__ahdBack ? (window.__ahdBack(), true) : false") { handled ->
                    if (handled != "true") navigateBack()
                }
            }
        })
    }

    // Previous screen in the WebView history; on the first one, background like Home.
    fun navigateBack() {
        val view = webView
        if (view != null && view.canGoBack()) view.goBack() else moveTaskToBack(true)
    }

    override fun onWebViewCreate(webView: WebView) {
        this.webView = webView
        AhdUpdater.listener = { notifyUpdate() }
        // Background events (UnifiedPush state): page updates made while paused stall the
        // WebView until the next resume, so only a resumed page hears them; onResume re-reads.
        AhdPageEvents.listener = { kind ->
            webView.post { if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) notifyPage(kind) }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (AhdNotifications.rememberOpenTarget(intent)) notifyPage("open")
        if (AhdBrowserLogin.remember(intent)) notifyBrowserLogin()
    }
    // Back from settings (unknown apps, notifications, battery optimization) or a permission dialog.
    override fun onResume() {
        super.onResume()
        AhdUpdater.listener?.invoke()
        notifyPage("resume")
    }
    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == AhdNotifications.PERMISSION_REQUEST) {
            notifyPage("permission")
            // The update dialog waits for this answer. After a permission dialog it arrives while
            // the activity is still paused, and page updates made then stall until the next resume,
            // so onResume delivers it; only an answer given without a dialog is passed on here.
            if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) AhdUpdater.listener?.invoke()
        }
    }
    private fun notifyUpdate() { webView?.post { webView?.evaluateJavascript("window.__ahdUpdateEvent && window.__ahdUpdateEvent()", null) } }
    private fun notifyBrowserLogin() {
        webView?.post {
            webView?.evaluateJavascript("window.__ahdBrowserLoginEvent && window.__ahdBrowserLoginEvent()", null)
        }
    }
    private fun notifyPage(kind: String) {
        webView?.post {
            webView?.evaluateJavascript("window.__ahdNotificationEvent && window.__ahdNotificationEvent(\"$kind\")", null)
        }
    }

    override fun onDestroy() {
        // Defer SIGKILL until any in-flight background push, sync, inbox, or widget job finishes
        // (max 10s), so swiping the task away does not abort closed-app push work.
        AhdBgGuard.requestKillOrDefer()
        super.onDestroy()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // The WebView takes the system font size only when it is created.
        webView?.settings?.textZoom = (newConfig.fontScale * 100).roundToInt()
    }
}

// Back with no dialog open, called by the page (mobile/back.rs) from its thread.
object AhdBack {
    @JvmStatic fun navigate(activity: Activity): Boolean {
        val main = activity as? MainActivity ?: return false
        main.runOnUiThread { main.navigateBack() }
        return true
    }
}

// Events for the page from code outside MainActivity.kt (kotlin/AhdPush.kt), which this file
// must not reference: the activity sets the listener, the others call it.
object AhdPageEvents {
    @Volatile @JvmStatic var listener: ((String) -> Unit)? = null
}

// Guards MainActivity.onDestroy()'s Process.killProcess so background JobServices and goAsync()
// BroadcastReceivers finish cleanly (bounded to 10s) before the process terminates.
object AhdBgGuard {
    private const val MAX_DEFER_MS = 10_000L
    private val active = AtomicInteger(0)
    @Volatile private var killPending = false
    private val handler = Handler(Looper.getMainLooper())
    private val killTimeout = Runnable { killNow() }

    @JvmStatic fun enter() {
        active.incrementAndGet()
    }

    @JvmStatic fun leave() {
        if (active.decrementAndGet() <= 0 && killPending) {
            killNow()
        }
    }

    @JvmStatic fun requestKillOrDefer() {
        if (active.get() <= 0) {
            killNow()
            return
        }
        killPending = true
        handler.removeCallbacks(killTimeout)
        handler.postDelayed(killTimeout, MAX_DEFER_MS)
        if (active.get() <= 0) {
            killNow()
        }
    }

    @JvmStatic fun cancelPendingKill() {
        killPending = false
        handler.removeCallbacks(killTimeout)
    }

    private fun killNow() {
        handler.removeCallbacks(killTimeout)
        android.os.Process.killProcess(android.os.Process.myPid())
    }
}

// Browser sign-in callback (cc.attodao.ahd://login?code=…); Rust takes it once and validates it.
object AhdBrowserLogin {
    private var callback: String? = null
    @JvmStatic @Synchronized fun remember(intent: Intent?): Boolean = try {
        val data = intent?.data
        if (intent?.action == Intent.ACTION_VIEW && data?.scheme == "cc.attodao.ahd" && data.host == "login") { callback = data.toString(); true } else false
    } catch (error: Throwable) { false }
    @JvmStatic @Synchronized fun takeCallback(): String? { val value = callback; callback = null; return value }
}

object AhdNotifications {
    const val LEGACY_CHANNEL_ID = "game_status"
    const val CHANNEL_GAME = "ahd_ch_game"
    const val CHANNEL_ACCOUNT = "ahd_ch_account"
    const val PERMISSION_REQUEST = 0x4148
    const val EXTRA_OPEN = "cc.attodao.ahd.OPEN"
    const val ACTION_ALARM = "cc.attodao.ahd.NOTIFY"
    private const val SEEN_IDS_LIMIT = 100
    @Volatile private var openTarget: String? = null
    private fun prefs(context: Context) = context.getSharedPreferences("ahd_notifications", Context.MODE_PRIVATE)
    private inline fun <T> guarded(fallback: T, block: () -> T): T = try { block() } catch (error: Throwable) {
        Log.w("AHD", "Device notification operation failed", error)
        fallback
    }
    @JvmStatic fun rememberOpenTarget(intent: Intent?): Boolean = guarded(false) {
        val target = intent?.getStringExtra(EXTRA_OPEN)
        if (target == null) false else { intent.removeExtra(EXTRA_OPEN); openTarget = target; true }
    }
    @JvmStatic fun takeOpenTarget(): String? = guarded(null) { val target = openTarget; openTarget = null; target }
    @JvmStatic fun permissionGranted(context: Context): Boolean = guarded(false) {
        (Build.VERSION.SDK_INT < 33 || context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) &&
            context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
    }
    @JvmStatic fun batteryUnrestricted(context: Context): Boolean = guarded(true) {
        Build.VERSION.SDK_INT < 23 || context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)
    }
    @JvmStatic fun requestBatteryUnrestricted(activity: Activity): Boolean = guarded(false) {
        if (Build.VERSION.SDK_INT < 23) true else {
            activity.runOnUiThread {
                guarded(Unit) {
                    try {
                        val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${activity.packageName}"))
                        activity.startActivity(intent)
                    } catch (error: Throwable) {
                        val fallback = Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                        activity.startActivity(fallback.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                }
            }
            true
        }
    }
    @JvmStatic fun requestPermission(activity: Activity): Unit = guarded(Unit) {
        activity.runOnUiThread {
            guarded(Unit) {
                if (Build.VERSION.SDK_INT >= 33) activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), PERMISSION_REQUEST)
                else openSettings(activity)
            }
        }
    }
    @JvmStatic fun openSettings(activity: Activity): Boolean = guarded(false) {
        activity.runOnUiThread {
            guarded(Unit) {
                val intent = if (Build.VERSION.SDK_INT >= 26) Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)
                    else Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${activity.packageName}"))
                activity.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        }
        true
    }
    @JvmStatic fun channelForKind(kind: String): String = when (kind) {
        "resource_near_cap", "resource_full", "expeditions_done", "transformer_ready",
        "daily_unfinished", "weekly_unfinished", "realm_currency_full" -> CHANNEL_GAME
        else -> CHANNEL_ACCOUNT
    }
    private fun isJapanese(context: Context): Boolean {
        val locale = if (Build.VERSION.SDK_INT >= 24) context.resources.configuration.locales.get(0)
            else @Suppress("DEPRECATION") context.resources.configuration.locale
        return locale?.language.equals("ja", ignoreCase = true)
    }
    @JvmStatic fun ensureChannels(context: Context): Unit = guarded(Unit) {
        if (Build.VERSION.SDK_INT >= 26) {
            val manager = context.getSystemService(NotificationManager::class.java)
            val ja = isJapanese(context)
            val gameName = if (ja) "\u30b2\u30fc\u30e0\u8cc7\u6e90\u30fb\u671f\u9650" else "Game resources & timers"
            val accountName = if (ja) "\u30a2\u30ab\u30a6\u30f3\u30c8\u30fb\u66f4\u65b0" else "Account & updates"
            manager.createNotificationChannel(NotificationChannel(CHANNEL_GAME, gameName, NotificationManager.IMPORTANCE_HIGH))
            manager.createNotificationChannel(NotificationChannel(CHANNEL_ACCOUNT, accountName, NotificationManager.IMPORTANCE_HIGH))
            // Clean up the single legacy channel so OS notification settings stay uncluttered.
            manager.deleteNotificationChannel(LEGACY_CHANNEL_ID)
        }
    }
    private fun alarmIntent(context: Context, entry: JSONObject, cancel: Boolean = false): PendingIntent? {
        val intent = Intent(context, AhdAlarmReceiver::class.java).setAction(ACTION_ALARM)
            .putExtra("id", entry.getInt("id")).putExtra("title", entry.getString("title")).putExtra("body", entry.getString("body"))
            .putExtra("tag", entry.optString("tag", ""))
        return PendingIntent.getBroadcast(context, entry.getInt("id"), intent,
            (if (cancel) PendingIntent.FLAG_NO_CREATE else PendingIntent.FLAG_UPDATE_CURRENT) or PendingIntent.FLAG_IMMUTABLE)
    }
    @JvmStatic fun schedule(context: Context, channelName: String, json: String): Boolean = guarded(false) {
        val entries = JSONArray(json)
        val old = JSONArray(prefs(context).getString("entries", "[]"))
        val oldKeys = (0 until old.length()).map { i ->
            val entry = old.getJSONObject(i)
            "${entry.getInt("id")}:${entry.getLong("at")}"
        }.toSet()
        val alarms = context.getSystemService(AlarmManager::class.java)
        for (i in 0 until old.length()) alarmIntent(context, old.getJSONObject(i), true)?.let { alarms.cancel(it); it.cancel() }
        val now = System.currentTimeMillis()
        val scheduled = JSONArray()
        ensureChannels(context)
        for (i in 0 until entries.length()) {
            val entry = entries.getJSONObject(i)
            val at = entry.getLong("at")
            val key = "${entry.getInt("id")}:$at"
            if (at > now || key in oldKeys) {
                scheduled.put(entry)
                alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, alarmIntent(context, entry)!!)
            }
        }
        prefs(context).edit().putString("entries", scheduled.toString()).putString("channel", channelName).apply()
        true
    }
    // The page to open is a dashboard path ("/settings/bonus"); MainActivity hands it to the page.
    private fun openIntent(context: Context, request: Int, target: String): PendingIntent = PendingIntent.getActivity(context, request,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra(EXTRA_OPEN, target), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    @JvmStatic fun deliver(context: Context, id: Int, title: String, body: String, tag: String): Unit = guarded(Unit) {
        val entries = JSONArray(prefs(context).getString("entries", "[]"))
        val remaining = JSONArray()
        for (i in 0 until entries.length()) { val entry = entries.getJSONObject(i); if (entry.getInt("id") != id) remaining.put(entry) }
        prefs(context).edit().putString("entries", remaining.toString()).apply()
        if (!retired(tag)) postTagged(context, tag, title, body, "/dashboard", "local", CHANNEL_GAME)
        Unit
    }
    // The resin / Trailblaze Power cap is only the server's notice (it confirms the cap with
    // a fresh fetch); app versions up to 2.2.2 predicted it on the device.
    private const val SERVER_ONLY_SUFFIX = ":resource_full"
    /**
     * A reminder an older version scheduled that this version no longer shows: the predicted
     * resource cap, and untagged entries (versions up to 1.4.x, whose kind is unknown). The
     * schedule the app pushes next replaces the rest.
     */
    private fun retired(tag: String): Boolean = tag.isEmpty() || tag.endsWith(SERVER_ONLY_SUFFIX)
    // A predicted (local) and a server notice for the same condition share the tag
    // "<game account>:<kind>"; the second one within this window is not shown again.
    private const val SAME_TAG_WINDOW_MS = 2 * 60 * 60 * 1000L
    private const val TAGGED_ID = 0x4148
    @Synchronized @JvmStatic fun wasSeen(context: Context, id: Long): Boolean = guarded(false) {
        if (id <= 0L) false else {
            val seen = JSONArray(prefs(context).getString("seen_ids", "[]"))
            (0 until seen.length()).any { seen.optLong(it, -1L) == id }
        }
    }
    @Synchronized private fun markSeen(context: Context, id: Long) {
        if (id <= 0L) return
        val seen = JSONArray(prefs(context).getString("seen_ids", "[]"))
        val ids = mutableListOf<Long>()
        for (i in 0 until seen.length()) {
            val existing = seen.optLong(i, -1L)
            if (existing > 0L && existing != id) ids.add(existing)
        }
        ids.add(id)
        val trimmed = if (ids.size > SEEN_IDS_LIMIT) ids.takeLast(SEEN_IDS_LIMIT) else ids
        val next = JSONArray()
        for (item in trimmed) next.put(item)
        prefs(context).edit().putString("seen_ids", next.toString()).commit()
    }
    /**
     * Handles a decrypted RFC 8291 direct push payload synchronously inside PushService.onMessage:
     * posts a notification immediately or silently cancels a resolved one (`dismiss: true`).
     */
    @Synchronized @JvmStatic fun handleDirectPayload(context: Context, text: String): Boolean = guarded(false) {
        val payload = JSONObject(text)
        when (payload.optString("type")) {
            "inbox" -> true
            "notice" -> {
                val subject = payload.optString("subject", "")
                if (payload.optBoolean("dismiss", false)) {
                    if (subject.isNotEmpty()) {
                        context.getSystemService(NotificationManager::class.java).cancel(subject, TAGGED_ID)
                        val recent = JSONObject(prefs(context).getString("recent", "{}"))
                        if (recent.has(subject)) {
                            recent.remove(subject)
                            prefs(context).edit().putString("recent", recent.toString()).commit()
                        }
                    }
                    true
                } else {
                    val noticeId = payload.optLong("id", 0L)
                    if (noticeId > 0L && wasSeen(context, noticeId)) return@guarded true
                    val kind = payload.optString("kind", "")
                    val title = payload.optString("title", "")
                    val body = payload.optString("body", "")
                    val link = payload.optString("link", "/dashboard").ifEmpty { "/dashboard" }
                    val channel = payload.optString("channel", "").ifEmpty { channelForKind(kind) }
                    if (title.isEmpty() && body.isEmpty()) false else {
                        val posted = postTagged(context, subject, title, body, link, "server", channel)
                        if (posted && noticeId > 0L) markSeen(context, noticeId)
                        posted
                    }
                }
            }
            else -> false
        }
    }
    /**
     * Shows a notice unless the other source ("local" prediction or "server") showed the same
     * tag recently; a still-visible one with the same tag is replaced. Each source already
     * reports a condition once, so a repeat from the same source is a new occurrence.
     */
    @Synchronized @JvmStatic fun postTagged(
        context: Context,
        tag: String,
        title: String,
        body: String,
        target: String,
        source: String,
        channelId: String = CHANNEL_GAME,
    ): Boolean = guarded(false) {
        val now = System.currentTimeMillis()
        val recent = JSONObject(prefs(context).getString("recent", "{}"))
        for (key in recent.keys().asSequence().toList()) {
            if (recent.getJSONObject(key).optLong("at", 0L) <= now - SAME_TAG_WINDOW_MS) recent.remove(key)
        }
        val previous = recent.optJSONObject(tag)
        // A server-only kind has no second source: an older version's prediction neither
        // shows nor hides its server notice.
        val serverOnly = tag.endsWith(SERVER_ONLY_SUFFIX)
        if (serverOnly && source != "server") true // dropped on purpose; deliver() already skips these
        else if (!serverOnly && previous != null && previous.optString("source") != source) true else {
            val posted = post(context, TAGGED_ID, title, body, tag, target, channelId)
            if (posted) recent.put(tag, JSONObject().put("at", now).put("source", source))
            prefs(context).edit().putString("recent", recent.toString()).apply()
            posted
        }
    }
    @JvmStatic fun rememberChannel(context: Context, name: String): Unit = guarded(Unit) {
        prefs(context).edit().putString("channel", name).apply()
        ensureChannels(context)
    }
    /**
     * A server change: removes the shown game-status notices (reminders and server notices of
     * the old server) and the memory of recent tags. The update notice stays.
     */
    @Synchronized @JvmStatic fun forgetServer(context: Context): Boolean = guarded(false) {
        val manager = context.getSystemService(NotificationManager::class.java)
        for (shown in manager.activeNotifications) {
            val managed = if (Build.VERSION.SDK_INT >= 26) {
                shown.notification.channelId in setOf(CHANNEL_GAME, CHANNEL_ACCOUNT, LEGACY_CHANNEL_ID)
            } else shown.id != AhdUpdater.NOTICE_ID
            if (managed) manager.cancel(shown.tag, shown.id)
        }
        prefs(context).edit().remove("recent").remove("seen_ids").commit()
    }
    @Suppress("DEPRECATION")
    private fun post(
        context: Context,
        id: Int,
        title: String,
        body: String,
        tag: String? = null,
        target: String = "/dashboard",
        channelId: String = CHANNEL_GAME,
    ): Boolean = guarded(false) {
        if (!permissionGranted(context)) false else {
            ensureChannels(context)
            val resolvedChannel = if (channelId == CHANNEL_ACCOUNT) CHANNEL_ACCOUNT else CHANNEL_GAME
            val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, resolvedChannel)
                else Notification.Builder(context).setPriority(Notification.PRIORITY_HIGH)
            val icon = context.resources.getIdentifier("ic_stat_ahd", "drawable", context.packageName)
            val notification = builder.setSmallIcon(if (icon == 0) android.R.drawable.ic_popup_reminder else icon)
                .setContentTitle(title).setContentText(body).setStyle(Notification.BigTextStyle().bigText(body))
                .setCategory(if (resolvedChannel == CHANNEL_GAME) Notification.CATEGORY_REMINDER else Notification.CATEGORY_STATUS)
                .setAutoCancel(true).setContentIntent(openIntent(context, tag?.hashCode() ?: id, target)).setShowWhen(true).build()
            context.getSystemService(NotificationManager::class.java).notify(tag, id, notification)
            true
        }
    }
    @JvmStatic fun showNow(context: Context, channelName: String, json: String): Boolean = guarded(false) {
        val entry = JSONObject(json)
        prefs(context).edit().putString("channel", channelName).apply()
        post(context, entry.getInt("id"), entry.getString("title"), entry.getString("body"), channelId = CHANNEL_ACCOUNT)
    }
    // After a reboot or an update: cancels and forgets the retired reminders of older
    // versions, then re-arms (or delivers, when overdue) the others.
    @JvmStatic fun restore(context: Context): Unit = guarded(Unit) {
        ensureChannels(context)
        val stored = JSONArray(prefs(context).getString("entries", "[]"))
        val alarms = context.getSystemService(AlarmManager::class.java)
        val entries = JSONArray()
        for (i in 0 until stored.length()) {
            val entry = stored.getJSONObject(i)
            if (retired(entry.optString("tag", ""))) alarmIntent(context, entry, true)?.let { alarms.cancel(it); it.cancel() }
            else entries.put(entry)
        }
        if (entries.length() != stored.length()) prefs(context).edit().putString("entries", entries.toString()).apply()
        val now = System.currentTimeMillis()
        for (i in 0 until entries.length()) {
            val entry = entries.getJSONObject(i)
            if (entry.getLong("at") > now) alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, entry.getLong("at"), alarmIntent(context, entry)!!)
            else deliver(context, entry.getInt("id"), entry.getString("title"), entry.getString("body"), entry.optString("tag", ""))
        }
    }
}
class AhdAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == AhdNotifications.ACTION_ALARM) {
            AhdBgGuard.enter()
            try {
                AhdNotifications.deliver(context, intent.getIntExtra("id", 0), intent.getStringExtra("title") ?: "", intent.getStringExtra("body") ?: "", intent.getStringExtra("tag") ?: "")
            } finally {
                AhdBgGuard.leave()
            }
        }
    }
}

// The Rust client's session cookie jar ({"name":"value",…}), sealed with an AES-256-GCM key
// that never leaves the Android Keystore. The key needs no user authentication, so the inbox
// and widget jobs read the jar in the background (also while the device is locked). The sealed
// file is excluded from backups (res/xml/ahd_backup_rules.xml, ahd_data_extraction_rules.xml);
// a sealed file that cannot be opened (key gone, data restored on another device) is deleted
// and reads as signed out. Versions up to 1.9.0 kept the jar in plain text: that file is
// sealed and deleted on the first read.
object AhdSessionStore {
    const val SEALED_FILE = "session-cookies.enc"
    const val LEGACY_FILE = "session-cookies.json"
    private const val KEY_ALIAS = "ahd_session_cookies"
    private const val KEYSTORE = "AndroidKeyStore"
    /** The Keystore failed for now; the sealed file is kept and the caller retries later. */
    class Unavailable(cause: Throwable) : Exception("session store unavailable", cause)
    // One lock for every file operation: the Rust client (write/clear/read on its request
    // thread) and the inbox and widget jobs (cookieHeader on their own threads) share the files.
    private val lock = Any()
    // Transient Keystore failures in a row while opening the sealed file, and when the first
    // of them happened (AhdSessionFormat.gaveUp).
    private var openFailures = 0
    private var firstFailureAt = 0L
    // Messages of JSON errors quote the input, so only the type is logged.
    private fun warn(message: String, error: Throwable) = Log.w("AHD", "$message: ${error.javaClass.name}")

    /** The jar's JSON ("{}" when signed out), or null when the Keystore failed for now. */
    @JvmStatic fun read(context: Context): String? = try { load(context) } catch (error: Throwable) {
        warn("Session store unavailable", (error as? Unavailable)?.cause ?: error)
        null
    }
    /** Seals the jar; an empty jar deletes it. */
    @JvmStatic fun write(context: Context, json: String): Boolean = synchronized(lock) {
        try {
            val jar = AhdSessionFormat.normalizeJar(json)
            if (jar == null || AhdSessionFormat.header(jar) == null) clear(context) else {
                seal(context, jar)
                File(context.filesDir, LEGACY_FILE).delete()
                openFailures = 0
                true
            }
        } catch (error: Throwable) {
            warn("Could not save the session", error)
            false
        }
    }
    @JvmStatic fun clear(context: Context): Boolean = synchronized(lock) {
        val sealed = File(context.filesDir, SEALED_FILE)
        val legacy = File(context.filesDir, LEGACY_FILE)
        sealed.delete()
        legacy.delete()
        !sealed.exists() && !legacy.exists()
    }
    /** The Cookie header, null when signed out; throws [Unavailable] when the Keystore failed for now. */
    @JvmStatic fun cookieHeader(context: Context): String? = AhdSessionFormat.header(load(context))

    private fun load(context: Context): String = synchronized(lock) {
        val sealed = File(context.filesDir, SEALED_FILE)
        val legacy = File(context.filesDir, LEGACY_FILE)
        when (AhdSessionFormat.plan(sealed.exists(), legacy.exists())) {
            AhdSessionFormat.Plan.SIGNED_OUT -> AhdSessionFormat.EMPTY
            AhdSessionFormat.Plan.OPEN_SEALED_DROP_LEGACY -> { legacy.delete(); open(sealed) }
            AhdSessionFormat.Plan.OPEN_SEALED -> open(sealed)
            AhdSessionFormat.Plan.MIGRATE_LEGACY -> {
                val jar = AhdSessionFormat.normalizeJar(legacy.readText())
                if (jar == null) { legacy.delete(); AhdSessionFormat.EMPTY } else {
                    // Without a sealed copy the plain file stays, so the user stays signed in
                    // and the next read tries again.
                    try { seal(context, jar); legacy.delete() } catch (error: Throwable) { warn("Could not seal the saved session", error) }
                    jar
                }
            }
        }
    }
    private fun open(sealed: File): String {
        try {
            val key = keyStore().getKey(KEY_ALIAS, null) as SecretKey? ?: return discard(sealed)
            val jar = AhdSessionFormat.open(key, sealed.readBytes())
            openFailures = 0
            return jar
        } catch (error: Throwable) {
            if (AhdSessionFormat.isPermanent(error) || error is KeyPermanentlyInvalidatedException) return discard(sealed)
            // A Keystore that keeps failing would otherwise fail every request for good:
            // after a few attempts the session is given up and the app can sign in again.
            val now = android.os.SystemClock.elapsedRealtime()
            if (openFailures == 0) firstFailureAt = now
            openFailures += 1
            if (AhdSessionFormat.gaveUp(openFailures, now - firstFailureAt)) return discard(sealed)
            throw Unavailable(error)
        }
    }
    private fun discard(sealed: File): String {
        Log.w("AHD", "The saved session cannot be opened on this device; signed out")
        openFailures = 0
        sealed.delete()
        return AhdSessionFormat.EMPTY
    }
    private fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    private fun newKey(): SecretKey = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).run {
        init(KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build())
        generateKey()
    }
    private fun seal(context: Context, jar: String) {
        val store = keyStore()
        val existing = store.getKey(KEY_ALIAS, null) as SecretKey?
        val bytes = if (existing == null) AhdSessionFormat.seal(newKey(), jar) else try {
            AhdSessionFormat.seal(existing, jar)
        } catch (error: KeyPermanentlyInvalidatedException) {
            // Only a key the Keystore will never accept again is replaced; a sealed file under it was unreadable anyway.
            store.deleteEntry(KEY_ALIAS)
            AhdSessionFormat.seal(newKey(), jar)
        }
        val temporary = File(context.filesDir, ".$SEALED_FILE.tmp")
        temporary.outputStream().use { out -> out.write(bytes); out.fd.sync() }
        if (!temporary.renameTo(File(context.filesDir, SEALED_FILE))) {
            temporary.delete()
            throw java.io.IOException("could not replace the sealed session")
        }
    }
}

/** Android-free parts of [AhdSessionStore], tested in android/test/AhdSessionFormatTest.kt. */
object AhdSessionFormat {
    const val EMPTY = "{}"
    private val MAGIC = byteArrayOf('A'.code.toByte(), 'H'.code.toByte(), 'D'.code.toByte(), 'S'.code.toByte())
    private const val VERSION: Byte = 1
    private const val TAG_BITS = 128
    private val AAD = "cc.attodao.ahd session-cookies v1".toByteArray(Charsets.UTF_8)
    class Malformed : Exception("malformed sealed session")

    enum class Plan { SIGNED_OUT, OPEN_SEALED, OPEN_SEALED_DROP_LEGACY, MIGRATE_LEGACY }
    /** A sealed file wins (a plain one beside it is a migration that stopped before deleting it). */
    fun plan(sealedExists: Boolean, legacyExists: Boolean): Plan = when {
        sealedExists && legacyExists -> Plan.OPEN_SEALED_DROP_LEGACY
        sealedExists -> Plan.OPEN_SEALED
        legacyExists -> Plan.MIGRATE_LEGACY
        else -> Plan.SIGNED_OUT
    }

    /** "AHDS", version 1, IV length, IV, AES-GCM ciphertext with its tag. */
    fun encode(iv: ByteArray, ciphertext: ByteArray): ByteArray =
        MAGIC + byteArrayOf(VERSION, iv.size.toByte()) + iv + ciphertext
    /** (IV, ciphertext), or null for anything else. */
    fun decode(bytes: ByteArray): Pair<ByteArray, ByteArray>? {
        val header = MAGIC.size + 2
        if (bytes.size < header || !bytes.copyOfRange(0, MAGIC.size).contentEquals(MAGIC) || bytes[MAGIC.size] != VERSION) return null
        val ivLength = bytes[MAGIC.size + 1].toInt()
        if (ivLength !in 12..16 || bytes.size < header + ivLength + TAG_BITS / 8) return null
        return bytes.copyOfRange(header, header + ivLength) to bytes.copyOfRange(header + ivLength, bytes.size)
    }

    /** Encrypts with a fresh IV chosen by the cipher (the Keystore refuses caller IVs). */
    fun seal(key: SecretKey, jar: String): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(AAD)
        val ciphertext = cipher.doFinal(jar.toByteArray(Charsets.UTF_8))
        return encode(cipher.iv, ciphertext)
    }
    /** The jar's JSON; throws [Malformed] or the cipher's error for anything that is not ours. */
    fun open(key: SecretKey, bytes: ByteArray): String {
        val (iv, ciphertext) = decode(bytes) ?: throw Malformed()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, iv))
        cipher.updateAAD(AAD)
        return normalizeJar(String(cipher.doFinal(ciphertext), Charsets.UTF_8)) ?: throw Malformed()
    }
    /**
     * Failures that stay the same on every attempt: a damaged or foreign file, or a key that
     * does not match it. Anything else may pass: the Keystore also reports a busy or not yet
     * started backend as InvalidKeyException, so that is retried (AhdSessionStore also treats
     * KeyPermanentlyInvalidatedException as permanent).
     */
    fun isPermanent(error: Throwable): Boolean = error is Malformed || error is AEADBadTagException
    /**
     * A sealed session is given up (signed out) after this many transient failures in a row
     * spread over at least this long, so a burst of requests during a short outage (app start,
     * one widget refresh) does not end the session.
     */
    const val TRANSIENT_LIMIT = 5
    const val TRANSIENT_PERIOD_MS = 5 * 60 * 1000L
    fun gaveUp(consecutiveFailures: Int, sinceFirstFailureMs: Long): Boolean =
        consecutiveFailures >= TRANSIENT_LIMIT && sinceFirstFailureMs >= TRANSIENT_PERIOD_MS

    /** A jar is a JSON object of string values; anything else is null. */
    fun normalizeJar(text: String): String? = try {
        val jar = JSONObject(text)
        val names = jar.keys().asSequence().toList()
        if (names.all { jar.opt(it) is String }) {
            JSONObject().apply { for (name in names) put(name, jar.getString(name)) }.toString()
        } else null
    } catch (error: Exception) { null }
    /** "name=value; …" in name order (like the Rust jar), or null for an empty jar. */
    fun header(jar: String): String? {
        val cookies = JSONObject(jar)
        val names = cookies.keys().asSequence().sorted().toList()
        return if (names.isEmpty()) null else names.joinToString("; ") { "$it=${cookies.getString(it)}" }
    }
}

// Device-scoped bearer token (`ahdd_…`), sealed with an Android Keystore AES-256-GCM key in
// `device-token.enc` (excluded from backups/transfers). Unlike AhdSessionStore, transient
// Keystore busy errors NEVER discard the sealed token: background jobs simply retry later.
object AhdDeviceTokenStore {
    const val SEALED_FILE = "device-token.enc"
    private const val KEY_ALIAS = "ahd_device_token"
    private const val KEYSTORE = "AndroidKeyStore"
    class Unavailable(cause: Throwable) : Exception("device token store unavailable", cause)
    private val lock = Any()
    private fun warn(message: String, error: Throwable) = Log.w("AHD", "$message: ${error.javaClass.name}")

    @JvmStatic fun hasToken(context: Context): Boolean = synchronized(lock) {
        File(context.filesDir, SEALED_FILE).exists()
    }

    @JvmStatic fun write(context: Context, token: String): Boolean = synchronized(lock) {
        try {
            val clean = AhdDeviceTokenFormat.normalize(token)
            if (clean == null) clear(context) else {
                seal(context, clean)
                true
            }
        } catch (error: Throwable) {
            warn("Could not save the device token", error)
            false
        }
    }

    @JvmStatic fun clear(context: Context): Boolean = synchronized(lock) {
        val sealed = File(context.filesDir, SEALED_FILE)
        val tmp = File(context.filesDir, ".$SEALED_FILE.tmp")
        sealed.delete()
        tmp.delete()
        !sealed.exists()
    }

    /** Returns "Bearer ahdd_…" or null when absent; throws [Unavailable] on transient Keystore busy. */
    @JvmStatic fun bearerHeader(context: Context): String? = read(context)?.let { "Bearer $it" }

    private fun read(context: Context): String? = synchronized(lock) {
        val sealed = File(context.filesDir, SEALED_FILE)
        if (!sealed.exists()) return null
        try {
            val key = keyStore().getKey(KEY_ALIAS, null) as SecretKey? ?: return discard(sealed)
            AhdDeviceTokenFormat.open(key, sealed.readBytes())
        } catch (error: Throwable) {
            if (AhdDeviceTokenFormat.isPermanent(error) || error is KeyPermanentlyInvalidatedException) {
                return discard(sealed)
            }
            // Never discard on transient Keystore busy errors (e.g. early boot).
            warn("Device token store temporarily unavailable", error)
            throw Unavailable(error)
        }
    }

    private fun discard(sealed: File): String? {
        Log.w("AHD", "The saved device token cannot be opened on this device; cleared")
        sealed.delete()
        return null
    }

    private fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
    private fun newKey(): SecretKey = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).run {
        init(KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build())
        generateKey()
    }
    private fun seal(context: Context, token: String) {
        val store = keyStore()
        val existing = store.getKey(KEY_ALIAS, null) as SecretKey?
        val bytes = if (existing == null) AhdDeviceTokenFormat.seal(newKey(), token) else try {
            AhdDeviceTokenFormat.seal(existing, token)
        } catch (error: KeyPermanentlyInvalidatedException) {
            store.deleteEntry(KEY_ALIAS)
            AhdDeviceTokenFormat.seal(newKey(), token)
        }
        val temporary = File(context.filesDir, ".$SEALED_FILE.tmp")
        temporary.outputStream().use { out -> out.write(bytes); out.fd.sync() }
        if (!temporary.renameTo(File(context.filesDir, SEALED_FILE))) {
            temporary.delete()
            throw java.io.IOException("could not replace the sealed device token")
        }
    }
}

/** Android-free parts of [AhdDeviceTokenStore], tested in android/test/AhdDeviceTokenFormatTest.kt. */
object AhdDeviceTokenFormat {
    private val MAGIC = byteArrayOf('A'.code.toByte(), 'H'.code.toByte(), 'D'.code.toByte(), 'T'.code.toByte())
    private const val VERSION: Byte = 1
    private const val TAG_BITS = 128
    private val AAD = "cc.attodao.ahd device-token v1".toByteArray(Charsets.UTF_8)
    class Malformed : Exception("malformed sealed device token")

    fun normalize(text: String): String? {
        val trimmed = text.trim()
        return if (trimmed.startsWith("ahdd_") && trimmed.length >= 37 && trimmed.length <= 140 &&
            trimmed.all { it.isLetterOrDigit() || it == '-' || it == '_' }) trimmed else null
    }

    fun encode(iv: ByteArray, ciphertext: ByteArray): ByteArray =
        MAGIC + byteArrayOf(VERSION, iv.size.toByte()) + iv + ciphertext

    fun decode(bytes: ByteArray): Pair<ByteArray, ByteArray>? {
        val header = MAGIC.size + 2
        if (bytes.size < header || !bytes.copyOfRange(0, MAGIC.size).contentEquals(MAGIC) || bytes[MAGIC.size] != VERSION) return null
        val ivLength = bytes[MAGIC.size + 1].toInt()
        if (ivLength !in 12..16 || bytes.size < header + ivLength + TAG_BITS / 8) return null
        return bytes.copyOfRange(header, header + ivLength) to bytes.copyOfRange(header + ivLength, bytes.size)
    }

    fun seal(key: SecretKey, token: String): ByteArray {
        val clean = normalize(token) ?: throw Malformed()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(AAD)
        return encode(cipher.iv, cipher.doFinal(clean.toByteArray(Charsets.UTF_8)))
    }

    fun open(key: SecretKey, bytes: ByteArray): String {
        val (iv, ciphertext) = decode(bytes) ?: throw Malformed()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, iv))
        cipher.updateAAD(AAD)
        return normalize(String(cipher.doFinal(ciphertext), Charsets.UTF_8)) ?: throw Malformed()
    }

    fun isPermanent(error: Throwable): Boolean = error is Malformed || error is AEADBadTagException
}

// Server notices (the same ones the web's Webhook gets): the app registers this installation
// with the server, then this polls its inbox with the device-scoped bearer token (falling back
// to the session cookie before upgrade), in the foreground (pollNow), every 15 minutes through
// JobScheduler, and after direct UnifiedPush messages (AhdPush).
object AhdInbox {
    private const val JOB_ID = 0x41484431
    const val SYNC_JOB_ID = 0x41484433
    private const val PAGES = 5
    // Registered by AhdPush (kotlin/AhdPush.kt) without creating a MainActivity -> kotlin reference.
    @Volatile @JvmStatic var beforePollHook: ((Context) -> Unit)? = null
    private fun prefs(context: Context) = context.getSharedPreferences("ahd_inbox", Context.MODE_PRIVATE)
    private inline fun <T> guarded(fallback: T, block: () -> T): T = try { block() } catch (error: Throwable) {
        Log.w("AHD", "App inbox operation failed", error)
        fallback
    }
    /** {"device","owner"} of the registered installation, or null. */
    @JvmStatic fun state(context: Context): String? = guarded(null) {
        val prefs = prefs(context)
        val device = prefs.getString("device", null)
        if (device == null) null else JSONObject().put("device", device).put("owner", prefs.getString("owner", "")).toString()
    }
    @JvmStatic fun lastPollAtMs(context: Context): Long = guarded(0L) {
        prefs(context).getLong("last_poll_at", 0L)
    }
    @JvmStatic fun hasDeviceToken(context: Context): Boolean = guarded(false) {
        AhdDeviceTokenStore.hasToken(context)
    }
    @JvmStatic fun setDeviceToken(context: Context, token: String): Boolean = guarded(false) {
        AhdDeviceTokenStore.write(context, token)
    }
    /** {"origin","device","owner","cursor","agent","device_token"?}; a new device starts at its cursor. */
    @JvmStatic fun configure(context: Context, channelName: String, json: String): Boolean = guarded(false) {
        val config = JSONObject(json)
        val prefs = prefs(context)
        // Schedule first: a job the system refuses leaves no half-configured registration.
        schedule(context)
        val edit = prefs.edit().putString("origin", config.getString("origin")).putString("owner", config.getString("owner"))
            .putString("agent", config.getString("agent"))
        if (prefs.getString("device", null) != config.getString("device")) {
            edit.putString("device", config.getString("device")).putLong("cursor", config.getLong("cursor"))
        }
        edit.commit()
        val token = config.optString("device_token", "")
        if (token.isNotEmpty()) AhdDeviceTokenStore.write(context, token)
        AhdNotifications.rememberChannel(context, channelName)
        pollNow(context)
        true
    }
    /** Ends the registration; false when the stored state could not be removed. */
    @JvmStatic fun stop(context: Context): Boolean = guarded(false) {
        val cleared = prefs(context).edit().clear().commit()
        AhdDeviceTokenStore.clear(context)
        val scheduler = context.getSystemService(JobScheduler::class.java)
        scheduler.cancel(JOB_ID)
        scheduler.cancel(SYNC_JOB_ID)
        cleared
    }
    @JvmStatic fun pollNow(context: Context): Boolean = guarded(false) {
        restore(context)
        val app = context.applicationContext
        AhdBgGuard.enter()
        try {
            Thread {
                try {
                    try { beforePollHook?.invoke(app) } catch (error: Throwable) {
                        Log.w("AHD", "Pre-poll push sync hook failed", error)
                    }
                    poll(app)
                } finally {
                    AhdBgGuard.leave()
                }
            }.start()
        } catch (error: Throwable) {
            AhdBgGuard.leave()
            throw error
        }
        true
    }
    @JvmStatic fun restore(context: Context): Unit = guarded(Unit) {
        if (prefs(context).getString("device", null) != null) schedule(context)
    }
    private fun schedule(context: Context) {
        val scheduler = context.getSystemService(JobScheduler::class.java)
        if (scheduler.getPendingJob(JOB_ID) != null) return
        val job = JobInfo.Builder(JOB_ID, ComponentName(context, AhdInboxJob::class.java))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
            .setPeriodic(15 * 60 * 1000L)
            .setPersisted(true)
            .build()
        scheduler.schedule(job)
    }
    /**
     * Background authentication header: prefers the device-scoped bearer token (`ahdd_…`) so
     * closed-app background work survives interactive session expiry; falls back to the session
     * cookie for legacy installations prior to token upgrade. Throws Unavailable on transient
     * Keystore busy errors so callers retry without signing out.
     */
    @JvmStatic fun authHeader(context: Context): Pair<String, String>? {
        val bearer = AhdDeviceTokenStore.bearerHeader(context)
        if (bearer != null) return Pair("Authorization", bearer)
        val cookie = AhdSessionStore.cookieHeader(context)
        return if (cookie != null) Pair("Cookie", cookie) else null
    }
    private fun executeDeviceRequest(
        url: URL,
        origin: String,
        agent: String,
        method: String,
        auth: Pair<String, String>,
        body: String?,
    ): Pair<Int, String> {
        val connection = url.openConnection() as HttpURLConnection
        try {
            connection.requestMethod = method
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 15000
            connection.readTimeout = 15000
            connection.setRequestProperty("Accept", "application/json")
            if (auth.first == "Cookie") connection.setRequestProperty("Origin", origin)
            connection.setRequestProperty(auth.first, auth.second)
            connection.setRequestProperty("User-Agent", agent)
            if (body != null) {
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/json")
                connection.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
            }
            val status = connection.responseCode
            val stream = if (status < 400) connection.inputStream else connection.errorStream
            return Pair(status, stream?.bufferedReader()?.use { it.readText() } ?: "")
        } finally {
            connection.disconnect()
        }
    }
    /**
     * An authenticated request about the registered installation
     * (`…/app-devices/{id}<suffix>`, e.g. "/push"): status and body, or null when there is no
     * registration or credential, the Keystore is unavailable for now, or the server is unreachable.
     * On 401/403 with a device bearer token, retries once with the session cookie and Origin
     * header without discarding the sealed device token.
     */
    @JvmStatic fun deviceRequest(context: Context, method: String, suffix: String, body: String?): Pair<Int, String>? = guarded(null) {
        val prefs = prefs(context)
        val device = prefs.getString("device", null)
        val origin = prefs.getString("origin", null)
        val auth = authHeader(context)
        if (device == null || origin == null || auth == null) null else {
            val url = URL("$origin/api/v1/me/notifications/app-devices/${URLEncoder.encode(device, "UTF-8")}$suffix")
            val agent = prefs.getString("agent", "AHD-Android") ?: "AHD-Android"
            val first = executeDeviceRequest(url, origin, agent, method, auth, body)
            if (auth.first == "Authorization" && (first.first == 401 || first.first == 403)) {
                val cookie = try { AhdSessionStore.cookieHeader(context) } catch (error: AhdSessionStore.Unavailable) { null }
                if (cookie != null) {
                    Log.w("AHD", "Device token rejected (${first.first}) on $method $suffix; retrying with session cookie")
                    executeDeviceRequest(url, origin, agent, method, Pair("Cookie", cookie), body)
                } else first
            } else first
        }
    }
    /** One read pass; returns false when nothing could be fetched. */
    @Synchronized @JvmStatic fun poll(context: Context): Boolean = guarded(false) {
        val prefs = prefs(context)
        val device = prefs.getString("device", null)
        val origin = prefs.getString("origin", null)
        val auth = authHeader(context)
        if (device == null || origin == null || auth == null) false else {
            var cursor = prefs.getLong("cursor", 0L)
            var ok = true
            for (page in 0 until PAGES) {
                val url = URL("$origin/api/v1/me/notifications/app-devices/${URLEncoder.encode(device, "UTF-8")}/inbox?after=$cursor")
                val connection = url.openConnection() as HttpURLConnection
                connection.instanceFollowRedirects = false
                connection.connectTimeout = 15000
                connection.readTimeout = 15000
                connection.setRequestProperty("Accept", "application/json")
                if (auth.first == "Cookie") connection.setRequestProperty("Origin", origin)
                connection.setRequestProperty(auth.first, auth.second)
                connection.setRequestProperty("User-Agent", prefs.getString("agent", "AHD-Android"))
                val status = try { connection.responseCode } catch (error: Throwable) { connection.disconnect(); throw error }
                if (status == 404) {
                    // The server forgot this installation (unregistered or unseen for 30 days):
                    // the app registers again the next time it opens.
                    connection.disconnect()
                    stop(context)
                    ok = false
                    break
                }
                if (status != 200) { connection.disconnect(); ok = false; break }
                val text = connection.inputStream.bufferedReader().use { it.readText() }
                connection.disconnect()
                val inbox = JSONObject(text)
                val items = inbox.getJSONArray("items")
                for (i in 0 until items.length()) {
                    val item = items.getJSONObject(i)
                    val id = item.optLong("id", 0L)
                    if (id > 0L && AhdNotifications.wasSeen(context, id)) continue
                    val kind = item.optString("kind", "")
                    AhdNotifications.postTagged(
                        context,
                        item.getString("tag"),
                        item.getString("title"),
                        item.getString("body"),
                        item.getString("url"),
                        "server",
                        AhdNotifications.channelForKind(kind),
                    )
                }
                cursor = inbox.getLong("cursor")
                prefs.edit().putLong("cursor", cursor).putLong("last_poll_at", System.currentTimeMillis()).commit()
                if (!inbox.optBoolean("more", false)) break
            }
            ok
        }
    }
}
class AhdInboxJob : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            AhdBgGuard.enter()
            try {
                try { AhdInbox.beforePollHook?.invoke(applicationContext) } catch (error: Throwable) {
                    Log.w("AHD", "Pre-poll push sync hook failed", error)
                }
                val ok = AhdInbox.poll(applicationContext)
                jobFinished(params, !ok)
            } finally {
                AhdBgGuard.leave()
            }
        }.start()
        return true
    }
    override fun onStopJob(params: JobParameters): Boolean = true
}

// Dioxus has no updater: the APK signature is the update signature. PackageInstaller shows the
// system confirmation (also when this app is the installer of record, measured on Android 14).
object AhdUpdater {
    const val ACTION_STATUS = "cc.attodao.ahd.UPDATE_STATUS"
    const val NOTICE_ID = 0x41485544
    private const val CHANNEL_ID = "app_updates"
    @Volatile @JvmStatic var listener: (() -> Unit)? = null
    @Volatile private var result: String? = null
    private fun prefs(context: Context) = context.getSharedPreferences("ahd_update", Context.MODE_PRIVATE)
    private inline fun <T> guarded(fallback: T, block: () -> T): T = try { block() } catch (error: Throwable) {
        Log.w("AHD", "App update operation failed", error)
        fallback
    }
    @Suppress("DEPRECATION")
    @JvmStatic fun inspect(context: Context, path: String): String? = guarded(null) {
        val pm = context.packageManager
        val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES
        fun info(value: android.content.pm.PackageInfo): JSONObject {
            val signers = if (Build.VERSION.SDK_INT >= 28) value.signingInfo?.apkContentsSigners ?: emptyArray() else value.signatures ?: emptyArray()
            val hashes = JSONArray()
            for (signer in signers) hashes.put(MessageDigest.getInstance("SHA-256").digest(signer.toByteArray()).joinToString("") { "%02x".format(it.toInt() and 0xff) })
            return JSONObject().put("package", value.packageName)
                .put("versionCode", if (Build.VERSION.SDK_INT >= 28) value.longVersionCode else value.versionCode.toLong())
                .put("versionName", value.versionName ?: "").put("signers", hashes)
        }
        val archive = pm.getPackageArchiveInfo(path, flags)
        JSONObject().put("archive", if (archive == null) JSONObject.NULL else info(archive))
            .put("own", info(pm.getPackageInfo(context.packageName, flags))).toString()
    }
    /** Whether this app may start an install session ("install unknown apps"; always true before Android 8). */
    @JvmStatic fun installAllowed(context: Context): Boolean = guarded(true) {
        Build.VERSION.SDK_INT < 26 || context.packageManager.canRequestPackageInstalls()
    }
    @JvmStatic fun openInstallSettings(activity: Activity): Boolean = guarded(false) {
        if (Build.VERSION.SDK_INT < 26) false else {
            activity.runOnUiThread {
                guarded(Unit) {
                    activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}")))
                }
            }
            true
        }
    }
    /** Asks for POST_NOTIFICATIONS (Android 13+) so the "updated" notice can reopen the app; never opens settings. */
    @JvmStatic fun requestNotificationPermission(activity: Activity): Boolean = guarded(false) {
        if (Build.VERSION.SDK_INT < 33 || AhdNotifications.permissionGranted(activity)) false else {
            activity.runOnUiThread {
                guarded(Unit) { activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), AhdNotifications.PERMISSION_REQUEST) }
            }
            true
        }
    }
    @JvmStatic fun install(context: Context, path: String, json: String): Boolean = guarded(false) {
        prefs(context).edit().putString("pending", json).commit()
        result = null
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(context.packageName)
        if (Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        val id = installer.createSession(params)
        val session = installer.openSession(id)
        try {
            val file = File(path)
            session.openWrite("base.apk", 0, file.length()).use { out ->
                file.inputStream().use { it.copyTo(out) }
                session.fsync(out)
            }
            val intent = Intent(context, AhdUpdateReceiver::class.java).setAction(ACTION_STATUS).setPackage(context.packageName)
            val pending = PendingIntent.getBroadcast(context, id, intent, PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0))
            session.commit(pending.intentSender)
            session.close()
            true
        } catch (error: Throwable) {
            session.abandon()
            prefs(context).edit().remove("pending").commit()
            throw error
        }
    }
    @Suppress("DEPRECATION")
    fun onStatus(context: Context, intent: Intent) {
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                try {
                    val confirmation = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                        else intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
                    if (confirmation == null) report("failed")
                    else context.startActivity(confirmation.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                } catch (error: Throwable) { report("failed") }
            }
            PackageInstaller.STATUS_SUCCESS -> report("success")
            PackageInstaller.STATUS_FAILURE_ABORTED -> { prefs(context).edit().remove("pending").commit(); report("aborted") }
            else -> { prefs(context).edit().remove("pending").commit(); Log.w("AHD", "update install failed: status $status"); report("failed") }
        }
    }
    @Synchronized private fun report(value: String) { result = value; listener?.invoke() }
    @JvmStatic @Synchronized fun takeResult(): String? { val value = result; result = null; return value }
    @Suppress("DEPRECATION")
    @JvmStatic fun afterUpdate(context: Context): Unit = guarded(Unit) {
        val pending = prefs(context).getString("pending", null)
        prefs(context).edit().remove("pending").commit()
        if (pending != null) {
            val notice = JSONObject(pending)
            if (notice.getString("version") == context.packageManager.getPackageInfo(context.packageName, 0).versionName) {
                if (AhdNotifications.permissionGranted(context)) {
                    val manager = context.getSystemService(NotificationManager::class.java)
                    if (Build.VERSION.SDK_INT >= 26) manager.createNotificationChannel(NotificationChannel(CHANNEL_ID, notice.getString("channel"), NotificationManager.IMPORTANCE_DEFAULT))
                    val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, CHANNEL_ID) else Notification.Builder(context).setPriority(Notification.PRIORITY_DEFAULT)
                    val icon = context.resources.getIdentifier("ic_stat_ahd", "drawable", context.packageName)
                    val open = PendingIntent.getActivity(context, NOTICE_ID,
                        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
                    manager.notify(NOTICE_ID, builder.setSmallIcon(if (icon == 0) android.R.drawable.stat_sys_download_done else icon)
                        .setContentTitle(notice.getString("title")).setContentText(notice.getString("body")).setAutoCancel(true).setContentIntent(open).build())
                }
                try { context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                catch (error: Throwable) { Log.w("AHD", "Could not reopen after update", error) }
            }
        }
    }
    @JvmStatic fun clearInstalledNotice(context: Context): Unit = guarded(Unit) { context.getSystemService(NotificationManager::class.java).cancel(NOTICE_ID) }
}
class AhdUpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == AhdUpdater.ACTION_STATUS) AhdUpdater.onStatus(context, intent)
    }
}
